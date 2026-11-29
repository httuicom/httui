//! V4 débito-de-cobertura (2026-05-23): tests integrados pros
//! handlers de `apply/envs_page.rs` e `apply/envs_clone.rs`. Usa um
//! `App` real construído sobre tempdir vault + tempdir data, então
//! exercita `EnvironmentsStore` (TOML real) e `block_in_place` (tokio
//! multi-thread). Padrão idêntico ao `impl_lifecycle::tests`.
//!
//! Cobre os caminhos críticos do V4:
//! - open/move/focus na EnvsPage
//! - env form: create + rename + erro empty
//! - var form: set + erro empty
//! - delete env/var + cancel
//! - refresh_var_uses (sem vault / com matches)

#![cfg(test)]

use crate::app::{App, EnvsPaneFocus, VarFormFocus, VarFormState};
use crate::config::Config;
use crate::input::action::Action;
use crate::modal::Modal;
use crate::vault::ResolvedVault;
use httui_core::db::init_db;
use tempfile::TempDir;

use super::envs_page::apply_envs;

pub(super) async fn app_fixture() -> (App, TempDir, TempDir) {
    let data = TempDir::new().unwrap();
    let vault = TempDir::new().unwrap();
    std::fs::write(vault.path().join("note.md"), "stub\n").unwrap();
    let pool = init_db(data.path()).await.unwrap();
    let resolved = ResolvedVault {
        vault: vault.path().to_path_buf(),
    };
    let app = App::new(Config::default(), resolved, pool);
    (app, data, vault)
}

pub(super) fn page(app: &App) -> Option<&crate::app::EnvsPageState> {
    if let Some(Modal::EnvsPage(s)) = app.modal.as_ref() {
        Some(s)
    } else {
        None
    }
}

// ----- open + navigate -----

/// Drive the real editing engine: the form's open field is edited
/// through the `App::document_mut` redirect, like a keystroke would.
pub(super) fn act(app: &mut App, action: Action) {
    crate::input::dispatch::apply_action(app, action, true);
}

pub(super) fn type_str(app: &mut App, text: &str) {
    for c in text.chars() {
        act(app, Action::InsertChar(c));
    }
}

/// Replace the open field's text, as typing over it would.
pub(super) fn set_field(app: &mut App, text: &str) {
    let input = app
        .modal
        .as_mut()
        .and_then(|m| m.text_input_mut())
        .expect("open field");
    *input = crate::app::TextInput::new(text, crate::app::EditSubMode::Insert);
}

/// Text of the form field being edited.
pub(super) fn field(app: &App) -> String {
    app.modal
        .as_ref()
        .and_then(|m| m.text_input())
        .map(|t| t.current_text())
        .unwrap_or_default()
}

#[tokio::test(flavor = "multi_thread")]
async fn open_envs_page_with_no_envs() {
    let (mut app, _d, _v) = app_fixture().await;
    apply_envs(&mut app, Action::OpenEnvsPage);
    let s = page(&app).expect("EnvsPage open");
    assert!(s.envs.is_empty());
    assert!(s.vars.is_empty());
    assert_eq!(s.focus, EnvsPaneFocus::Envs);
}

