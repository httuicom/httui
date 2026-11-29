//! Clone-env form through the real `App` + `EnvironmentsStore`
//! (tempdir vault): submit, validation, checklist and name editing.

#![cfg(test)]

use crate::app::EnvCloneFormFocus;
use crate::input::action::Action;
use crate::modal::Modal;

use super::envs_page::apply_envs;
use super::envs_page_tests::{act, app_fixture, field, page, seed_env, set_field, type_str};

#[tokio::test(flavor = "multi_thread")]
async fn clone_env_form_copies_marked_vars() {
    let (mut app, _d, _v) = app_fixture().await;
    seed_env(&mut app, "src").await;
    for (k, v) in [("A", "1"), ("B", "2"), ("C", "3")] {
        app.environments_store
            .set_var(httui_core::vault_config::SetVarInput {
                env_name: "src".into(),
                key: k.into(),
                value: v.into(),
                is_secret: false,
            })
            .await
            .unwrap();
    }
    apply_envs(&mut app, Action::OpenEnvsPage);
    apply_envs(&mut app, Action::OpenEnvCloneForm);
    // 3 vars todas marcadas por default. Desmarca a 2ª (index 1).
    apply_envs(&mut app, Action::EnvCloneFormFocusToggle); // Name → Vars
    apply_envs(&mut app, Action::EnvCloneFormMoveVarCursor(1));
    apply_envs(&mut app, Action::EnvCloneFormToggleVar);
    apply_envs(&mut app, Action::EnvCloneFormSubmit);
    // Esperado: novo env "src-copy" com A e C, sem B.
    let s = page(&app).expect("page reaberta");
    assert!(s.envs.iter().any(|e| e.name == "src-copy"));
    let vars = app.environments_store.list_vars("src-copy").await.unwrap();
    let keys: Vec<_> = vars.iter().map(|v| v.key.as_str()).collect();
    assert!(keys.contains(&"A"));
    assert!(keys.contains(&"C"));
    assert!(!keys.contains(&"B"));
}

#[tokio::test(flavor = "multi_thread")]
async fn clone_env_form_empty_name_shows_error() {
    let (mut app, _d, _v) = app_fixture().await;
    seed_env(&mut app, "src").await;
    apply_envs(&mut app, Action::OpenEnvsPage);
    apply_envs(&mut app, Action::OpenEnvCloneForm);
    set_field(&mut app, "");
    apply_envs(&mut app, Action::EnvCloneFormSubmit);
    let Some(Modal::EnvCloneForm(s)) = app.modal.as_ref() else {
        panic!("clone form aberto");
    };
    assert!(s.error.as_deref().unwrap().contains("name"));
}

#[tokio::test(flavor = "multi_thread")]
async fn clone_env_form_dest_equals_source_shows_error() {
    let (mut app, _d, _v) = app_fixture().await;
    seed_env(&mut app, "src").await;
    apply_envs(&mut app, Action::OpenEnvsPage);
    apply_envs(&mut app, Action::OpenEnvCloneForm);
    set_field(&mut app, "src");
    apply_envs(&mut app, Action::EnvCloneFormSubmit);
    let Some(Modal::EnvCloneForm(s)) = app.modal.as_ref() else {
        panic!("clone form aberto");
    };
    assert!(s.error.as_deref().unwrap().contains("differ"));
}

#[tokio::test(flavor = "multi_thread")]
async fn clone_env_form_toggle_all_inverts_marks() {
    let (mut app, _d, _v) = app_fixture().await;
    seed_env(&mut app, "src").await;
    app.environments_store
        .set_var(httui_core::vault_config::SetVarInput {
            env_name: "src".into(),
            key: "K".into(),
            value: "v".into(),
            is_secret: false,
        })
        .await
        .unwrap();
    apply_envs(&mut app, Action::OpenEnvsPage);
    apply_envs(&mut app, Action::OpenEnvCloneForm);
    // Default: K marcada. Toggle-all desmarca tudo.
    apply_envs(&mut app, Action::EnvCloneFormToggleAll);
    if let Some(Modal::EnvCloneForm(s)) = app.modal.as_ref() {
        assert!(s.vars.iter().all(|v| !v.checked));
    } else {
        panic!("clone form aberto");
    }
    // Toggle-all de novo marca tudo.
    apply_envs(&mut app, Action::EnvCloneFormToggleAll);
    if let Some(Modal::EnvCloneForm(s)) = app.modal.as_ref() {
        assert!(s.vars.iter().all(|v| v.checked));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn clone_env_form_char_backspace_edit_name() {
    let (mut app, _d, _v) = app_fixture().await;
    seed_env(&mut app, "src").await;
    apply_envs(&mut app, Action::OpenEnvsPage);
    apply_envs(&mut app, Action::OpenEnvCloneForm);
    // Default name = "src-copy"; backspace 4× drops "copy".
    for _ in 0..4 {
        act(&mut app, Action::DeleteBackward);
    }
    type_str(&mut app, "v2");
    assert_eq!(field(&app), "src-v2");
    apply_envs(&mut app, Action::EnvCloneFormFocusToggle);
    let Some(Modal::EnvCloneForm(s)) = app.modal.as_ref() else {
        panic!("clone form aberto");
    };
    assert_eq!(s.name.as_str(), "src-v2", "leaving the name commits it");
    assert!(s.input.is_none(), "the checklist has no text input");
}

#[tokio::test(flavor = "multi_thread")]
async fn clone_env_form_focus_toggle_and_move_cursor() {
    let (mut app, _d, _v) = app_fixture().await;
    seed_env(&mut app, "src").await;
    for k in ["A", "B"] {
        app.environments_store
            .set_var(httui_core::vault_config::SetVarInput {
                env_name: "src".into(),
                key: k.into(),
                value: "v".into(),
                is_secret: false,
            })
            .await
            .unwrap();
    }
    apply_envs(&mut app, Action::OpenEnvsPage);
    apply_envs(&mut app, Action::OpenEnvCloneForm);
    apply_envs(&mut app, Action::EnvCloneFormFocusToggle);
    apply_envs(&mut app, Action::EnvCloneFormMoveVarCursor(1));
    apply_envs(&mut app, Action::EnvCloneFormMoveVarCursor(99)); // clamped
    if let Some(Modal::EnvCloneForm(s)) = app.modal.as_ref() {
        assert_eq!(s.focus, EnvCloneFormFocus::Vars);
        assert_eq!(s.selected_var, 1);
    } else {
        panic!("clone form aberto");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn close_clone_form_reopens_page() {
    let (mut app, _d, _v) = app_fixture().await;
    seed_env(&mut app, "src").await;
    apply_envs(&mut app, Action::OpenEnvsPage);
    apply_envs(&mut app, Action::OpenEnvCloneForm);
    apply_envs(&mut app, Action::CloseEnvCloneForm);
    assert!(matches!(app.modal, Some(Modal::EnvsPage(_))));
}
