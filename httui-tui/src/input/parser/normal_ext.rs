//! Normal-mode keys outside the core d / c / y grammar: `r` `R` `J`
//! `~` `>` `<` `Ctrl-A` `Ctrl-X` `*` `#`, the `g` commands of those
//! families (`gJ` `g~` `gu` `gU` `ge` `gE` `g_` `gn` `gN` `g*` `g#`),
//! search as an operator motion (`d/pat<CR>`, `dn`) and `{N}%`.
//!
//! The case / shift operators reuse the core operator grammar: they
//! park a placeholder `y` in `pending_operator`, and [`finish`] turns
//! the operator action it produces into the edit.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::input::action::Action;
use crate::input::keynorm::typed_char;
use crate::input::types::{EditCmd, EditTarget, Motion, Operator, TextObject, Transform};
use crate::vim::state::VimState;

/// Keys resolving a state this module owns, before the core grammar.
pub(crate) fn pre(state: &mut VimState, key: KeyEvent) -> Option<Action> {
    if let Some(action) = super::surround::pre(state, key) {
        return Some(action);
    }
    let code = key.code;
    if state.edit.pending_replace {
        state.edit.pending_replace = false;
        let count = state.take_count();
        return Some(match replace_char(key) {
            Some(c) => Action::Edit(EditCmd::Replace(c), count),
            None => {
                state.reset_pending();
                Action::Noop
            }
        });
    }
    if state.pending_find_kind.is_some()
        || state.pending_textobj_inner.is_some()
        || state.pending_z
        || state.pending_arg.is_some()
    {
        return None;
    }
    if let Some(t) = state.edit.pending_transform {
        let doubled = matches!(
            (t, code),
            (Transform::ToggleCase, KeyCode::Char('~'))
                | (Transform::Lower, KeyCode::Char('u'))
                | (Transform::Upper, KeyCode::Char('U'))
        );
        let shift_doubled = matches!(
            (t, code),
            (Transform::ShiftRight, KeyCode::Char('>'))
                | (Transform::ShiftLeft, KeyCode::Char('<'))
        );
        // `g~~` / `g~g~`, `guu` / `gugu`, `gUU` / `gUgU`, `>>`, `<<`.
        if doubled || (shift_doubled && !state.pending_g) {
            state.pending_g = false;
            let (_, op_count) = state.pending_operator.take().unwrap_or((Operator::Yank, 1));
            let count = op_count.max(1) * state.take_count();
            state.edit.pending_transform = None;
            return Some(Action::Edit(
                EditCmd::Transform(t, EditTarget::Lines),
                count,
            ));
        }
        return None;
    }
    if state.pending_g {
        return g_command(state, code);
    }
    if key.modifiers == KeyModifiers::CONTROL
        && matches!(code, KeyCode::Char('a' | 'x'))
        && state.pending_operator.is_none()
    {
        let count = state.take_count();
        return Some(command(state, key, count));
    }
    if let Some((op, op_count)) = state.pending_operator {
        let count = || op_count.max(1);
        match code {
            KeyCode::Char(c @ ('/' | '?')) => {
                let total = count() * state.take_count();
                state.pending_operator = None;
                state.edit.search_operator = Some((op, total));
                return Some(Action::EnterSearch(c == '/'));
            }
            KeyCode::Char(c @ ('n' | 'N')) => {
                let total = count() * state.take_count();
                state.pending_operator = None;
                let motion = Motion::SearchNext { reverse: c == 'N' };
                return Some(Action::OperatorMotion(op, motion, total));
            }
            _ => {}
        }
    }
    if code == KeyCode::Char('%') && state.pending_count.is_some() {
        let count = state.take_count();
        return Some(match state.pending_operator.take() {
            Some((op, _)) => Action::OperatorMotion(op, Motion::Percent, count),
            None => Action::Motion(Motion::Percent, count),
        });
    }
    None
}

