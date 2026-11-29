//! Clone-env form keys: the name field edits through the shared form
//! input; the variable checklist keeps its own list keys.

use crate::app::EnvCloneFormFocus;
use crate::input::action::Action;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::form_keys::{classify, outcome, FormActions};
use super::{ModalKeyCtx, ModalOutcome};

/// Tab / BackTab switch Name↔Vars, Enter submits, Esc / Ctrl-C cancel.
/// On Vars, `j`/`k`/arrows move the checklist cursor, `space` toggles
/// a row and `a` toggles all; on Name every other key edits the name.
pub(super) fn env_clone_form_handle_key(
    focus: EnvCloneFormFocus,
    key: KeyEvent,
    ctx: &ModalKeyCtx<'_>,
) -> ModalOutcome {
    if focus == EnvCloneFormFocus::Vars && key.modifiers == KeyModifiers::NONE {
        let list = match key.code {
            KeyCode::Down | KeyCode::Char('j') => Some(Action::EnvCloneFormMoveVarCursor(1)),
            KeyCode::Up | KeyCode::Char('k') => Some(Action::EnvCloneFormMoveVarCursor(-1)),
            KeyCode::Char(' ') => Some(Action::EnvCloneFormToggleVar),
            KeyCode::Char('a') => Some(Action::EnvCloneFormToggleAll),
            _ => None,
        };
        if let Some(action) = list {
            return ModalOutcome::Emit(action);
        }
    }
    let actions = FormActions {
        submit: Action::EnvCloneFormSubmit,
        cancel: Action::CloseEnvCloneForm,
        next: Some(Action::EnvCloneFormFocusToggle),
        prev: Some(Action::EnvCloneFormFocusToggle),
    };
    outcome(
        classify(key, ctx, focus == EnvCloneFormFocus::Name),
        &actions,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{EnvCloneFormState, EnvsPageState, EnvsPaneFocus};
    use crate::config::EditorMode;
    use crate::modal::Modal;
    use crate::vim::mode::Mode;
    use crate::vim::VimState;

    fn k(code: KeyCode, mods: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, mods)
    }

    fn empty_envs_page(focus: EnvsPaneFocus) -> Modal {
        Modal::EnvsPage(EnvsPageState {
            envs: Vec::new(),
            active: None,
            selected_env: 0,
            vars: Vec::new(),
            selected_var: 0,
            focus,
            var_uses: Vec::new(),
        })
    }

    #[test]
    fn envs_page_c_in_envs_focus_emits_open_clone() {
        let mut m = empty_envs_page(EnvsPaneFocus::Envs);
        assert!(matches!(
            m.handle_key(k(KeyCode::Char('c'), KeyModifiers::NONE)),
            ModalOutcome::Emit(Action::OpenEnvCloneForm)
        ));
    }

    #[test]
    fn envs_page_c_in_vars_focus_is_inert() {
        let mut m = empty_envs_page(EnvsPaneFocus::Vars);
        assert!(matches!(
            m.handle_key(k(KeyCode::Char('c'), KeyModifiers::NONE)),
            ModalOutcome::Continue
        ));
    }

    /// Key outcome on a clone form focused on `focus`, with the engine
    /// in `vim_mode` under `editor_mode`.
    fn press(
        focus: EnvCloneFormFocus,
        mode: EditorMode,
        vim_mode: Mode,
        key: KeyEvent,
    ) -> ModalOutcome {
        let mut vim = VimState::new();
        vim.mode = vim_mode;
        let mut ctx = ModalKeyCtx {
            vim: &mut vim,
            editor_mode: mode,
        };
        let mut m = Modal::EnvCloneForm(EnvCloneFormState {
            focus,
            ..Default::default()
        });
        m.handle_key_with_ctx(key, &mut ctx)
    }

    fn std_press(focus: EnvCloneFormFocus, key: KeyEvent) -> ModalOutcome {
        press(focus, EditorMode::Standard, Mode::Insert, key)
    }

    #[test]
    fn form_keys_close_submit_and_switch_focus() {
        use EnvCloneFormFocus::{Name, Vars};
        assert!(matches!(
            std_press(Name, k(KeyCode::Esc, KeyModifiers::NONE)),
            ModalOutcome::Emit(Action::CloseEnvCloneForm)
        ));
        assert!(matches!(
            std_press(Vars, k(KeyCode::Char('c'), KeyModifiers::CONTROL)),
            ModalOutcome::Emit(Action::CloseEnvCloneForm)
        ));
        assert!(matches!(
            std_press(Name, k(KeyCode::Enter, KeyModifiers::NONE)),
            ModalOutcome::Emit(Action::EnvCloneFormSubmit)
        ));
        assert!(matches!(
            std_press(Name, k(KeyCode::Tab, KeyModifiers::NONE)),
            ModalOutcome::Emit(Action::EnvCloneFormFocusToggle)
        ));
        assert!(matches!(
            std_press(Vars, k(KeyCode::BackTab, KeyModifiers::SHIFT)),
            ModalOutcome::Emit(Action::EnvCloneFormFocusToggle)
        ));
        assert!(matches!(
            std_press(Name, k(KeyCode::Down, KeyModifiers::NONE)),
            ModalOutcome::Emit(Action::EnvCloneFormFocusToggle)
        ));
    }

    #[test]
    fn vars_focus_drives_the_checklist() {
        use EnvCloneFormFocus::Vars;
        for (code, want) in [
            (KeyCode::Down, Action::EnvCloneFormMoveVarCursor(1)),
            (KeyCode::Char('j'), Action::EnvCloneFormMoveVarCursor(1)),
            (KeyCode::Up, Action::EnvCloneFormMoveVarCursor(-1)),
            (KeyCode::Char('k'), Action::EnvCloneFormMoveVarCursor(-1)),
            (KeyCode::Char(' '), Action::EnvCloneFormToggleVar),
            (KeyCode::Char('a'), Action::EnvCloneFormToggleAll),
        ] {
            match std_press(Vars, k(code, KeyModifiers::NONE)) {
                ModalOutcome::Emit(got) => assert_eq!(got, want, "{code:?}"),
                other => panic!("{code:?}: {other:?}"),
            }
        }
        assert!(matches!(
            std_press(Vars, k(KeyCode::Char('x'), KeyModifiers::NONE)),
            ModalOutcome::Continue
        ));
    }

    #[test]
    fn name_focus_forwards_typing_to_the_editor() {
        use EnvCloneFormFocus::Name;
        for code in [KeyCode::Char(' '), KeyCode::Char('a'), KeyCode::Backspace] {
            assert!(matches!(
                std_press(Name, k(code, KeyModifiers::NONE)),
                ModalOutcome::Forward
            ));
        }
        let vim_normal = |c| {
            press(
                Name,
                EditorMode::Vim,
                Mode::Normal,
                k(KeyCode::Char(c), KeyModifiers::NONE),
            )
        };
        assert!(
            matches!(vim_normal('w'), ModalOutcome::Forward),
            "motions edit the name"
        );
        assert!(matches!(
            vim_normal('j'),
            ModalOutcome::Emit(Action::EnvCloneFormFocusToggle)
        ));
    }
}
