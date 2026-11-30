//! Keys a form keeps for itself while one of its text fields is open;
//! everything else is forwarded to the editing engine (vim / standard),
//! which edits the field through the `App::document_mut` redirect.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::{ModalKeyCtx, ModalOutcome};
use crate::config::EditorMode;
use crate::input::action::Action;
use crate::vim::mode::Mode;
use crate::vim::VimState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FormKey {
    Submit,
    Cancel,
    Next,
    Prev,
    Paste,
    /// Hand the key to the engine editing the field.
    Forward,
    /// Not a form key and no field open — drop it.
    Ignore,
}

/// The actions one form emits for the claimed keys.
pub(crate) struct FormActions {
    pub submit: Action,
    pub cancel: Action,
    pub next: Option<Action>,
    pub prev: Option<Action>,
}

pub(super) fn engine_busy(vim: &VimState) -> bool {
    matches!(vim.mode, Mode::Insert | Mode::Visual | Mode::VisualLine)
        || vim.pending_count.is_some()
        || vim.pending_g
        || vim.pending_operator.is_some()
        || vim.pending_textobj_inner.is_some()
        || vim.pending_find_kind.is_some()
        || vim.pending_z
}

/// Classify `key` for a form whose focused control is a text field
/// (`on_text`) or a toggle / selector.
///
/// Esc walks out like vim: INSERT / VISUAL / a pending operator first
/// return to NORMAL (the engine handles it), Esc in NORMAL — or in
/// standard mode — cancels the form. In vim NORMAL `j` / `k` move
/// between fields; Enter always submits (fields are single-line).
pub(crate) fn classify(key: KeyEvent, ctx: &ModalKeyCtx<'_>, on_text: bool) -> FormKey {
    let vim = ctx.editor_mode == EditorMode::Vim;
    let busy = vim && engine_busy(ctx.vim);
    match (key.modifiers, key.code) {
        (KeyModifiers::CONTROL, KeyCode::Char('c')) => FormKey::Cancel,
        (KeyModifiers::CONTROL, KeyCode::Char('v')) if on_text => FormKey::Paste,
        (KeyModifiers::CONTROL, KeyCode::Char('s')) => FormKey::Submit,
        (_, KeyCode::Esc) if on_text && busy => FormKey::Forward,
        (_, KeyCode::Esc) => FormKey::Cancel,
        (_, KeyCode::Enter) => FormKey::Submit,
        (_, KeyCode::Tab) | (_, KeyCode::Down) => FormKey::Next,
        (_, KeyCode::BackTab) | (_, KeyCode::Up) => FormKey::Prev,
        (KeyModifiers::NONE, KeyCode::Char('j')) if vim && !busy => FormKey::Next,
        (KeyModifiers::NONE, KeyCode::Char('k')) if vim && !busy => FormKey::Prev,
        _ if on_text => FormKey::Forward,
        _ => FormKey::Ignore,
    }
}

pub(crate) fn outcome(kind: FormKey, actions: &FormActions) -> ModalOutcome {
    let emit = |a: Option<Action>| a.map(ModalOutcome::Emit).unwrap_or(ModalOutcome::Continue);
    match kind {
        FormKey::Submit => ModalOutcome::Emit(actions.submit),
        FormKey::Cancel => ModalOutcome::Emit(actions.cancel),
        FormKey::Next => emit(actions.next),
        FormKey::Prev => emit(actions.prev),
        FormKey::Paste => ModalOutcome::Emit(Action::PasteSystem),
        FormKey::Forward => ModalOutcome::Forward,
        FormKey::Ignore => ModalOutcome::Continue,
    }
}

