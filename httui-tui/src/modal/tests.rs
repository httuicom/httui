// size:exclude file — modal handler test suite (cluster of small unit tests).

use super::handlers::*;
use super::*;
use crate::app::{EnvsPaneFocus, VarFormFocus};
use crossterm::event::{KeyCode, KeyModifiers};

fn k(code: KeyCode, mods: KeyModifiers) -> KeyEvent {
    KeyEvent::new(code, mods)
}

#[test]
fn help_closes_on_esc() {
    let mut m = Modal::Help;
    assert!(matches!(
        m.handle_key(k(KeyCode::Esc, KeyModifiers::NONE)),
        ModalOutcome::Close
    ));
}

#[test]
fn help_closes_on_q() {
    let mut m = Modal::Help;
    assert!(matches!(
        m.handle_key(k(KeyCode::Char('q'), KeyModifiers::NONE)),
        ModalOutcome::Close
    ));
}

#[test]
fn help_closes_on_ctrl_c() {
    let mut m = Modal::Help;
    assert!(matches!(
        m.handle_key(k(KeyCode::Char('c'), KeyModifiers::CONTROL)),
        ModalOutcome::Close
    ));
}

#[test]
fn help_ignores_other_keys() {
    let mut m = Modal::Help;
    assert!(matches!(
        m.handle_key(k(KeyCode::Char('j'), KeyModifiers::NONE)),
        ModalOutcome::Continue
    ));
}

fn empty_conn_picker() -> Modal {
    Modal::ConnectionPicker(ConnectionPickerState {
        segment_idx: 0,
        connections: Vec::new(),
        selected: 0,
    })
}

