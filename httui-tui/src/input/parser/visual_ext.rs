//! Visual-mode keys beyond the basic verbs: `f` `t` `F` `T` `;` `,`,
//! `n` `N`, switching `v` ↔ `V`, the edits `~` `u` `U` `>` `<` `J` `r`
//! (and `g~` `gu` `gU` `gJ`), the linewise verbs `D` `X` `Y` `C` `R`,
//! surround `S`, and `ge` `gE` `g_` `gn` `gN`.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::input::action::Action;
use crate::input::parser::normal_ext::replace_char;
use crate::input::parser::{find_kind_to_motion, key_to_find_kind};
use crate::input::types::{
    EditCmd, EditTarget, Motion, Operator, SurroundCmd, TextObject, Transform,
};
use crate::vim::mode::Mode;
use crate::vim::state::VimState;

/// `None` hands the key to the basic visual parser.
pub(crate) fn pre(state: &mut VimState, key: KeyEvent) -> Option<Action> {
    let KeyEvent {
        code, modifiers, ..
    } = key;
    if state.pending_textobj_inner.is_some() {
        return None;
    }
    if state.edit.pending_replace {
        state.edit.pending_replace = false;
        return Some(match replace_char(key) {
            Some(c) => Action::Edit(EditCmd::Replace(c), 1),
            None => Action::Noop,
        });
    }
    if let Some(kind) = state.pending_find_kind.take() {
        let count = state.take_count();
        return Some(match code {
            KeyCode::Char(c) => Action::Motion(find_kind_to_motion(kind, c), count),
            _ => Action::Noop,
        });
    }
    if modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SUPER) {
        return None;
    }
    let KeyCode::Char(c) = code else {
        return None;
    };
    if state.pending_g {
        return g_command(state, c);
    }
    let edit =
        |t: Transform, n: usize| Some(Action::Edit(EditCmd::Transform(t, EditTarget::Visual), n));
    match c {
        'V' if state.mode == Mode::Visual => switch(state, Mode::VisualLine),
        'v' if state.mode == Mode::VisualLine => switch(state, Mode::Visual),
        'f' | 'F' | 't' | 'T' => {
            state.pending_find_kind = key_to_find_kind(modifiers, code);
            Some(Action::Noop)
        }
        ';' | ',' => {
            let count = state.take_count();
            let last = state.last_find;
            let m = if c == ';' {
                last
            } else {
                last.and_then(Motion::reverse_find)
            };
            Some(m.map_or(Action::Noop, |m| Action::Motion(m, count)))
        }
        'n' | 'N' => {
            let count = state.take_count();
            Some(Action::Motion(
                Motion::SearchNext { reverse: c == 'N' },
                count,
            ))
        }
        '~' => edit(Transform::ToggleCase, 1),
        'u' => edit(Transform::Lower, 1),
        'U' => edit(Transform::Upper, 1),
        '>' => edit(Transform::ShiftRight, state.take_count()),
        '<' => edit(Transform::ShiftLeft, state.take_count()),
        'J' => Some(Action::Edit(EditCmd::Join { spaces: true }, 0)),
        'r' => {
            state.edit.pending_replace = true;
            Some(Action::Noop)
        }
        'D' | 'X' => linewise(state, Operator::Delete),
        'Y' => linewise(state, Operator::Yank),
        'C' | 'R' => linewise(state, Operator::Change),
        'S' => Some(Action::Edit(
            EditCmd::Surround(SurroundCmd::Visual),
            state.take_count(),
        )),
        _ => None,
    }
}

fn g_command(state: &mut VimState, c: char) -> Option<Action> {
    let motion = match c {
        'e' => Some(Motion::WordEndBackward),
        'E' => Some(Motion::BigWordEndBackward),
        '_' => Some(Motion::LastNonBlank),
        _ => None,
    };
    let action = if let Some(m) = motion {
        Action::Motion(m, state.take_count())
    } else {
        let edit = |t| Action::Edit(EditCmd::Transform(t, EditTarget::Visual), 1);
        match c {
            'n' | 'N' => {
                Action::VisualSelectTextObject(TextObject::SearchMatch { forward: c == 'n' })
            }
            'J' => Action::Edit(EditCmd::Join { spaces: false }, 0),
            '~' => edit(Transform::ToggleCase),
            'u' => edit(Transform::Lower),
            'U' => edit(Transform::Upper),
            _ => return None,
        }
    };
    state.pending_g = false;
    Some(action)
}

fn switch(state: &mut VimState, mode: Mode) -> Option<Action> {
    state.mode = mode;
    state.reset_pending();
    Some(Action::Noop)
}

/// `D` / `X` / `Y` / `C` / `S` / `R` work on whole lines.
fn linewise(state: &mut VimState, op: Operator) -> Option<Action> {
    state.mode = Mode::VisualLine;
    Some(Action::VisualOperator(op))
}

#[cfg(test)]
#[path = "visual_ext_tests.rs"]
mod tests;