/// Engine actions allowed to reach a form field: text editing only.
/// Anything that would act on the app behind the modal (tabs, panes,
/// ex prompt, search, runs, pickers, quit) is dropped. Standard mode's
/// `/` slash trigger is plain typing here.
pub(crate) fn field_action(action: Action) -> Option<Action> {
    match action {
        Action::SlashKey => Some(Action::InsertChar('/')),
        Action::Noop
        | Action::Motion(..)
        | Action::EnterInsert(_)
        | Action::InsertChar(_)
        | Action::DeleteBackward
        | Action::DeleteBackwardStandard
        | Action::DeleteForward
        | Action::ExitInsert
        | Action::OperatorMotion(..)
        | Action::OperatorLinewise(..)
        | Action::OperatorTextObject(..)
        | Action::Paste(..)
        | Action::Undo
        | Action::Redo
        | Action::RepeatChange(_)
        | Action::EnterVisual
        | Action::EnterVisualLine
        | Action::VisualOperator(_)
        | Action::VisualSwap
        | Action::VisualSelectTextObject(_)
        | Action::ExitVisual
        | Action::VisualPaste
        | Action::ReselectVisual
        | Action::SelectExtend(_)
        | Action::ClearSelection
        | Action::Copy
        | Action::Cut
        | Action::PasteSystem => Some(action),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn ctrl(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
    }

    fn classify_in(mode: EditorMode, vim_mode: Mode, k: KeyEvent, on_text: bool) -> FormKey {
        let mut vim = VimState::new();
        vim.mode = vim_mode;
        let ctx = ModalKeyCtx {
            vim: &mut vim,
            editor_mode: mode,
        };
        classify(k, &ctx, on_text)
    }

    #[test]
    fn esc_returns_to_normal_before_cancelling_in_vim() {
        let v = EditorMode::Vim;
        assert_eq!(
            classify_in(v, Mode::Insert, key(KeyCode::Esc), true),
            FormKey::Forward
        );
        assert_eq!(
            classify_in(v, Mode::Visual, key(KeyCode::Esc), true),
            FormKey::Forward
        );
        assert_eq!(
            classify_in(v, Mode::Normal, key(KeyCode::Esc), true),
            FormKey::Cancel
        );
        let s = EditorMode::Standard;
        assert_eq!(
            classify_in(s, Mode::Insert, key(KeyCode::Esc), true),
            FormKey::Cancel
        );
    }

    #[test]
    fn j_k_move_focus_only_in_idle_vim_normal() {
        let v = EditorMode::Vim;
        let j = key(KeyCode::Char('j'));
        assert_eq!(classify_in(v, Mode::Normal, j, true), FormKey::Next);
        assert_eq!(
            classify_in(v, Mode::Normal, key(KeyCode::Char('k')), true),
            FormKey::Prev
        );
        assert_eq!(
            classify_in(v, Mode::Insert, j, true),
            FormKey::Forward,
            "typed"
        );
        assert_eq!(
            classify_in(EditorMode::Standard, Mode::Normal, j, true),
            FormKey::Forward
        );
        let mut vim = VimState::new();
        vim.pending_operator = Some((crate::input::types::Operator::Delete, 1));
        let ctx = ModalKeyCtx {
            vim: &mut vim,
            editor_mode: v,
        };
        assert_eq!(
            classify(j, &ctx, true),
            FormKey::Forward,
            "`dj` stays an operator"
        );
    }

    #[test]
    fn form_keys_and_forwarding() {
        let v = EditorMode::Vim;
        assert_eq!(
            classify_in(v, Mode::Insert, key(KeyCode::Enter), true),
            FormKey::Submit
        );
        assert_eq!(
            classify_in(v, Mode::Insert, key(KeyCode::Tab), true),
            FormKey::Next
        );
        assert_eq!(
            classify_in(v, Mode::Insert, key(KeyCode::BackTab), true),
            FormKey::Prev
        );
        assert_eq!(
            classify_in(v, Mode::Insert, key(KeyCode::Up), true),
            FormKey::Prev
        );
        assert_eq!(
            classify_in(v, Mode::Insert, ctrl('c'), true),
            FormKey::Cancel
        );
        assert_eq!(
            classify_in(v, Mode::Insert, ctrl('s'), true),
            FormKey::Submit
        );
        assert_eq!(
            classify_in(v, Mode::Insert, ctrl('v'), true),
            FormKey::Paste
        );
        assert_eq!(
            classify_in(v, Mode::Normal, key(KeyCode::Char('w')), true),
            FormKey::Forward
        );
        assert_eq!(
            classify_in(v, Mode::Normal, key(KeyCode::Char('w')), false),
            FormKey::Ignore
        );
        assert_eq!(
            classify_in(v, Mode::Normal, ctrl('v'), false),
            FormKey::Ignore
        );
    }

    #[test]
    fn outcome_maps_kinds_to_the_form_actions() {
        let a = FormActions {
            submit: Action::EnvFormSubmit,
            cancel: Action::CloseEnvForm,
            next: None,
            prev: Some(Action::VarFormFocusPrev),
        };
        assert!(matches!(
            outcome(FormKey::Submit, &a),
            ModalOutcome::Emit(Action::EnvFormSubmit)
        ));
        assert!(matches!(
            outcome(FormKey::Cancel, &a),
            ModalOutcome::Emit(Action::CloseEnvForm)
        ));
        assert!(matches!(outcome(FormKey::Next, &a), ModalOutcome::Continue));
        assert!(matches!(
            outcome(FormKey::Prev, &a),
            ModalOutcome::Emit(Action::VarFormFocusPrev)
        ));
        assert!(matches!(
            outcome(FormKey::Paste, &a),
            ModalOutcome::Emit(Action::PasteSystem)
        ));
        assert!(matches!(
            outcome(FormKey::Forward, &a),
            ModalOutcome::Forward
        ));
        assert!(matches!(
            outcome(FormKey::Ignore, &a),
            ModalOutcome::Continue
        ));
    }

    #[test]
    fn field_action_allows_editing_only() {
        assert_eq!(
            field_action(Action::InsertChar('x')),
            Some(Action::InsertChar('x'))
        );
        assert_eq!(
            field_action(Action::SlashKey),
            Some(Action::InsertChar('/'))
        );
        assert_eq!(field_action(Action::Undo), Some(Action::Undo));
        assert_eq!(
            field_action(Action::InsertNewline),
            None,
            "single-line fields"
        );
        assert_eq!(field_action(Action::EnterCmdline), None);
        assert_eq!(field_action(Action::TabNext), None);
        assert_eq!(field_action(Action::RunBlock), None);
        assert_eq!(field_action(Action::Quit), None);
    }
}