#[tokio::test(flavor = "multi_thread")]
async fn close_envs_page_clears_modal() {
    let (mut app, _d, _v) = app_fixture().await;
    apply_envs(&mut app, Action::OpenEnvsPage);
    apply_envs(&mut app, Action::CloseEnvsPage);
    assert!(app.modal.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn focus_toggle_switches_pane() {
    let (mut app, _d, _v) = app_fixture().await;
    apply_envs(&mut app, Action::OpenEnvsPage);
    apply_envs(&mut app, Action::EnvsPageFocusToggle);
    assert_eq!(page(&app).unwrap().focus, EnvsPaneFocus::Vars);
    apply_envs(&mut app, Action::EnvsPageFocusToggle);
    assert_eq!(page(&app).unwrap().focus, EnvsPaneFocus::Envs);
}

#[tokio::test(flavor = "multi_thread")]
async fn move_var_cursor_clamps_when_empty() {
    let (mut app, _d, _v) = app_fixture().await;
    apply_envs(&mut app, Action::OpenEnvsPage);
    apply_envs(&mut app, Action::EnvsPageMoveVarCursor(5));
    assert_eq!(page(&app).unwrap().selected_var, 0);
}

// ----- env form: create + rename -----

#[tokio::test(flavor = "multi_thread")]
async fn create_env_via_form_persists_and_reopens_page() {
    let (mut app, _d, _v) = app_fixture().await;
    apply_envs(&mut app, Action::OpenEnvsPage);
    apply_envs(&mut app, Action::OpenEnvForm);
    type_str(&mut app, "staging");
    apply_envs(&mut app, Action::EnvFormSubmit);
    let s = page(&app).expect("page reopens");
    assert_eq!(s.envs.len(), 1);
    assert_eq!(s.envs[0].name, "staging");
}

#[tokio::test(flavor = "multi_thread")]
async fn env_form_submit_empty_name_shows_error() {
    let (mut app, _d, _v) = app_fixture().await;
    apply_envs(&mut app, Action::OpenEnvsPage);
    apply_envs(&mut app, Action::OpenEnvForm);
    apply_envs(&mut app, Action::EnvFormSubmit);
    let Some(Modal::EnvForm(f)) = app.modal.as_ref() else {
        panic!("ainda no EnvForm");
    };
    assert!(f.error.as_deref().unwrap().contains("name"));
    assert!(
        f.input.is_some(),
        "a rejected submit keeps the field editable"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn env_form_char_and_backspace_edit_field() {
    let (mut app, _d, _v) = app_fixture().await;
    apply_envs(&mut app, Action::OpenEnvsPage);
    apply_envs(&mut app, Action::OpenEnvForm);
    type_str(&mut app, "ab");
    act(&mut app, Action::DeleteBackward);
    assert_eq!(field(&app), "a");
}

#[tokio::test(flavor = "multi_thread")]
async fn close_env_form_reopens_page() {
    let (mut app, _d, _v) = app_fixture().await;
    apply_envs(&mut app, Action::OpenEnvsPage);
    apply_envs(&mut app, Action::OpenEnvForm);
    apply_envs(&mut app, Action::CloseEnvForm);
    assert!(matches!(app.modal, Some(Modal::EnvsPage(_))));
}

// ----- var form -----

pub(super) async fn seed_env(app: &mut App, name: &str) {
    let _ = app.environments_store.create_env(name).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn set_var_via_form() {
    let (mut app, _d, _v) = app_fixture().await;
    seed_env(&mut app, "dev").await;
    apply_envs(&mut app, Action::OpenEnvsPage);
    apply_envs(&mut app, Action::EnvsPageFocusVars);
    apply_envs(&mut app, Action::OpenVarForm);
    // A new var opens on Key; Tab commits it and opens Value.
    type_str(&mut app, "API");
    apply_envs(&mut app, Action::VarFormFocusNext);
    type_str(&mut app, "https://x");
    apply_envs(&mut app, Action::VarFormSubmit);
    let s = page(&app).expect("page reabriu");
    assert_eq!(s.vars.len(), 1);
    assert_eq!(s.vars[0].key, "API");
}

#[tokio::test(flavor = "multi_thread")]
async fn var_form_submit_empty_key_shows_error() {
    let (mut app, _d, _v) = app_fixture().await;
    seed_env(&mut app, "dev").await;
    apply_envs(&mut app, Action::OpenEnvsPage);
    apply_envs(&mut app, Action::EnvsPageFocusVars);
    apply_envs(&mut app, Action::OpenVarForm);
    apply_envs(&mut app, Action::VarFormSubmit);
    let Some(Modal::VarForm(f)) = app.modal.as_ref() else {
        panic!("var form aberto");
    };
    assert!(f.error.is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn var_form_toggle_secret_and_focus_cycle() {
    let (mut app, _d, _v) = app_fixture().await;
    seed_env(&mut app, "dev").await;
    apply_envs(&mut app, Action::OpenEnvsPage);
    apply_envs(&mut app, Action::EnvsPageFocusVars);
    apply_envs(&mut app, Action::OpenVarForm);
    apply_envs(&mut app, Action::VarFormFocusNext);
    apply_envs(&mut app, Action::VarFormFocusNext);
    apply_envs(&mut app, Action::VarFormToggleSecret);
    apply_envs(&mut app, Action::VarFormFocusPrev);
    let Some(Modal::VarForm(f)) = app.modal.as_ref() else {
        panic!("var form aberto");
    };
    assert!(f.is_secret);
    assert_eq!(f.focus, VarFormFocus::Value);
}

#[tokio::test(flavor = "multi_thread")]
async fn var_form_value_cursor_navigates_and_edits_mid_string() {
    use crate::input::types::Motion;
    let (mut app, _d, _v) = app_fixture().await;
    seed_env(&mut app, "dev").await;
    apply_envs(&mut app, Action::OpenEnvsPage);
    apply_envs(&mut app, Action::EnvsPageFocusVars);
    apply_envs(&mut app, Action::OpenVarForm);
    apply_envs(&mut app, Action::VarFormFocusNext);
    type_str(&mut app, "abcde");
    act(&mut app, Action::Motion(Motion::Left, 1));
    act(&mut app, Action::Motion(Motion::Left, 1));
    act(&mut app, Action::DeleteForward);
    type_str(&mut app, "X");
    assert_eq!(field(&app), "abcXe");

    act(&mut app, Action::Motion(Motion::LineStart, 1));
    type_str(&mut app, "!");
    act(&mut app, Action::Motion(Motion::LineEnd, 1));
    type_str(&mut app, "?");
    assert_eq!(field(&app), "!abcXe?");
    apply_envs(&mut app, Action::VarFormFocusPrev);
    let Some(Modal::VarForm(f)) = app.modal.as_ref() else {
        panic!("var form aberto");
    };
    assert_eq!(f.value.as_str(), "!abcXe?", "leaving the field commits it");
}

/// The owner's case: clearing a long value is one operator, not a
/// held Backspace.
#[tokio::test(flavor = "multi_thread")]
async fn long_value_clears_with_a_line_operator() {
    use crate::input::types::Operator;
    let (mut app, _d, _v) = app_fixture().await;
    seed_env(&mut app, "dev").await;
    apply_envs(&mut app, Action::OpenEnvsPage);
    apply_envs(&mut app, Action::EnvsPageFocusVars);
    apply_envs(&mut app, Action::OpenVarForm);
    apply_envs(&mut app, Action::VarFormFocusNext);
    type_str(&mut app, &"x".repeat(300));
    act(&mut app, Action::ExitInsert);
    act(&mut app, Action::OperatorLinewise(Operator::Delete, 1));
    assert_eq!(field(&app), "");
    act(&mut app, Action::Undo);
    assert_eq!(field(&app).len(), 300, "undo brings it back");
}

#[tokio::test(flavor = "multi_thread")]
async fn env_form_cursor_navigation_works() {
    use crate::input::types::Motion;
    let (mut app, _d, _v) = app_fixture().await;
    apply_envs(&mut app, Action::OpenEnvsPage);
    apply_envs(&mut app, Action::OpenEnvForm);
    type_str(&mut app, "prod");
    act(&mut app, Action::Motion(Motion::Left, 1));
    type_str(&mut app, "X");
    act(&mut app, Action::Motion(Motion::LineStart, 1));
    act(&mut app, Action::DeleteForward);
    // "prod" → Left + 'X' = "proXd" → Home + Delete = drop leading 'p'.
    assert_eq!(field(&app), "roXd");
}

#[tokio::test(flavor = "multi_thread")]
async fn close_var_form_reopens_page() {
    let (mut app, _d, _v) = app_fixture().await;
    seed_env(&mut app, "dev").await;
    apply_envs(&mut app, Action::OpenEnvsPage);
    apply_envs(&mut app, Action::EnvsPageFocusVars);
    apply_envs(&mut app, Action::OpenVarForm);
    apply_envs(&mut app, Action::CloseVarForm);
    assert!(matches!(app.modal, Some(Modal::EnvsPage(_))));
}

// ----- delete env / var -----

#[tokio::test(flavor = "multi_thread")]
async fn delete_env_with_confirm_removes_it() {
    let (mut app, _d, _v) = app_fixture().await;
    seed_env(&mut app, "to-delete").await;
    apply_envs(&mut app, Action::OpenEnvsPage);
    apply_envs(&mut app, Action::OpenEnvDeleteConfirm);
    apply_envs(&mut app, Action::ConfirmEnvOrVarDelete);
    let s = page(&app).expect("reabriu");
    assert!(s.envs.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn cancel_env_delete_keeps_env() {
    let (mut app, _d, _v) = app_fixture().await;
    seed_env(&mut app, "keep").await;
    apply_envs(&mut app, Action::OpenEnvsPage);
    apply_envs(&mut app, Action::OpenEnvDeleteConfirm);
    apply_envs(&mut app, Action::CancelEnvOrVarDelete);
    let s = page(&app).expect("reabriu");
    assert_eq!(s.envs.len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn delete_var_with_confirm_removes_it() {
    let (mut app, _d, _v) = app_fixture().await;
    seed_env(&mut app, "dev").await;
    app.environments_store
        .set_var(httui_core::vault_config::SetVarInput {
            env_name: "dev".into(),
            key: "TARGET".into(),
            value: "v".into(),
            is_secret: false,
        })
        .await
        .unwrap();
    apply_envs(&mut app, Action::OpenEnvsPage);
    apply_envs(&mut app, Action::EnvsPageFocusVars);
    apply_envs(&mut app, Action::OpenVarDeleteConfirm);
    apply_envs(&mut app, Action::ConfirmEnvOrVarDelete);
    let s = page(&app).expect("reabriu");
    assert!(s.vars.is_empty());
}

// ----- env activate (a chord) -----

#[tokio::test(flavor = "multi_thread")]
async fn activate_env_via_page() {
    let (mut app, _d, _v) = app_fixture().await;
    seed_env(&mut app, "prod").await;
    apply_envs(&mut app, Action::OpenEnvsPage);
    apply_envs(&mut app, Action::EnvsPageActivateEnv);
    let s = page(&app).unwrap();
    assert_eq!(s.active.as_deref(), Some("prod"));
}

// ----- refresh_var_uses -----

#[tokio::test(flavor = "multi_thread")]
async fn var_uses_finds_md_references() {
    let (mut app, _d, vault) = app_fixture().await;
    seed_env(&mut app, "dev").await;
    app.environments_store
        .set_var(httui_core::vault_config::SetVarInput {
            env_name: "dev".into(),
            key: "API".into(),
            value: "v".into(),
            is_secret: false,
        })
        .await
        .unwrap();
    std::fs::write(
        vault.path().join("runbook.md"),
        "url: {{API}}/users\nbody: {{API.body}}\n",
    )
    .unwrap();
    apply_envs(&mut app, Action::OpenEnvsPage);
    apply_envs(&mut app, Action::EnvsPageFocusVars);
    let s = page(&app).unwrap();
    assert_eq!(s.var_uses.len(), 2);
    assert!(s.var_uses.iter().any(|u| u.snippet.contains("{{API}}")));
}

#[tokio::test(flavor = "multi_thread")]
async fn var_uses_empty_when_no_matches() {
    let (mut app, _d, _v) = app_fixture().await;
    seed_env(&mut app, "dev").await;
    app.environments_store
        .set_var(httui_core::vault_config::SetVarInput {
            env_name: "dev".into(),
            key: "UNUSED".into(),
            value: "v".into(),
            is_secret: false,
        })
        .await
        .unwrap();
    apply_envs(&mut app, Action::OpenEnvsPage);
    let s = page(&app).unwrap();
    assert!(s.var_uses.is_empty());
}

// ----- focus shortcuts -----

#[tokio::test(flavor = "multi_thread")]
async fn focus_envs_then_vars_then_envs() {
    let (mut app, _d, _v) = app_fixture().await;
    seed_env(&mut app, "x").await;
    apply_envs(&mut app, Action::OpenEnvsPage);
    apply_envs(&mut app, Action::EnvsPageFocusEnvs);
    assert_eq!(page(&app).unwrap().focus, EnvsPaneFocus::Envs);
    apply_envs(&mut app, Action::EnvsPageFocusVars);
    assert_eq!(page(&app).unwrap().focus, EnvsPaneFocus::Vars);
}

// ----- env form rename path -----

#[tokio::test(flavor = "multi_thread")]
async fn env_form_rename_existing_env() {
    let (mut app, _d, _v) = app_fixture().await;
    seed_env(&mut app, "old-name").await;
    apply_envs(&mut app, Action::OpenEnvsPage);
    apply_envs(&mut app, Action::OpenEnvEditForm);
    assert_eq!(field(&app), "old-name", "rename opens on the current name");
    set_field(&mut app, "new-name");
    apply_envs(&mut app, Action::EnvFormSubmit);
    let s = page(&app).unwrap();
    assert!(s.envs.iter().any(|e| e.name == "new-name"));
    assert!(!s.envs.iter().any(|e| e.name == "old-name"));
}

#[tokio::test(flavor = "multi_thread")]
async fn open_var_edit_form_prefills_existing_var() {
    let (mut app, _d, _v) = app_fixture().await;
    seed_env(&mut app, "dev").await;
    app.environments_store
        .set_var(httui_core::vault_config::SetVarInput {
            env_name: "dev".into(),
            key: "KEY".into(),
            value: "VAL".into(),
            is_secret: false,
        })
        .await
        .unwrap();
    apply_envs(&mut app, Action::OpenEnvsPage);
    apply_envs(&mut app, Action::EnvsPageFocusVars);
    apply_envs(&mut app, Action::OpenVarEditForm);
    let Some(Modal::VarForm(f)) = app.modal.as_ref() else {
        panic!("var form aberto");
    };
    assert_eq!(f.key.as_str(), "KEY");
    assert_eq!(f.value.as_str(), "VAL");
    assert!(f.editing.is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn var_form_backspace_in_each_focus_field() {
    let (mut app, _d, _v) = app_fixture().await;
    seed_env(&mut app, "dev").await;
    apply_envs(&mut app, Action::OpenEnvsPage);
    apply_envs(&mut app, Action::EnvsPageFocusVars);
    apply_envs(&mut app, Action::OpenVarForm);
    type_str(&mut app, "AB");
    act(&mut app, Action::DeleteBackward);
    apply_envs(&mut app, Action::VarFormFocusNext);
    type_str(&mut app, "1");
    act(&mut app, Action::DeleteBackward);
    apply_envs(&mut app, Action::VarFormFocusNext);
    let Some(Modal::VarForm(f)) = app.modal.as_ref() else {
        panic!("var form");
    };
    assert_eq!(f.key.as_str(), "A");
    assert_eq!(f.value.as_str(), "");
    assert!(f.input.is_none(), "the Secret toggle has no text input");
}

// Suppress unused-import warning when only some paths are exercised.
#[allow(dead_code)]
fn _ensure_imports(_: VarFormState) {}
