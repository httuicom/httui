//! Modal / picker mode key decoders (DB row-detail, HTTP response
//! detail, connection / tab / template / environment / export pickers,
//! DB settings + confirm, content search, block history) plus the
//! shared `is_blocked_in_modal` guard. Mechanically moved out of
//! `vim/parser.rs` (tui-v2 vertical 1, fase 1 p3d) with no logic change.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::input::action::Action;
use crate::input::parser::normal::parse_normal;
use crate::input::types::Operator;
use crate::vim::state::VimState;

/// Translate one key while the DB row-detail modal is open. The
/// modal is "the active buffer, but read-only" — `app.document_mut()`
/// redirects to its body doc, so we delegate parsing to
/// `parse_normal` and let the dispatch engine work normally. The
/// only exceptions are:
///
/// 1. modal-specific shortcuts (`Ctrl-C` closes, `Y` copies the row
///    as JSON). Note: `Esc` and `q` are NOT close shortcuts — they
///    keep their vim semantics (`Esc` clears a pending chord, `q`
///    starts macro recording — currently a no-op);
/// 2. actions that would mutate the buffer (insert, edit, paste,
///    undo, delete/change operators) — replaced with Noop so the
///    modal stays read-only;
/// 3. actions that would escape the modal's focus (window/tab/quit/
///    file-tree/quick-open/run-block) — also Noop, the modal owns
///    the keyboard until it's dismissed.
pub fn parse_db_row_detail(state: &mut VimState, key: KeyEvent) -> Action {
    let KeyEvent {
        code, modifiers, ..
    } = key;
    match (modifiers, code) {
        // Close arrives as `Ctrl-C`: `modal::close_keys` turns `Esc`
        // and `q` into it only while no chord is pending, so an `Esc`
        // that clears a count or an operator never closes the modal.
        (KeyModifiers::CONTROL, KeyCode::Char('c')) => return Action::CloseDbRowDetail,
        // `Y` (uppercase) → copy the whole row as JSON. Distinct
        // from `y` so the standard yank chord family (`yy`, `y$`,
        // `yi{`, `yiw`, etc.) keeps working — those would otherwise
        // be eaten by a standalone `y` intercept the moment it
        // fires.
        (KeyModifiers::SHIFT, KeyCode::Char('Y'))
            if state.pending_count.is_none()
                && state.pending_operator.is_none()
                && !state.pending_window =>
        {
            return Action::CopyDbRowDetailJson;
        }
        _ => {}
    }
    let action = parse_normal(state, key);
    if is_blocked_in_modal(&action) {
        Action::Noop
    } else {
        action
    }
}

/// Decide whether an `Action` produced by `parse_normal` should be
/// suppressed inside the row-detail modal. Three categories:
///
/// - **Mutations**: the modal is read-only. Any action that would
///   change buffer contents (insert, delete, paste, undo, redo,
///   delete/change operators, `.` repeat) is dropped.
/// - **Mode transitions** (search, visual, ex): allowed in a normal
///   buffer, but they swap `app.vim.mode` away from `DbRowDetail`,
///   which breaks the modal's render path. Supporting them properly
///   needs a "return to modal mode after the transient mode exits"
///   plumbing — deferred. Until then, block.
/// - **Focus escapes**: the modal owns input until dismissed. Window
///   ops, tab nav, file-tree, quick-open, run-block, quit — none of
///   these should fire while the modal is up.
pub(crate) fn is_blocked_in_modal(action: &Action) -> bool {
    use Operator::{Change, Delete};
    matches!(
        action,
        // Mutations.
        Action::EnterInsert(_)
            | Action::ExitInsert
            | Action::InsertChar(_)
            | Action::InsertNewline
            | Action::DeleteBackward
            | Action::DeleteForward
            | Action::Paste(..)
            | Action::Undo
            | Action::Redo
            | Action::RepeatChange(_)
            | Action::OperatorMotion(Delete | Change, _, _)
            | Action::OperatorTextObject(Delete | Change, _, _)
            | Action::OperatorLinewise(Delete | Change, _)
            | Action::VisualOperator(Delete | Change)
            // Mode transitions that would break the modal's render
            // path. Search and ex are still blocked — supporting
            // them needs a "return to modal mode after the transient
            // mode exits" plumbing. Visual mode IS supported: the
            // modal renders whenever `Modal::DbRowDetail` occupies
            // `app.modal`, independent of `app.vim.mode`, and the
            // dispatch restores `Mode::DbRowDetail` after the visual op.
            | Action::EnterSearch(_)
            | Action::SearchExecute
            | Action::SearchRepeat { .. }
            | Action::EnterCmdline
            // Focus escapes.
            | Action::Window(_)
            | Action::TabPrev
            | Action::TabNext
            | Action::TabGoto(_)
            | Action::FocusSwap
            | Action::TreeToggle
            | Action::EnterQuickOpen
            | Action::Quit
            | Action::RunBlock
            | Action::OpenDbRowDetail
            | Action::ExplainBlock
            | Action::OpenEnvironmentPicker
            | Action::OpenHelp
            | Action::OpenBlockTemplatePicker
            | Action::OpenTabPicker
    )
}

