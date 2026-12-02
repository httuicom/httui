//! Normal-mode key decoder — the vim grammar only: counts, motions,
//! operators, text objects, finds, mode entries; the edit commands and
//! `g` families beyond d / c / y live in `normal_ext`. App commands
//! (`K`, `g s`, `ctrl+w v`, …) are registry bindings matched before this
//! runs (`crate::input::registry::runtime`).

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::input::action::Action;
use crate::input::parser::normal_ext;
use crate::input::parser::{
    doubled_for, find_kind_to_motion, key_to_find_kind, key_to_operator, try_motion,
};
use crate::input::types::{build_textobject, InsertPos, Motion, Operator, PastePos, ScrollPos};
use crate::vim::state::VimState;

/// Translate one key in Normal mode to an [`Action`]. Mutates the
/// parser state to handle multi-key prefixes (counts, `gg`, operators).
pub fn parse_normal(state: &mut VimState, key: KeyEvent) -> Action {
    let early = (key.code != KeyCode::Esc)
        .then(|| normal_ext::pre(state, key))
        .flatten();
    let action = match early {
        Some(action) => action,
        None => parse_core(state, key),
    };
    normal_ext::finish(state, action)
}

fn parse_core(state: &mut VimState, key: KeyEvent) -> Action {
    let KeyEvent {
        code, modifiers, ..
    } = key;

    if code == KeyCode::Esc {
        state.reset_pending();
        return Action::Noop;
    }

    if let Some(cmd) = state.pending_arg.take() {
        return super::normal_args::resolve(state, cmd, key);
    }

    // Modifiers match exactly: a Ctrl / Alt / Super chord on a letter is
    // never the bare letter. Only the grammar's own Ctrl chords pass.
    let chord =
        modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SUPER);
    let grammar_chord =
        modifiers == KeyModifiers::CONTROL && matches!(code, KeyCode::Char('d' | 'u' | 'r' | 'c'));
    if chord && matches!(code, KeyCode::Char(_)) && !grammar_chord {
        state.reset_pending();
        return Action::Noop;
    }

    // Resolve a pending `z` chord (`zz`, `zt`, `zb`).
    if state.pending_z {
        state.pending_z = false;
        if let KeyCode::Char(c) = code {
            return match c {
                'z' => Action::ScrollCursorTo(ScrollPos::Center),
                't' => Action::ScrollCursorTo(ScrollPos::Top),
                'b' => Action::ScrollCursorTo(ScrollPos::Bottom),
                _ => Action::Noop,
            };
        }
        return Action::Noop;
    }

    // Resolve a pending find/till — `f` `t` `F` `T` waiting for a target
    // char. Falls back to a no-op when the keystroke isn't a printable char.
    if let Some(kind) = state.pending_find_kind {
        let target = match code {
            KeyCode::Char(c) => c,
            _ => {
                state.pending_find_kind = None;
                state.pending_operator = None;
                return Action::Noop;
            }
        };
        state.pending_find_kind = None;
        let motion = find_kind_to_motion(kind, target);
        let count = state.take_count();
        if let Some((op, op_count)) = state.pending_operator.take() {
            return Action::OperatorMotion(op, motion, op_count.max(1) * count.max(1));
        }
        return Action::Motion(motion, count);
    }

    // Resolve a pending text object first — `d` `i` `w` arriving here
    // with `pending_textobj_inner = Some(true)` and `pending_operator`
    // still set, expecting `w`/`"`/`(`/etc. to complete the trigram.
    if let Some(inner) = state.pending_textobj_inner {
        let target = match code {
            KeyCode::Char(c) => c,
            _ => {
                // Anything non-char cancels.
                state.pending_operator = None;
                state.pending_textobj_inner = None;
                return Action::Noop;
            }
        };
        let around = !inner;
        if let Some(textobj) = build_textobject(around, target) {
            let (op, op_count) = state
                .pending_operator
                .take()
                .unwrap_or((Operator::Delete, 1));
            state.pending_textobj_inner = None;
            return Action::OperatorTextObject(op, textobj, op_count.max(1));
        }
        // Unknown target — abort the whole operator chain silently.
        state.pending_operator = None;
        state.pending_textobj_inner = None;
        return Action::Noop;
    }

    // Digit accumulation. `0` is special: with no pending count it is
    // the LineStart motion (which may compose with a pending operator).
    if let KeyCode::Char(c) = code {
        if c.is_ascii_digit() {
            let d = c.to_digit(10).unwrap() as usize;
            if d == 0 && state.pending_count.is_none() {
                if let Some((op, op_count)) = state.pending_operator.take() {
                    return Action::OperatorMotion(op, Motion::LineStart, op_count.max(1));
                }
                return Action::Motion(Motion::LineStart, 1);
            }
            state.push_digit(d);
            return Action::Noop;
        }
    }

    // `z` (no modifier) starts the scroll-positioning chord.
    // Counts before `z` aren't supported (vim's behavior here is
    // niche — `<n>zz` sets scrolloff to N — and not supported).
    if modifiers == KeyModifiers::NONE
        && matches!(code, KeyCode::Char('z'))
        && state.pending_operator.is_none()
        && !state.pending_g
    {
        state.pending_z = true;
        return Action::Noop;
    }

    // Resolve `gg` (the second `g`).
    if state.pending_g {
        state.pending_g = false;
        if let KeyCode::Char('g') = code {
            let count = state.take_count();
            if let Some((op, op_count)) = state.pending_operator.take() {
                let motion = if count > 1 {
                    Motion::GotoLine(count)
                } else {
                    Motion::DocStart
                };
                return Action::OperatorMotion(op, motion, op_count.max(1));
            }
            return if count > 1 {
                Action::Motion(Motion::GotoLine(count), 1)
            } else {
                Action::Motion(Motion::DocStart, 1)
            };
        }
        // `gv` — reselect the last visual region. Vim convention.
        if let KeyCode::Char('v') = code {
            state.take_count();
            return Action::ReselectVisual;
        }
        // Any other `g` command is unknown: drop the whole chord, like
        // vim does, so a remapped `g` binding never leaks its keys.
        state.take_count();
        state.pending_operator = None;
        return Action::Noop;
    }

    let explicit_count = state.pending_count;
    let count = state.take_count();

    // Operator-pending branch. `d`/`c`/`y` set state.pending_operator;
    // the next keystroke either doubles (linewise) or supplies a motion.
    if let Some((op, op_count)) = state.pending_operator {
        // `dd`, `cc`, `yy` — linewise shortcut.
        if doubled_for(op, code) {
            state.pending_operator = None;
            return Action::OperatorLinewise(op, op_count.max(1) * count.max(1));
        }
        // `dgg`, `cgg`, `ygg` — defer to the next keystroke.
        if let KeyCode::Char('g') = code {
            state.pending_count = if count > 1 { Some(count) } else { None };
            state.pending_g = true;
            return Action::Noop;
        }
        if let KeyCode::Char('G') = code {
            state.pending_operator = None;
            let motion = if count > 1 {
                Motion::GotoLine(count)
            } else {
                Motion::DocEnd
            };
            return Action::OperatorMotion(op, motion, op_count.max(1));
        }
        // Plain motion.
        if let Some(m) = try_motion(key) {
            state.pending_operator = None;
            return Action::OperatorMotion(op, m, op_count.max(1) * count.max(1));
        }
        // Find/till prefix — `df<c>`, `dt<c>`, etc. Stash the combined
        // count and let the pending-find resolver at the top of
        // `parse_normal` produce the OperatorMotion next tick.
        if let Some(kind) = key_to_find_kind(modifiers, code) {
            state.pending_find_kind = Some(kind);
            state.pending_operator = Some((op, op_count.max(1) * count.max(1)));
            return Action::Noop;
        }
        // Repeat last find — `d;` / `d,`.
        if let KeyCode::Char(';') = code {
            if let Some(m) = state.last_find {
                state.pending_operator = None;
                return Action::OperatorMotion(op, m, op_count.max(1) * count.max(1));
            }
            state.pending_operator = None;
            return Action::Noop;
        }
        if let KeyCode::Char(',') = code {
            if let Some(m) = state.last_find.and_then(Motion::reverse_find) {
                state.pending_operator = None;
                return Action::OperatorMotion(op, m, op_count.max(1) * count.max(1));
            }
            state.pending_operator = None;
            return Action::Noop;
        }
        // Mark motion — `d'a`, `` y`a ``: the mark name comes next.
        if let KeyCode::Char(c @ ('\'' | '`')) = code {
            state.pending_operator = Some((op, op_count.max(1) * count.max(1)));
            state.pending_arg = Some(crate::vim::state::ArgCmd::JumpMark {
                linewise: c == '\'',
            });
            return Action::Noop;
        }
        // Text-object prefix. `i` or `a` starts the trigram; the next
        // keystroke (handled at the top of `parse_normal`) supplies the
        // target char and produces an [`Action::OperatorTextObject`].
        match (modifiers, code) {
            (KeyModifiers::NONE | KeyModifiers::SHIFT, KeyCode::Char('i')) => {
                state.pending_textobj_inner = Some(true);
                // Stash the count back so it's available when we resolve.
                state.pending_operator = Some((op, op_count.max(1) * count.max(1)));
                return Action::Noop;
            }
            (KeyModifiers::NONE | KeyModifiers::SHIFT, KeyCode::Char('a')) => {
                state.pending_textobj_inner = Some(false);
                state.pending_operator = Some((op, op_count.max(1) * count.max(1)));
                return Action::Noop;
            }
            _ => {}
        }
        // A search motion under an operator is not supported: the
        // operator is dropped and the prompt opens, so the pattern keys
        // are typed into it instead of running as commands.
        if let KeyCode::Char(c @ ('/' | '?')) = code {
            state.pending_operator = None;
            return Action::EnterSearch(c == '/');
        }
        // Unrecognized → cancel the operator silently.
        state.pending_operator = None;
        return Action::Noop;
    }

    // No operator pending — interpret the keystroke as a fresh command.

    // Operators (entry).
    if let Some(op) = key_to_operator(modifiers, code) {
        state.pending_operator = Some((op, count));
        return Action::Noop;
    }

    // Find/till entry.
    if let Some(kind) = key_to_find_kind(modifiers, code) {
        state.pending_find_kind = Some(kind);
        // Stash count so the resolver consumes it.
        state.pending_count = if count > 1 { Some(count) } else { None };
        return Action::Noop;
    }

    // Repeat last find — `;` / `,`.
    if let KeyCode::Char(';') = code {
        if let Some(m) = state.last_find {
            return Action::Motion(m, count);
        }
        return Action::Noop;
    }
    if let KeyCode::Char(',') = code {
        if let Some(m) = state.last_find.and_then(Motion::reverse_find) {
            return Action::Motion(m, count);
        }
        return Action::Noop;
    }

    // Plain motion?
    if let Some(m) = try_motion(key) {
        return Action::Motion(m, count);
    }

    match (modifiers, code) {
        // gg / G with optional count — these need state.
        (_, KeyCode::Char('g')) => {
            state.pending_count = if count > 1 { Some(count) } else { None };
            state.pending_g = true;
            Action::Noop
        }
        (_, KeyCode::Char('G')) => {
            if count > 1 {
                Action::Motion(Motion::GotoLine(count), 1)
            } else {
                Action::Motion(Motion::DocEnd, 1)
            }
        }

        // Insert variants; the count repeats the typed text on `<Esc>`.
        (_, KeyCode::Char(c @ ('i' | 'a' | 'I' | 'A' | 'o' | 'O'))) => {
            state.insert_count = count;
            Action::EnterInsert(match c {
                'i' => InsertPos::Current,
                'a' => InsertPos::After,
                'I' => InsertPos::LineStart,
                'A' => InsertPos::LineEnd,
                'o' => InsertPos::LineBelow,
                _ => InsertPos::LineAbove,
            })
        }

        // Operator shortcuts (uppercase). All of these decompose into
        // `<op><motion>` or `<op><op>` so the operator engine handles them.
        (_, KeyCode::Char('D')) => Action::OperatorMotion(Operator::Delete, Motion::LineEnd, count),
        (_, KeyCode::Char('C')) => Action::OperatorMotion(Operator::Change, Motion::LineEnd, count),
        (_, KeyCode::Char('Y')) => Action::OperatorLinewise(Operator::Yank, count),
        (_, KeyCode::Char('x')) => Action::OperatorMotion(Operator::Delete, Motion::Right, count),
        (_, KeyCode::Char('X')) => Action::OperatorMotion(Operator::Delete, Motion::Left, count),
        (_, KeyCode::Char('s')) => Action::OperatorMotion(Operator::Change, Motion::Right, count),
        (_, KeyCode::Char('S')) => Action::OperatorLinewise(Operator::Change, count),

        // Visual mode entry — `v` charwise, `V` linewise. The dispatch
        // layer captures the current cursor as the anchor.
        (KeyModifiers::NONE | KeyModifiers::SHIFT, KeyCode::Char('v')) => Action::EnterVisual,
        (_, KeyCode::Char('V')) => Action::EnterVisualLine,

        // Paste. Excluding Ctrl so a `Ctrl+P` binding never pastes.
        (KeyModifiers::NONE, KeyCode::Char('p')) => Action::Paste(PastePos::After, count),
        (KeyModifiers::NONE | KeyModifiers::SHIFT, KeyCode::Char('P')) => {
            Action::Paste(PastePos::Before, count)
        }

        // History.
        (KeyModifiers::NONE, KeyCode::Char('u')) => Action::Undo,
        (KeyModifiers::CONTROL, KeyCode::Char('r')) => Action::Redo,
        (KeyModifiers::NONE, KeyCode::Char('.')) => {
            Action::RepeatChange(explicit_count.unwrap_or(0))
        }

        // Search entry + repeat.
        (KeyModifiers::NONE | KeyModifiers::SHIFT, KeyCode::Char('/')) => Action::EnterSearch(true),
        (KeyModifiers::NONE | KeyModifiers::SHIFT, KeyCode::Char('?')) => {
            Action::EnterSearch(false)
        }
        (KeyModifiers::NONE, KeyCode::Char('n')) => Action::SearchRepeat { reverse: false },
        (_, KeyCode::Char('N')) => Action::SearchRepeat { reverse: true },

        // Command-line entry.
        (KeyModifiers::NONE | KeyModifiers::SHIFT, KeyCode::Char(':')) => Action::EnterCmdline,

        // Emergency quit.
        (KeyModifiers::CONTROL, KeyCode::Char('c')) => Action::Quit,

        // Commands that take one argument key: registers, marks, macros.
        (_, KeyCode::Char(c @ ('"' | 'q' | 'm' | '\'' | '`' | '@'))) => {
            super::normal_args::begin(state, c, count).unwrap_or(Action::Noop)
        }

        _ => normal_ext::command(state, key, count),
    }
}

#[cfg(test)]
#[path = "normal_tests.rs"]
mod tests;