/// The second key of a `g` command this module owns; `None` hands the
/// key back to the core grammar.
fn g_command(state: &mut VimState, code: KeyCode) -> Option<Action> {
    let KeyCode::Char(c) = code else {
        return None;
    };
    let motion = match c {
        'e' => Some(Motion::WordEndBackward),
        'E' => Some(Motion::BigWordEndBackward),
        '_' => Some(Motion::LastNonBlank),
        _ => None,
    };
    if let Some(m) = motion {
        state.pending_g = false;
        let count = state.take_count();
        return Some(match state.pending_operator.take() {
            Some((op, op_count)) => Action::OperatorMotion(op, m, op_count.max(1) * count),
            None => Action::Motion(m, count),
        });
    }
    if let 'n' | 'N' = c {
        state.pending_g = false;
        let count = state.take_count();
        let obj = TextObject::SearchMatch { forward: c == 'n' };
        return Some(match state.pending_operator.take() {
            Some((op, op_count)) => Action::OperatorTextObject(op, obj, op_count.max(1) * count),
            None => Action::VisualSelectTextObject(obj),
        });
    }
    if state.pending_operator.is_some() {
        return None;
    }
    let action = match c {
        'J' => Action::Edit(EditCmd::Join { spaces: false }, state.take_count()),
        '*' | '#' => Action::SearchWord {
            forward: c == '*',
            whole: false,
        },
        '~' | 'u' | 'U' => {
            let t = match c {
                '~' => Transform::ToggleCase,
                'u' => Transform::Lower,
                _ => Transform::Upper,
            };
            start_transform(state, t);
            Action::Noop
        }
        _ => return None,
    };
    state.pending_g = false;
    Some(action)
}

fn start_transform(state: &mut VimState, t: Transform) {
    let count = state.take_count();
    state.pending_g = false;
    state.edit.pending_transform = Some(t);
    state.pending_operator = Some((Operator::Yank, count));
}

/// A fresh command key the core grammar does not know.
pub(crate) fn command(state: &mut VimState, key: KeyEvent, count: usize) -> Action {
    match (key.modifiers, key.code) {
        (KeyModifiers::CONTROL, KeyCode::Char('a')) => {
            Action::Edit(EditCmd::Increment { down: false }, count)
        }
        (KeyModifiers::CONTROL, KeyCode::Char('x')) => {
            Action::Edit(EditCmd::Increment { down: true }, count)
        }
        (m, _) if m.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) => Action::Noop,
        (_, KeyCode::Char('J')) => Action::Edit(EditCmd::Join { spaces: true }, count),
        (_, KeyCode::Char('~')) => Action::Edit(
            EditCmd::Transform(Transform::ToggleCase, EditTarget::Chars),
            count,
        ),
        (_, KeyCode::Char('R')) => Action::Edit(EditCmd::EnterReplace, count),
        (_, KeyCode::Char('r')) => {
            state.edit.pending_replace = true;
            state.pending_count = (count > 1).then_some(count);
            Action::Noop
        }
        (_, KeyCode::Char(c @ ('>' | '<'))) => {
            state.pending_count = (count > 1).then_some(count);
            let t = if c == '>' {
                Transform::ShiftRight
            } else {
                Transform::ShiftLeft
            };
            start_transform(state, t);
            Action::Noop
        }
        (_, KeyCode::Char(c @ ('*' | '#'))) => Action::SearchWord {
            forward: c == '*',
            whole: true,
        },
        _ => Action::Noop,
    }
}

/// Turn the operator action a pending surround / case / shift command
/// produced into its edit; drop the command when the grammar cancelled.
pub(crate) fn finish(state: &mut VimState, action: Action) -> Action {
    let action = super::surround::finish(state, action);
    let Some(t) = state.edit.pending_transform else {
        return action;
    };
    let target = match action {
        Action::OperatorMotion(Operator::Yank, m, c) => Some((EditTarget::Motion(m), c)),
        Action::OperatorLinewise(Operator::Yank, c) => Some((EditTarget::Lines, c)),
        Action::OperatorTextObject(Operator::Yank, obj, c) => {
            Some((EditTarget::TextObject(obj), c))
        }
        _ => None,
    };
    match target {
        Some((target, c)) => {
            state.edit.pending_transform = None;
            Action::Edit(EditCmd::Transform(t, target), c)
        }
        None => {
            if state.pending_operator.is_none() {
                state.edit.pending_transform = None;
            }
            action
        }
    }
}

/// The replacement char of `r`: `<CR>` breaks the line, `<Tab>` is a
/// tab, `<Esc>` and other non-text keys cancel.
pub(crate) fn replace_char(key: KeyEvent) -> Option<char> {
    match key.code {
        KeyCode::Enter => Some('\n'),
        KeyCode::Tab => Some('\t'),
        _ => typed_char(key),
    }
}

#[cfg(test)]
#[path = "normal_ext_tests.rs"]
mod tests;