/// Parser for `Mode::HttpResponseDetail`. Mirrors
/// [`parse_db_row_detail`]: read-only modal, motions are routed at the
/// modal's sub-`Document`, mutations + focus escapes are filtered out.
/// Two modal-specific shortcuts:
///
/// - `Ctrl-C` → close the modal.
/// - `Y` (uppercase) → copy the full response body to the clipboard.
///
/// `Esc` and `q` keep their normal vim semantics (cancel pending
/// chord and macro-record start, respectively) so a stray keystroke
/// during a `yi{` chord doesn't teleport-close the modal.
pub fn parse_http_response_detail(state: &mut VimState, key: KeyEvent) -> Action {
    let KeyEvent {
        code, modifiers, ..
    } = key;
    match (modifiers, code) {
        (KeyModifiers::CONTROL, KeyCode::Char('c')) => return Action::CloseHttpResponseDetail,
        (KeyModifiers::SHIFT, KeyCode::Char('Y'))
            if state.pending_count.is_none()
                && state.pending_operator.is_none()
                && !state.pending_window =>
        {
            return Action::CopyHttpResponseBody;
        }
        _ => {}
    }
    let action = parse_normal(state, key);
    if is_blocked_in_modal(&action) {
        Action::Noop
    } else {
        action
    }
}

/// Translate one key while the content-search modal is open.
/// Hybrid of `parse_quickopen` (typing into a LineEdit) and the
/// list-picker pattern (j/k/arrows + Ctrl-n/p navigate selection).
/// `Up`/`Down` and `Ctrl-n`/`Ctrl-p` MOVE the highlight; plain
/// `j`/`k` go INTO the buffer (otherwise typing `j` after a `j`
/// motion would skip a character). Esc/Ctrl-C close.
pub fn parse_content_search(key: KeyEvent) -> Action {
    use crossterm::event::KeyCode::*;
    let KeyEvent {
        code, modifiers, ..
    } = key;
    match (modifiers, code) {
        (_, Esc) => Action::CloseContentSearch,
        (KeyModifiers::CONTROL, Char('c')) => Action::CloseContentSearch,
        (_, Enter) => Action::ConfirmContentSearch,
        // Selection navigation — arrows + Ctrl-n/p only. j/k go
        // into the buffer like quick-open.
        (_, Up) => Action::MoveContentSearchCursor(-1),
        (_, Down) => Action::MoveContentSearchCursor(1),
        (KeyModifiers::CONTROL, Char('n')) => Action::MoveContentSearchCursor(1),
        (KeyModifiers::CONTROL, Char('p')) => Action::MoveContentSearchCursor(-1),
        // LineEdit ops on the query buffer.
        (_, Backspace) => Action::ContentSearchBackspace,
        (_, Delete) => Action::ContentSearchDelete,
        (_, Left) => Action::ContentSearchCursorLeft,
        (_, Right) => Action::ContentSearchCursorRight,
        (_, Home) => Action::ContentSearchCursorHome,
        (_, End) => Action::ContentSearchCursorEnd,
        // Plain or shifted printable char → into the buffer. Chords
        // (Ctrl / Alt / Super) stay out so an unbound one never types.
        _ => match crate::input::keynorm::typed_char(key) {
            Some(c) => Action::ContentSearchChar(c),
            None => Action::Noop,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn with(c: char, mods: KeyModifiers) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), mods)
    }

    #[test]
    fn content_search_decodes_every_key() {
        let cases = [
            (k(KeyCode::Esc), Action::CloseContentSearch),
            (with('c', KeyModifiers::CONTROL), Action::CloseContentSearch),
            (k(KeyCode::Enter), Action::ConfirmContentSearch),
            (k(KeyCode::Up), Action::MoveContentSearchCursor(-1)),
            (k(KeyCode::Down), Action::MoveContentSearchCursor(1)),
            (
                with('n', KeyModifiers::CONTROL),
                Action::MoveContentSearchCursor(1),
            ),
            (
                with('p', KeyModifiers::CONTROL),
                Action::MoveContentSearchCursor(-1),
            ),
            (k(KeyCode::Backspace), Action::ContentSearchBackspace),
            (k(KeyCode::Delete), Action::ContentSearchDelete),
            (k(KeyCode::Left), Action::ContentSearchCursorLeft),
            (k(KeyCode::Right), Action::ContentSearchCursorRight),
            (k(KeyCode::Home), Action::ContentSearchCursorHome),
            (k(KeyCode::End), Action::ContentSearchCursorEnd),
            (k(KeyCode::Char('j')), Action::ContentSearchChar('j')),
            (
                with('J', KeyModifiers::SHIFT),
                Action::ContentSearchChar('J'),
            ),
            (with('z', KeyModifiers::CONTROL), Action::Noop),
            (with('q', KeyModifiers::ALT), Action::Noop),
            (with('q', KeyModifiers::SUPER), Action::Noop),
        ];
        for (key, want) in cases {
            assert_eq!(parse_content_search(key), want, "{key:?}");
        }
    }
}
