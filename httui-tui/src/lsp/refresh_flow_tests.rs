//! Environment changes reach the server as `httui/refresh`, so the
//! tokens and diagnostics of `{{VAR}}` follow without an edit.

use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use httui_core::vault_config::EnvironmentsStore;
use serde_json::Value;

use super::harness::Harness;
use crate::app::App;
use crate::config::EditorMode;
use crate::input::action::Action;

const NOTE: &str = "```http alias=a\nGET https://x.test/{{TOKEN}}\n```\n";

/// A ready app whose environments live in its own vault, with `dev`
/// and `prod` and no active one.
async fn with_envs() -> Harness {
    let mut h = Harness::ready(&[("note.md", NOTE)]).await;
    let vault = h.vault.path().to_path_buf();
    h.app.environments_store = EnvironmentsStore::new(vault.clone(), vault.join("user.toml"));
    for env in ["dev", "prod"] {
        h.app.environments_store.create_env(env).await.unwrap();
    }
    h.app.config.editor.mode = EditorMode::Vim;
    h
}

fn press(app: &mut App, code: KeyCode) {
    crate::input::scope::dispatch(app, KeyEvent::new(code, KeyModifiers::NONE));
}

fn act(app: &mut App, action: Action) {
    crate::input::dispatch::apply_action(app, action, true);
}

fn refreshes(messages: &[Value]) -> usize {
    messages
        .iter()
        .filter(|m| m["method"] == "httui/refresh")
        .count()
}

/// Until the fake has read more than `before` refreshes.
async fn refreshed_after(h: &Harness, before: usize) {
    h.server.wait_for(|m| refreshes(m) > before).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn activating_an_environment_refreshes_and_tokens_are_asked_again() {
    let mut h = with_envs().await;
    let uri = h.uri("note.md");
    h.idle(Duration::from_millis(50)).await;
    let before = refreshes(&h.server.received());

    crate::input::scope::dispatch(
        &mut h.app,
        KeyEvent::new(KeyCode::Char('e'), KeyModifiers::ALT),
    );
    press(&mut h.app, KeyCode::Char('j'));
    press(&mut h.app, KeyCode::Enter);
    assert_eq!(h.app.active_env_name.as_deref(), Some("prod"));
    refreshed_after(&h, before).await;

    // The next tick asks for the note's tokens again.
    let tokens_after_refresh = |m: &[Value]| {
        let last_refresh = m.iter().rposition(|m| m["method"] == "httui/refresh");
        last_refresh.is_some_and(|at| {
            m[at..].iter().any(|m| {
                m["method"] == "textDocument/semanticTokens/full"
                    && m["params"]["textDocument"]["uri"] == uri.as_str()
            })
        })
    };
    let deadline = tokio::time::Instant::now() + super::fake_server::WAIT;
    while !tokens_after_refresh(&h.server.received()) {
        assert!(tokio::time::Instant::now() < deadline, "no tokens asked");
        h.idle(Duration::from_millis(20)).await;
    }

    let before = refreshes(&h.server.received());
    act(&mut h.app, Action::ActivateEnvByIndex(1));
    assert_eq!(h.app.active_env_name.as_deref(), Some("dev"));
    refreshed_after(&h, before).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn setting_and_deleting_a_variable_refreshes() {
    let mut h = with_envs().await;
    let before = refreshes(&h.server.received());
    act(&mut h.app, Action::OpenEnvsPage);
    act(&mut h.app, Action::EnvsPageFocusVars);
    act(&mut h.app, Action::OpenVarForm);
    for c in "TOKEN".chars() {
        act(&mut h.app, Action::InsertChar(c));
    }
    act(&mut h.app, Action::VarFormFocusNext);
    for c in "abc".chars() {
        act(&mut h.app, Action::InsertChar(c));
    }
    act(&mut h.app, Action::VarFormSubmit);
    assert!(
        h.app
            .status_message
            .as_ref()
            .unwrap()
            .text
            .contains("set var"),
        "the var was saved"
    );
    refreshed_after(&h, before).await;

    let before = refreshes(&h.server.received());
    act(&mut h.app, Action::OpenVarDeleteConfirm);
    act(&mut h.app, Action::ConfirmEnvOrVarDelete);
    let vars = h.app.environments_store.list_vars("dev").await.unwrap();
    assert!(vars.is_empty(), "the var was deleted");
    refreshed_after(&h, before).await;
}