#[test]
fn connection_picker_capital_d_emits_delete() {
    let mut m = empty_conn_picker();
    assert!(matches!(
        m.handle_key(k(KeyCode::Char('D'), KeyModifiers::SHIFT)),
        ModalOutcome::Emit(Action::DeleteConnectionInPicker)
    ));
    let mut m = empty_conn_picker();
    assert!(matches!(
        m.handle_key(k(KeyCode::Char('D'), KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::DeleteConnectionInPicker)
    ));
}

#[test]
fn connection_picker_lowercase_d_is_inert() {
    let mut m = empty_conn_picker();
    assert!(matches!(
        m.handle_key(k(KeyCode::Char('d'), KeyModifiers::NONE)),
        ModalOutcome::Continue
    ));
}

#[test]
fn connection_picker_ctrl_d_does_not_delete() {
    let mut m = empty_conn_picker();
    assert!(matches!(
        m.handle_key(k(KeyCode::Char('D'), KeyModifiers::CONTROL)),
        ModalOutcome::Continue
    ));
}

// V4 P5: tests do clone form ficam em `modal/clone_form.rs`.

// V4 P6: tests de digit_1_9 ficam em `modal/util.rs`.

fn env_picker_modal() -> Modal {
    Modal::EnvironmentPicker(EnvironmentPickerState {
        entries: Vec::new(),
        selected: 0,
        active_id: None,
    })
}

#[test]
fn env_picker_digit_emits_activate() {
    let mut m = env_picker_modal();
    match m.handle_key(k(KeyCode::Char('2'), KeyModifiers::NONE)) {
        ModalOutcome::Emit(Action::ActivateEnvByIndex(2)) => {}
        other => panic!("expected ActivateEnvByIndex(2), got {other:?}"),
    }
}

#[test]
fn envs_page_envs_focus_digit_emits_activate() {
    let mut m = empty_envs_page(EnvsPaneFocus::Envs);
    match m.handle_key(k(KeyCode::Char('7'), KeyModifiers::NONE)) {
        ModalOutcome::Emit(Action::ActivateEnvByIndex(7)) => {}
        other => panic!("expected ActivateEnvByIndex(7), got {other:?}"),
    }
}

#[test]
fn envs_page_vars_focus_digit_also_emits_activate() {
    // V4 P6 refinamento: 1-9 ativam env por índice em qualquer
    // foco (UX: trocar env rápido sem precisar Tab pra Envs).
    let mut m = empty_envs_page(EnvsPaneFocus::Vars);
    match m.handle_key(k(KeyCode::Char('3'), KeyModifiers::NONE)) {
        ModalOutcome::Emit(Action::ActivateEnvByIndex(3)) => {}
        other => panic!("expected ActivateEnvByIndex(3), got {other:?}"),
    }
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

fn vault_picker(entries: Vec<&str>) -> Modal {
    Modal::VaultPicker(VaultPickerState {
        entries: entries.into_iter().map(String::from).collect(),
        selected: 0,
        active: None,
    })
}

#[test]
fn vault_picker_jk_arrows_navigate() {
    let mut m = vault_picker(vec!["/a", "/b"]);
    assert!(matches!(
        m.handle_key(k(KeyCode::Char('j'), KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::MoveVaultPickerCursor(1))
    ));
    assert!(matches!(
        m.handle_key(k(KeyCode::Down, KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::MoveVaultPickerCursor(1))
    ));
    assert!(matches!(
        m.handle_key(k(KeyCode::Char('k'), KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::MoveVaultPickerCursor(-1))
    ));
    assert!(matches!(
        m.handle_key(k(KeyCode::Up, KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::MoveVaultPickerCursor(-1))
    ));
}

#[test]
fn vault_picker_enter_confirms_esc_closes() {
    let mut m = vault_picker(vec!["/a"]);
    assert!(matches!(
        m.handle_key(k(KeyCode::Enter, KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::ConfirmVaultPicker)
    ));
    assert!(matches!(
        m.handle_key(k(KeyCode::Esc, KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::CloseVaultPicker)
    ));
    assert!(matches!(
        m.handle_key(k(KeyCode::Char('c'), KeyModifiers::CONTROL)),
        ModalOutcome::Emit(Action::CloseVaultPicker)
    ));
}

#[test]
fn vault_picker_n_opens_create_form() {
    // composição "vault" + verbo. `n` dentro do picker
    // dispara o form de criação. Mesmo padrão de ConnectionsPage.
    let mut m = vault_picker(vec!["/a"]);
    assert!(matches!(
        m.handle_key(k(KeyCode::Char('n'), KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::OpenVaultCreateForm)
    ));
}

fn empty_vault_create_form() -> Modal {
    Modal::VaultCreateForm(VaultCreateFormState::default())
}

#[test]
fn vault_picker_o_opens_open_picker() {
    let mut m = vault_picker(vec!["/a"]);
    assert!(matches!(
        m.handle_key(k(KeyCode::Char('o'), KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::OpenVaultOpenPicker)
    ));
}

fn vault_missing_secrets(editing: bool) -> Modal {
    Modal::VaultMissingSecrets(VaultMissingSecretsState {
        items: Vec::new(),
        selected: 0,
        editing,
        input: None,
    })
}

#[test]
fn vault_missing_secrets_browse_routes_navigation() {
    let mut m = vault_missing_secrets(false);
    assert!(matches!(
        press_form(&mut m, k(KeyCode::Char('j'), KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::MoveVaultMissingSecretsCursor(1))
    ));
    assert!(matches!(
        press_form(&mut m, k(KeyCode::Enter, KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::VaultMissingSecretsEnterEdit)
    ));
    assert!(matches!(
        press_form(&mut m, k(KeyCode::Char('s'), KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::VaultMissingSecretsSkip)
    ));
    assert!(matches!(
        press_form(&mut m, k(KeyCode::Esc, KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::CloseVaultMissingSecrets)
    ));
}

#[test]
fn vault_missing_secrets_editing_routes_typing_and_save() {
    let mut m = vault_missing_secrets(true);
    assert!(matches!(
        press_form(&mut m, k(KeyCode::Char('a'), KeyModifiers::NONE)),
        ModalOutcome::Forward
    ));
    assert!(matches!(
        press_form(&mut m, k(KeyCode::Backspace, KeyModifiers::NONE)),
        ModalOutcome::Forward
    ));
    assert!(matches!(
        press_form(&mut m, k(KeyCode::Enter, KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::VaultMissingSecretsSave)
    ));
    assert!(matches!(
        press_form(&mut m, k(KeyCode::Esc, KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::VaultMissingSecretsCancelEdit)
    ));
}

fn vault_open_picker() -> Modal {
    Modal::VaultOpenPicker(VaultOpenPickerState {
        cwd: std::path::PathBuf::from("/tmp"),
        entries: Vec::new(),
        selected: 0,
    })
}

#[test]
fn vault_open_picker_routes_navigation() {
    let mut m = vault_open_picker();
    assert!(matches!(
        m.handle_key(k(KeyCode::Char('j'), KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::MoveVaultOpenPickerCursor(1))
    ));
    assert!(matches!(
        m.handle_key(k(KeyCode::Backspace, KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::VaultOpenPickerUp)
    ));
    assert!(matches!(
        m.handle_key(k(KeyCode::Enter, KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::VaultOpenPickerEnter)
    ));
    assert!(matches!(
        m.handle_key(k(KeyCode::Esc, KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::CloseVaultOpenPicker)
    ));
}

#[test]
fn vault_open_picker_o_emits_open_as_vault() {
    // V6 audit fix — `o`/`O` must be distinct from Enter so a
    // vault-as-parent doesn't trap the user inside it.
    let mut m = vault_open_picker();
    assert!(matches!(
        m.handle_key(k(KeyCode::Char('o'), KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::VaultOpenPickerOpenAsVault)
    ));
    assert!(matches!(
        m.handle_key(k(KeyCode::Char('O'), KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::VaultOpenPickerOpenAsVault)
    ));
}

#[test]
fn vault_picker_c_opens_clone_form() {
    // composição "vault" + verbo. `c` dispara o
    // form de clone, complementando `n` (Create).
    let mut m = vault_picker(vec!["/a"]);
    assert!(matches!(
        m.handle_key(k(KeyCode::Char('c'), KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::OpenVaultCloneForm)
    ));
}

/// A form key as the scope walker delivers it: standard mode, with
/// the engine context.
fn press_form(m: &mut Modal, key: KeyEvent) -> ModalOutcome {
    with_ctx(crate::config::EditorMode::Standard, |ctx| {
        m.handle_key_with_ctx(key, ctx)
    })
}

fn empty_vault_clone_form() -> Modal {
    Modal::VaultCloneForm(VaultCloneFormState::default())
}

#[test]
fn vault_clone_form_routes_typing_and_navigation() {
    let mut m = empty_vault_clone_form();
    assert!(matches!(
        press_form(&mut m, k(KeyCode::Char('a'), KeyModifiers::NONE)),
        ModalOutcome::Forward
    ));
    assert!(matches!(
        press_form(&mut m, k(KeyCode::Backspace, KeyModifiers::NONE)),
        ModalOutcome::Forward
    ));
    assert!(matches!(
        press_form(&mut m, k(KeyCode::Tab, KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::VaultCloneFormFocusNext)
    ));
    assert!(matches!(
        press_form(&mut m, k(KeyCode::Enter, KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::VaultCloneFormSubmit)
    ));
    assert!(matches!(
        press_form(&mut m, k(KeyCode::Esc, KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::CloseVaultCloneForm)
    ));
}

#[test]
fn vault_create_form_routes_typing_and_navigation() {
    let mut m = empty_vault_create_form();
    // Typing goes to the field editor.
    assert!(matches!(
        press_form(&mut m, k(KeyCode::Char('a'), KeyModifiers::NONE)),
        ModalOutcome::Forward
    ));
    // Backspace.
    assert!(matches!(
        press_form(&mut m, k(KeyCode::Backspace, KeyModifiers::NONE)),
        ModalOutcome::Forward
    ));
    // Tab cycles focus forward.
    assert!(matches!(
        press_form(&mut m, k(KeyCode::Tab, KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::VaultCreateFormFocusNext)
    ));
    // Enter submits.
    assert!(matches!(
        press_form(&mut m, k(KeyCode::Enter, KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::VaultCreateFormSubmit)
    ));
    // Esc cancels.
    assert!(matches!(
        press_form(&mut m, k(KeyCode::Esc, KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::CloseVaultCreateForm)
    ));
}

// ───────────── tui-V10: coverage gaps in adjacent handlers
// (connections page, generic confirm prompt). ─────

#[test]
fn confirm_prompt_with_connection_actions_routes_y_n_and_cancel() {
    fn make() -> Modal {
        Modal::ConfirmPrompt(crate::app::ConfirmPromptState {
            title: "Delete connection".into(),
            body: String::new(),
            on_confirm: Action::ConfirmConnectionDelete,
            on_cancel: Action::CancelConnectionDelete,
            payload: crate::app::ConfirmPayload::ConnectionName("x".into()),
        })
    }
    let mut m = make();
    assert!(matches!(
        m.handle_key(k(KeyCode::Char('y'), KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::ConfirmConnectionDelete)
    ));
    let mut m = make();
    assert!(matches!(
        m.handle_key(k(KeyCode::Char('n'), KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::CancelConnectionDelete)
    ));
    let mut m = make();
    assert!(matches!(
        m.handle_key(k(KeyCode::Esc, KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::CancelConnectionDelete)
    ));
    let mut m = make();
    assert!(matches!(
        m.handle_key(k(KeyCode::Enter, KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::ConfirmConnectionDelete)
    ));
}

fn connections_page_modal() -> Modal {
    Modal::Connections(ConnectionsPageState::default())
}

#[test]
fn connections_page_routes_action_chords() {
    let mut m = connections_page_modal();
    assert!(matches!(
        m.handle_key(k(KeyCode::Char('n'), KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::OpenConnectionForm)
    ));
    let mut m = connections_page_modal();
    assert!(matches!(
        m.handle_key(k(KeyCode::Char('e'), KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::OpenConnectionEditForm)
    ));
    let mut m = connections_page_modal();
    assert!(matches!(
        m.handle_key(k(KeyCode::Char('t'), KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::TestSelectedConnection)
    ));
    let mut m = connections_page_modal();
    assert!(matches!(
        m.handle_key(k(KeyCode::Char('D'), KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::OpenConnectionDeleteConfirm)
    ));
    let mut m = connections_page_modal();
    assert!(matches!(
        m.handle_key(k(KeyCode::Down, KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::MoveConnectionsPageCursor(1))
    ));
    let mut m = connections_page_modal();
    assert!(matches!(
        m.handle_key(k(KeyCode::Esc, KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::CloseConnectionsPage)
    ));
}

#[test]
fn envs_page_routes_navigation_and_action_chords() {
    let envs_focus = || EnvsPaneFocus::Envs;
    let vars_focus = || EnvsPaneFocus::Vars;
    // Tab toggles focus.
    assert!(matches!(
        envs_page_handle_key(envs_focus(), k(KeyCode::Tab, KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::EnvsPageFocusToggle)
    ));
    // h/l switch panes.
    assert!(matches!(
        envs_page_handle_key(vars_focus(), k(KeyCode::Char('h'), KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::EnvsPageFocusEnvs)
    ));
    assert!(matches!(
        envs_page_handle_key(envs_focus(), k(KeyCode::Char('l'), KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::EnvsPageFocusVars)
    ));
    // j/k move within the focused pane.
    assert!(matches!(
        envs_page_handle_key(envs_focus(), k(KeyCode::Char('j'), KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::EnvsPageMoveEnvCursor(1))
    ));
    assert!(matches!(
        envs_page_handle_key(vars_focus(), k(KeyCode::Char('k'), KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::EnvsPageMoveVarCursor(-1))
    ));
    // Per-pane n/e/D/c verbs.
    assert!(matches!(
        envs_page_handle_key(envs_focus(), k(KeyCode::Char('n'), KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::OpenEnvForm)
    ));
    assert!(matches!(
        envs_page_handle_key(vars_focus(), k(KeyCode::Char('n'), KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::OpenVarForm)
    ));
    assert!(matches!(
        envs_page_handle_key(envs_focus(), k(KeyCode::Char('e'), KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::OpenEnvEditForm)
    ));
    assert!(matches!(
        envs_page_handle_key(envs_focus(), k(KeyCode::Char('D'), KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::OpenEnvDeleteConfirm)
    ));
    assert!(matches!(
        envs_page_handle_key(envs_focus(), k(KeyCode::Char('c'), KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::OpenEnvCloneForm)
    ));
    assert!(matches!(
        envs_page_handle_key(envs_focus(), k(KeyCode::Char('a'), KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::EnvsPageActivateEnv)
    ));
    // Esc closes.
    assert!(matches!(
        envs_page_handle_key(envs_focus(), k(KeyCode::Esc, KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::CloseEnvsPage)
    ));
    // 1-9 activate env by index (works in either focus).
    match envs_page_handle_key(envs_focus(), k(KeyCode::Char('3'), KeyModifiers::NONE)) {
        ModalOutcome::Emit(Action::ActivateEnvByIndex(3)) => {}
        other => panic!("expected ActivateEnvByIndex(3), got {other:?}"),
    }
}

fn with_ctx<T>(mode: crate::config::EditorMode, f: impl FnOnce(&mut ModalKeyCtx<'_>) -> T) -> T {
    let mut vim = crate::vim::VimState::new();
    vim.mode = crate::vim::mode::Mode::Insert;
    let mut ctx = ModalKeyCtx {
        vim: &mut vim,
        editor_mode: mode,
    };
    f(&mut ctx)
}

#[test]
fn env_form_keeps_form_keys_and_forwards_editing() {
    use crate::config::EditorMode::Standard;
    let env = |key| with_ctx(Standard, |ctx| env_form_handle_key(key, ctx));
    assert!(matches!(
        env(k(KeyCode::Char('a'), KeyModifiers::NONE)),
        ModalOutcome::Forward
    ));
    assert!(matches!(
        env(k(KeyCode::Backspace, KeyModifiers::NONE)),
        ModalOutcome::Forward
    ));
    assert!(matches!(
        env(k(KeyCode::Enter, KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::EnvFormSubmit)
    ));
    assert!(matches!(
        env(k(KeyCode::Esc, KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::CloseEnvForm)
    ));
    assert!(matches!(
        env(k(KeyCode::Char('v'), KeyModifiers::CONTROL)),
        ModalOutcome::Emit(Action::PasteSystem)
    ));
}

#[test]
fn var_form_routes_focus_secret_toggle_and_editing() {
    use crate::config::EditorMode::{Standard, Vim};
    let var = |focus, key| with_ctx(Standard, |ctx| var_form_handle_key(focus, key, ctx));
    assert!(matches!(
        var(VarFormFocus::Key, k(KeyCode::Char('x'), KeyModifiers::NONE)),
        ModalOutcome::Forward
    ));
    assert!(matches!(
        var(VarFormFocus::Value, k(KeyCode::Tab, KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::VarFormFocusNext)
    ));
    assert!(matches!(
        var(VarFormFocus::Key, k(KeyCode::BackTab, KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::VarFormFocusPrev)
    ));
    assert!(matches!(
        var(
            VarFormFocus::Secret,
            k(KeyCode::Char(' '), KeyModifiers::NONE)
        ),
        ModalOutcome::Emit(Action::VarFormToggleSecret)
    ));
    // Typing on the Secret toggle goes nowhere.
    assert!(matches!(
        var(
            VarFormFocus::Secret,
            k(KeyCode::Char('z'), KeyModifiers::NONE)
        ),
        ModalOutcome::Continue
    ));
    assert!(matches!(
        var(VarFormFocus::Key, k(KeyCode::Enter, KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::VarFormSubmit)
    ));
    assert!(matches!(
        var(VarFormFocus::Key, k(KeyCode::Esc, KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::CloseVarForm)
    ));
    // Vim INSERT: Esc is the engine's (back to NORMAL), not a cancel.
    assert!(matches!(
        with_ctx(Vim, |ctx| var_form_handle_key(
            VarFormFocus::Value,
            k(KeyCode::Esc, KeyModifiers::NONE),
            ctx
        )),
        ModalOutcome::Forward
    ));
}

#[test]
fn confirm_prompt_routes_y_n_and_enter_via_stored_actions() {
    fn make() -> Modal {
        Modal::ConfirmPrompt(crate::app::ConfirmPromptState {
            title: "Confirm write".to_string(),
            body: String::new(),
            on_confirm: Action::ConfirmDbRun,
            on_cancel: Action::CancelDbRun,
            payload: crate::app::ConfirmPayload::DbSegment(0),
        })
    }
    let mut m = make();
    assert!(matches!(
        m.handle_key(k(KeyCode::Char('y'), KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::ConfirmDbRun)
    ));
    let mut m = make();
    assert!(matches!(
        m.handle_key(k(KeyCode::Enter, KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::ConfirmDbRun)
    ));
    let mut m = make();
    assert!(matches!(
        m.handle_key(k(KeyCode::Char('n'), KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::CancelDbRun)
    ));
    let mut m = make();
    assert!(matches!(
        m.handle_key(k(KeyCode::Esc, KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::CancelDbRun)
    ));
}

#[test]
fn accessors_return_none_when_modal_kind_mismatches() {
    let mut m = Modal::Help;
    assert!(m.as_db_row_detail().is_none());
    assert!(m.as_db_row_detail_mut().is_none());
    assert!(m.as_http_response_detail().is_none());
    assert!(m.as_http_response_detail_mut().is_none());
    assert!(m.as_prompt().is_none());
    assert!(m.as_prompt_mut().is_none());
    assert!(m.as_content_search().is_none());
    assert!(m.as_content_search_mut().is_none());
    assert!(m.as_quickopen().is_none());
    assert!(m.as_quickopen_mut().is_none());
    assert!(m.as_completion_popup().is_none());
    assert!(m.as_completion_popup_mut().is_none());
    assert!(m.as_db_settings().is_none());
    assert!(m.as_db_settings_mut().is_none());
}

#[test]
fn as_prompt_returns_some_when_prompt_active() {
    let mut m = Modal::Prompt(PromptKind::Cmdline, crate::vim::lineedit::LineEdit::new());
    assert!(m.as_prompt().is_some());
    assert!(m.as_prompt_mut().is_some());
}

#[test]
fn as_quickopen_returns_some_when_quickopen_active() {
    let mut m = Modal::QuickOpen(crate::vim::quickopen::QuickOpen::default());
    assert!(m.as_quickopen().is_some());
    assert!(m.as_quickopen_mut().is_some());
}

#[test]
fn block_template_picker_routes_navigation_and_enter() {
    assert!(matches!(
        block_template_picker_handle_key(k(KeyCode::Char('j'), KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::MoveBlockTemplatePickerCursor(1))
    ));
    assert!(matches!(
        block_template_picker_handle_key(k(KeyCode::Char('k'), KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::MoveBlockTemplatePickerCursor(-1))
    ));
    assert!(matches!(
        block_template_picker_handle_key(k(KeyCode::Enter, KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::ConfirmBlockTemplatePicker)
    ));
    assert!(matches!(
        block_template_picker_handle_key(k(KeyCode::Esc, KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::CloseBlockTemplatePicker)
    ));
    assert!(matches!(
        block_template_picker_handle_key(k(KeyCode::Char('z'), KeyModifiers::NONE)),
        ModalOutcome::Continue
    ));
}

#[test]
fn tab_picker_routes_navigation_and_enter() {
    assert!(matches!(
        tab_picker_handle_key(k(KeyCode::Down, KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::MoveTabPickerCursor(1))
    ));
    assert!(matches!(
        tab_picker_handle_key(k(KeyCode::Up, KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::MoveTabPickerCursor(-1))
    ));
    assert!(matches!(
        tab_picker_handle_key(k(KeyCode::Enter, KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::ConfirmTabPicker)
    ));
    assert!(matches!(
        tab_picker_handle_key(k(KeyCode::Esc, KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::CloseTabPicker)
    ));
}

#[test]
fn block_history_routes_navigation_and_enter_is_inert() {
    assert!(matches!(
        block_history_handle_key(k(KeyCode::Char('j'), KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::MoveBlockHistoryCursor(1))
    ));
    assert!(matches!(
        block_history_handle_key(k(KeyCode::Char('k'), KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::MoveBlockHistoryCursor(-1))
    ));
    // Enter doesn't replay — read-only modal.
    assert!(matches!(
        block_history_handle_key(k(KeyCode::Enter, KeyModifiers::NONE)),
        ModalOutcome::Continue
    ));
    assert!(matches!(
        block_history_handle_key(k(KeyCode::Esc, KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::CloseBlockHistory)
    ));
}

#[test]
fn db_export_picker_routes_navigation_and_enter() {
    assert!(matches!(
        db_export_picker_handle_key(k(KeyCode::Char('j'), KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::MoveDbExportPickerCursor(1))
    ));
    assert!(matches!(
        db_export_picker_handle_key(k(KeyCode::Char('k'), KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::MoveDbExportPickerCursor(-1))
    ));
    assert!(matches!(
        db_export_picker_handle_key(k(KeyCode::Enter, KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::ConfirmDbExportPicker)
    ));
    assert!(matches!(
        db_export_picker_handle_key(k(KeyCode::Esc, KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::CloseDbExportPicker)
    ));
    assert!(matches!(
        db_export_picker_handle_key(k(KeyCode::Char('x'), KeyModifiers::NONE)),
        ModalOutcome::Continue
    ));
}

#[test]
fn list_picker_ctrl_n_p_navigate() {
    // exercise the Ctrl+n / Ctrl+p / Ctrl+c branches of list_picker_key
    // (no handler test routes them on their own).
    assert!(matches!(
        block_template_picker_handle_key(k(KeyCode::Char('n'), KeyModifiers::CONTROL)),
        ModalOutcome::Emit(Action::MoveBlockTemplatePickerCursor(1))
    ));
    assert!(matches!(
        block_template_picker_handle_key(k(KeyCode::Char('p'), KeyModifiers::CONTROL)),
        ModalOutcome::Emit(Action::MoveBlockTemplatePickerCursor(-1))
    ));
    assert!(matches!(
        block_template_picker_handle_key(k(KeyCode::Char('c'), KeyModifiers::CONTROL)),
        ModalOutcome::Emit(Action::CloseBlockTemplatePicker)
    ));
}

#[test]
fn connection_form_routes_typing_and_focus() {
    use crate::app::ConnectionFormFocus::Name;
    use crate::config::EditorMode::Standard;
    let key = |code, mods| {
        with_ctx(Standard, |ctx| {
            connection_form_handle_key(Name, k(code, mods), ctx)
        })
    };
    for code in [
        KeyCode::Char('x'),
        KeyCode::Backspace,
        KeyCode::Delete,
        KeyCode::Left,
        KeyCode::Right,
        KeyCode::Home,
        KeyCode::End,
    ] {
        assert!(
            matches!(key(code, KeyModifiers::NONE), ModalOutcome::Forward),
            "{code:?} edits the field"
        );
    }
    assert!(matches!(
        key(KeyCode::Tab, KeyModifiers::NONE),
        ModalOutcome::Emit(Action::ConnectionFormFocusNext)
    ));
    assert!(matches!(
        key(KeyCode::BackTab, KeyModifiers::NONE),
        ModalOutcome::Emit(Action::ConnectionFormFocusPrev)
    ));
    assert!(matches!(
        key(KeyCode::Enter, KeyModifiers::NONE),
        ModalOutcome::Emit(Action::ConnectionFormSubmit)
    ));
    assert!(matches!(
        key(KeyCode::Esc, KeyModifiers::NONE),
        ModalOutcome::Emit(Action::CloseConnectionForm)
    ));
    assert!(matches!(
        key(KeyCode::Char('c'), KeyModifiers::CONTROL),
        ModalOutcome::Emit(Action::CloseConnectionForm)
    ));
}

#[test]
fn connection_form_driver_focus_arrows_and_space_cycle() {
    use crate::app::ConnectionFormFocus::Driver;
    use crate::config::EditorMode::Vim;
    let key = |code| {
        with_ctx(Vim, |ctx| {
            ctx.vim.mode = crate::vim::mode::Mode::Normal;
            connection_form_handle_key(Driver, k(code, KeyModifiers::NONE), ctx)
        })
    };
    for (code, delta) in [
        (KeyCode::Char(' '), 1),
        (KeyCode::Right, 1),
        (KeyCode::Char('l'), 1),
        (KeyCode::Left, -1),
        (KeyCode::Char('h'), -1),
    ] {
        match key(code) {
            ModalOutcome::Emit(Action::ConnectionFormCycleDriver(d)) => assert_eq!(d, delta),
            other => panic!("{code:?}: {other:?}"),
        }
    }
    assert!(matches!(key(KeyCode::Char('z')), ModalOutcome::Continue));
    assert!(matches!(
        key(KeyCode::Char('j')),
        ModalOutcome::Emit(Action::ConnectionFormFocusNext)
    ));
}

#[test]
fn connection_form_readonly_focus_space_toggles() {
    use crate::app::ConnectionFormFocus::Readonly;
    use crate::config::EditorMode::Standard;
    let key = |code| {
        with_ctx(Standard, |ctx| {
            connection_form_handle_key(Readonly, k(code, KeyModifiers::NONE), ctx)
        })
    };
    assert!(matches!(
        key(KeyCode::Char(' ')),
        ModalOutcome::Emit(Action::ConnectionFormToggleReadonly)
    ));
    assert!(matches!(key(KeyCode::Char('q')), ModalOutcome::Continue));
}

#[test]
fn prompt_handle_key_dispatches_per_kind() {
    // Cmdline: typing a char produces a lineedit action.
    let outcome = prompt_handle_key(
        PromptKind::Cmdline,
        k(KeyCode::Char('a'), KeyModifiers::NONE),
    );
    assert!(matches!(outcome, ModalOutcome::Emit(_)));
    let outcome = prompt_handle_key(
        PromptKind::FenceEditAlias { segment_idx: 0 },
        k(KeyCode::Char('b'), KeyModifiers::NONE),
    );
    assert!(matches!(outcome, ModalOutcome::Emit(_)));
    let outcome = prompt_handle_key(
        PromptKind::Search { forward: true },
        k(KeyCode::Char('c'), KeyModifiers::NONE),
    );
    assert!(matches!(outcome, ModalOutcome::Emit(_)));
}

#[test]
fn vault_open_picker_ctrl_c_closes() {
    let mut m = vault_open_picker();
    assert!(matches!(
        m.handle_key(k(KeyCode::Char('c'), KeyModifiers::CONTROL)),
        ModalOutcome::Emit(Action::CloseVaultOpenPicker)
    ));
}

#[test]
fn vault_create_form_backtab_and_paste() {
    let mut m = empty_vault_create_form();
    assert!(matches!(
        press_form(&mut m, k(KeyCode::BackTab, KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::VaultCreateFormFocusPrev)
    ));
    assert!(matches!(
        press_form(&mut m, k(KeyCode::Char('v'), KeyModifiers::CONTROL)),
        ModalOutcome::Emit(Action::PasteSystem)
    ));
}

#[test]
fn vault_clone_form_backtab_and_paste() {
    let mut m = empty_vault_clone_form();
    assert!(matches!(
        press_form(&mut m, k(KeyCode::BackTab, KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::VaultCloneFormFocusPrev)
    ));
    assert!(matches!(
        press_form(&mut m, k(KeyCode::Char('v'), KeyModifiers::CONTROL)),
        ModalOutcome::Emit(Action::PasteSystem)
    ));
}

#[test]
fn vault_missing_secrets_ctrl_v_in_edit_pastes() {
    let mut m = vault_missing_secrets(true);
    assert!(matches!(
        press_form(&mut m, k(KeyCode::Char('v'), KeyModifiers::CONTROL)),
        ModalOutcome::Emit(Action::PasteSystem)
    ));
}

#[test]
fn vault_missing_secrets_browse_up_and_backtab() {
    let mut m = vault_missing_secrets(false);
    assert!(matches!(
        press_form(&mut m, k(KeyCode::Up, KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::MoveVaultMissingSecretsCursor(-1))
    ));
    assert!(matches!(
        press_form(&mut m, k(KeyCode::BackTab, KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::MoveVaultMissingSecretsCursor(-1))
    ));
}

#[test]
fn connections_page_o_emits_session_override_and_capital_o_clears() {
    let mut m = connections_page_modal();
    assert!(matches!(
        m.handle_key(k(KeyCode::Char('o'), KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::OpenSessionOverrideForm)
    ));
    let mut m = connections_page_modal();
    assert!(matches!(
        m.handle_key(k(KeyCode::Char('O'), KeyModifiers::NONE)),
        ModalOutcome::Emit(Action::ClearSessionOverride)
    ));
}

#[test]
fn blocks_unsaved_prompt_keys_and_focus_ring() {
    use crate::app::{BlocksUnsavedPromptFocus, BlocksUnsavedPromptState};
    let mut state = BlocksUnsavedPromptState {
        dirty: Vec::new(),
        focus: BlocksUnsavedPromptFocus::Save,
    };
    let mut press = |code, mods| blocks_unsaved_prompt_handle_key(&mut state, k(code, mods));
    assert!(matches!(
        press(KeyCode::Char('s'), KeyModifiers::NONE),
        ModalOutcome::Emit(Action::BlocksUnsavedPromptSave)
    ));
    assert!(matches!(
        press(KeyCode::Char('D'), KeyModifiers::NONE),
        ModalOutcome::Emit(Action::BlocksUnsavedPromptDiscard)
    ));
    assert!(matches!(
        press(KeyCode::Char('c'), KeyModifiers::CONTROL),
        ModalOutcome::Emit(Action::BlocksUnsavedPromptCancel)
    ));
    assert!(matches!(
        press(KeyCode::Char('z'), KeyModifiers::NONE),
        ModalOutcome::Continue
    ));
    // Save → Discard → Cancel, Enter acts on the focused chip.
    let enter = |state: &mut BlocksUnsavedPromptState| {
        blocks_unsaved_prompt_handle_key(state, k(KeyCode::Enter, KeyModifiers::NONE))
    };
    assert!(matches!(
        enter(&mut state),
        ModalOutcome::Emit(Action::BlocksUnsavedPromptSave)
    ));
    blocks_unsaved_prompt_handle_key(&mut state, k(KeyCode::Right, KeyModifiers::NONE));
    assert!(matches!(
        enter(&mut state),
        ModalOutcome::Emit(Action::BlocksUnsavedPromptDiscard)
    ));
    blocks_unsaved_prompt_handle_key(&mut state, k(KeyCode::Tab, KeyModifiers::NONE));
    assert!(matches!(
        enter(&mut state),
        ModalOutcome::Emit(Action::BlocksUnsavedPromptCancel)
    ));
    blocks_unsaved_prompt_handle_key(&mut state, k(KeyCode::Left, KeyModifiers::NONE));
    blocks_unsaved_prompt_handle_key(&mut state, k(KeyCode::BackTab, KeyModifiers::NONE));
    assert_eq!(state.focus, BlocksUnsavedPromptFocus::Save);
}
