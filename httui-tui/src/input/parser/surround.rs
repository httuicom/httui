//! Surround keys in the normal-mode grammar: `s` right after `y` / `d` /
//! `c` starts `ys` / `ds` / `cs`; after `ys` the core grammar parses
//! the motion or text object under a placeholder `y` (`s` = the line),
//! and the next key is the surrounding char a waiting command reads.
//! Any other key there cancels the command without running.

use crossterm::event::KeyEvent;

use crate::input::action::Action;
use crate::input::keynorm::typed_char;
use crate::input::types::{EditCmd, EditTarget, Motion, Operator, SurroundCmd};
use crate::vim::state::VimState;
use crate::vim::surround::Keys;

fn act(cmd: SurroundCmd, count: usize) -> Action {
    Action::Edit(EditCmd::Surround(cmd), count)
}

/// Keys a surround command reads, ahead of the core grammar.
pub(crate) fn pre(state: &mut VimState, key: KeyEvent) -> Option<Action> {
    match state.edit.surround {
        Some(Keys::Delete { count }) => {
            Some(read(state, key, |c| act(SurroundCmd::Delete(c), count)))
        }
        Some(Keys::Replace { count }) => Some(read(state, key, |c| {
            act(SurroundCmd::ReplaceFrom(c), count)
        })),
        Some(Keys::Char) => Some(read(state, key, |c| act(SurroundCmd::Char(c), 0))),
        Some(Keys::AddMotion { count }) => motion_key(state, key, count),
        None => start(state, key),
    }
}

/// The surrounding char; a key that types none cancels.
fn read(state: &mut VimState, key: KeyEvent, then: impl FnOnce(char) -> Action) -> Action {
    state.edit.surround = None;
    match typed_char(key) {
        Some(c) => then(c),
        None => {
            state.reset_pending();
            Action::Noop
        }
    }
}

/// `s` straight after an operator.
fn start(state: &mut VimState, key: KeyEvent) -> Option<Action> {
    if typed_char(key) != Some('s') || mid_command(state) || state.pending_count.is_some() {
        return None;
    }
    let (op, count) = state.pending_operator?;
    state.edit.surround = Some(match op {
        Operator::Yank => {
            state.pending_operator = Some((Operator::Yank, 1));
            Keys::AddMotion { count }
        }
        Operator::Delete => {
            state.pending_operator = None;
            Keys::Delete { count }
        }
        Operator::Change => {
            state.pending_operator = None;
            Keys::Replace { count }
        }
    });
    Some(Action::Noop)
}

/// A key after `ys`: `s` takes the line (`yss` = `ys_`), `y` cancels,
/// a search motion drops the surround and opens the prompt.
fn motion_key(state: &mut VimState, key: KeyEvent, count: usize) -> Option<Action> {
    if state.pending_operator.is_none() {
        state.edit.surround = None;
        return None;
    }
    if mid_command(state) {
        return None;
    }
    let action = match typed_char(key)? {
        's' if state.pending_count.is_none() => {
            let line = EditTarget::Motion(Motion::LineFirstNonBlank);
            act(SurroundCmd::Target(line, 1), count)
        }
        's' | 'y' => Action::Noop,
        c @ ('/' | '?') => Action::EnterSearch(c == '/'),
        _ => return None,
    };
    state.reset_pending();
    Some(action)
}

/// The core grammar is inside a multi-key piece of the command.
fn mid_command(state: &VimState) -> bool {
    state.pending_g
        || state.pending_textobj_inner.is_some()
        || state.pending_find_kind.is_some()
        || state.pending_arg.is_some()
        || state.edit.pending_transform.is_some()
}

/// The operator action the grammar built under the `ys` placeholder
/// becomes the surround target; a cancelled operator drops the `ys`.
pub(crate) fn finish(state: &mut VimState, action: Action) -> Action {
    let Some(Keys::AddMotion { count }) = state.edit.surround else {
        return action;
    };
    let target = match action {
        Action::OperatorMotion(Operator::Yank, m, n) => (EditTarget::Motion(m), n),
        Action::OperatorTextObject(Operator::Yank, t, n) => (EditTarget::TextObject(t), n),
        _ => {
            if state.pending_operator.is_none() {
                state.edit.surround = None;
            }
            return action;
        }
    };
    state.edit.surround = None;
    act(SurroundCmd::Target(target.0, target.1), count)
}

#[cfg(test)]
#[path = "surround_tests.rs"]
mod tests;
