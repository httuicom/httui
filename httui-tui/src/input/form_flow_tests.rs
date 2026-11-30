//! Modal forms driven key by key through the scope walker — the path a
//! real keystroke takes: modal handler → field editor → applier → render.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use httui_core::db::init_db;
use ratatui::backend::{Backend, TestBackend};
use ratatui::Terminal;
use tempfile::TempDir;

use crate::app::App;
use crate::buffer::{Cursor, Document};
use crate::config::{Config, EditorMode};
use crate::input::action::Action;
use crate::input::dispatch::apply_action;
use crate::input::scope::dispatch;
use crate::modal::Modal;
use crate::pane::{Pane, TabState};
use crate::vault::ResolvedVault;
use crate::vim::mode::Mode;

async fn app_in(mode: EditorMode) -> (App, TempDir, TempDir) {
    let data = TempDir::new().unwrap();
    let vault = TempDir::new().unwrap();
    let pool = init_db(data.path()).await.unwrap();
    let resolved = ResolvedVault {
        vault: vault.path().to_path_buf(),
    };
    let mut app = App::new(Config::default(), resolved, pool);
    app.config.editor.mode = mode;
    (app, data, vault)
}

fn press(app: &mut App, code: KeyCode) {
    dispatch(app, KeyEvent::new(code, KeyModifiers::NONE));
}

fn ctrl(app: &mut App, c: char) {
    dispatch(app, KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL));
}

fn keys(app: &mut App, text: &str) {
    for c in text.chars() {
        press(app, KeyCode::Char(c));
    }
}

fn field(app: &App) -> String {
    app.modal
        .as_ref()
        .and_then(|m| m.text_input())
        .map(|t| t.current_text())
        .unwrap_or_default()
}

/// Paint the whole app; returns the screen text and the terminal caret.
fn render(app: &mut App) -> (String, Option<(u16, u16)>) {
    let (w, h) = (100, 32);
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    terminal.draw(|f| crate::ui::render(f, app)).unwrap();
    let caret = terminal
        .backend_mut()
        .get_cursor_position()
        .ok()
        .map(|p| (p.x, p.y));
    let buf = terminal.backend().buffer().clone();
    let text = (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .map(|(x, y)| buf[(x, y)].symbol().to_string())
        .collect();
    (text, caret)
}

async fn seed_env(app: &App, name: &str) {
    app.environments_store.create_env(name).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn vim_long_value_is_cleared_with_dd_and_restored_with_u() {
    let (mut app, _d, _v) = app_in(EditorMode::Vim).await;
    seed_env(&app, "dev").await;
    apply_action(&mut app, Action::OpenEnvsPage, true);
    apply_action(&mut app, Action::EnvsPageFocusVars, true);
    apply_action(&mut app, Action::OpenVarForm, true);
    assert_eq!(app.vim.mode, Mode::Insert, "a new var opens ready to type");

    keys(&mut app, "TOKEN");
    press(&mut app, KeyCode::Tab);
    let long = "x".repeat(400);
    keys(&mut app, &long);
    assert_eq!(field(&app), long);
    let (_, caret) = render(&mut app);
    assert!(
        caret.is_some(),
        "the panned field keeps its caret on screen"
    );

    press(&mut app, KeyCode::Esc);
    assert_eq!(
        app.vim.mode,
        Mode::Normal,
        "Esc leaves INSERT, keeps the form"
    );
    assert!(matches!(app.modal, Some(Modal::VarForm(_))));
    keys(&mut app, "dd");
    assert_eq!(field(&app), "");
    keys(&mut app, "u");
    assert_eq!(field(&app).len(), 400);
    keys(&mut app, "0cwvalue");
    press(&mut app, KeyCode::Esc);
    assert_eq!(field(&app), "value");

    keys(&mut app, "k");
    let Some(Modal::VarForm(f)) = app.modal.as_ref() else {
        panic!("var form");
    };
    assert_eq!(
        f.value.as_str(),
        "value",
        "k in NORMAL moves up and commits"
    );
    assert_eq!(field(&app), "TOKEN");
    press(&mut app, KeyCode::Enter);
    let vars = app.environments_store.list_vars("dev").await.unwrap();
    assert!(vars.iter().any(|v| v.key == "TOKEN" && v.value == "value"));
}

#[tokio::test(flavor = "multi_thread")]
async fn vim_esc_in_normal_cancels_and_editing_keys_never_leak() {
    let (mut app, _d, _v) = app_in(EditorMode::Vim).await;
    apply_action(&mut app, Action::OpenEnvsPage, true);
    apply_action(&mut app, Action::OpenEnvForm, true);
    keys(&mut app, "qa:");
    assert_eq!(field(&app), "qa:", "`:` is typed, not the ex prompt");
    press(&mut app, KeyCode::Esc);
    press(&mut app, KeyCode::Esc);
    assert!(
        matches!(app.modal, Some(Modal::EnvsPage(_))),
        "Esc in NORMAL closes the form back to the page"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn standard_connection_form_types_cycles_driver_and_submits() {
    let (mut app, _d, vault) = app_in(EditorMode::Standard).await;
    apply_action(&mut app, Action::OpenConnectionForm, true);
    keys(&mut app, "locl");
    press(&mut app, KeyCode::Left);
    keys(&mut app, "a");
    assert_eq!(field(&app), "local");
    press(&mut app, KeyCode::Tab); // Driver
    press(&mut app, KeyCode::Right);
    press(&mut app, KeyCode::Right); // sqlite
    for _ in 0..3 {
        press(&mut app, KeyCode::Tab);
    } // Host → Port → Database
    keys(&mut app, "/tmp/x.db");
    let (text, caret) = render(&mut app);
    assert!(text.contains("/tmp/x.db"), "{text}");
    assert!(caret.is_some());
    ctrl(&mut app, 's');
    assert!(
        matches!(app.modal, Some(Modal::Connections(_))),
        "{:?}",
        app.modal
    );
    let toml = std::fs::read_to_string(vault.path().join("connections.toml")).unwrap();
    assert!(
        toml.contains("[connections.local]") && toml.contains("sqlite"),
        "{toml}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn clone_form_edits_the_name_and_walks_the_checklist() {
    let (mut app, _d, _v) = app_in(EditorMode::Standard).await;
    seed_env(&app, "src").await;
    apply_action(&mut app, Action::OpenEnvsPage, true);
    apply_action(&mut app, Action::EnvsPageFocusEnvs, true);
    apply_action(&mut app, Action::OpenEnvCloneForm, true);
    press(&mut app, KeyCode::Home);
    keys(&mut app, "new-");
    assert_eq!(field(&app), "new-src-copy");
    let (_, caret) = render(&mut app);
    assert!(caret.is_some());
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Enter);
    let envs = app.environments_store.list_envs().await.unwrap();
    assert!(envs.iter().any(|e| e.name == "new-src-copy"), "{envs:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn vault_forms_tab_between_fields_and_report_errors_inline() {
    let (mut app, _d, _v) = app_in(EditorMode::Standard).await;
    apply_action(&mut app, Action::OpenVaultCreateForm, true);
    keys(&mut app, "demo");
    press(&mut app, KeyCode::Tab);
    let Some(Modal::VaultCreateForm(s)) = app.modal.as_ref() else {
        panic!("create form");
    };
    assert_eq!(s.name.as_str(), "demo");
    press(&mut app, KeyCode::End);
    for _ in 0..200 {
        press(&mut app, KeyCode::Backspace);
    }
    keys(&mut app, "/definitely/not/a/dir");
    render(&mut app);
    press(&mut app, KeyCode::Enter);
    let Some(Modal::VaultCreateForm(s)) = app.modal.as_ref() else {
        panic!("a bad parent keeps the form open");
    };
    assert!(s.error.is_some());
    assert_eq!(s.parent.as_str(), "/definitely/not/a/dir");

    app.modal = None;
    apply_action(&mut app, Action::OpenVaultCloneForm, true);
    keys(&mut app, "not a url");
    press(&mut app, KeyCode::BackTab);
    press(&mut app, KeyCode::Tab);
    assert_eq!(field(&app), "not a url");
    render(&mut app);
    press(&mut app, KeyCode::Enter);
    let Some(Modal::VaultCloneForm(s)) = app.modal.as_ref() else {
        panic!("a bad url keeps the form open");
    };
    assert!(s.error.is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn missing_secret_value_is_typed_masked_and_cancelled() {
    use httui_core::vault_config::missing_secrets::{MissingKind, MissingRef};
    let (mut app, _d, _v) = app_in(EditorMode::Standard).await;
    app.pending_secrets = vec![MissingRef {
        source_file: "connections.toml".into(),
        label: "connection `pg` / password".into(),
        keychain_key: "conn:pg:password".into(),
        kind: MissingKind::Connection,
    }];
    app.open_pending_secrets_modal();
    press(&mut app, KeyCode::Enter);
    assert!(app.form_input_active());
    press(&mut app, KeyCode::Enter);
    assert!(
        app.form_input_active(),
        "an empty value is refused, still editing"
    );
    keys(&mut app, "hunter2");
    let (text, caret) = render(&mut app);
    assert!(
        !text.contains("hunter2") && text.contains("•••••••"),
        "masked"
    );
    assert!(caret.is_some());
    press(&mut app, KeyCode::Esc);
    let Some(Modal::VaultMissingSecrets(s)) = app.modal.as_ref() else {
        panic!("still on the list");
    };
    assert!(!s.editing && s.input.is_none());
    assert_eq!(
        s.items[0].value.as_str(),
        "",
        "cancel drops the typed value"
    );
    assert_eq!(app.vim.mode, Mode::Modal);
    press(&mut app, KeyCode::Char('j'));
    assert!(!app.form_input_active());
}

#[tokio::test(flavor = "multi_thread")]
async fn block_settings_edit_both_fields_and_write_back() {
    let (mut app, _d, vault) = app_in(EditorMode::Standard).await;
    let md = "```db-sqlite alias=q limit=50\nSELECT 1;\n```\n";
    let doc = Document::from_markdown(md).unwrap();
    app.tabs.tabs = vec![TabState::new(Pane::new(doc, vault.path().join("n.md")))];
    app.tabs.active = 0;
    let segment_idx = app
        .document()
        .unwrap()
        .segments()
        .iter()
        .position(|s| matches!(s, crate::buffer::Segment::Block(_)))
        .unwrap();
    app.document_mut().unwrap().set_cursor(Cursor::InBlock {
        segment_idx,
        offset: 0,
    });
    apply_action(&mut app, Action::OpenDbSettingsModal, true);
    assert_eq!(field(&app), "q", "the alias comes first");
    press(&mut app, KeyCode::Tab);
    assert_eq!(field(&app), "50");
    keys(&mut app, "0");
    press(&mut app, KeyCode::Tab);
    keys(&mut app, "900");
    let (text, caret) = render(&mut app);
    assert!(caret.is_some());
    assert!(
        text.contains("1 blocks") && !text.contains("·●"),
        "the status bar describes the note, not the field being typed in"
    );
    press(&mut app, KeyCode::Enter);
    assert!(app.modal.is_none());
    let Some(crate::buffer::Segment::Block(b)) =
        app.document().unwrap().segments().get(segment_idx)
    else {
        panic!("block");
    };
    assert_eq!(b.params.get("limit").and_then(|v| v.as_u64()), Some(500));
    assert_eq!(
        b.params.get("timeout_ms").and_then(|v| v.as_u64()),
        Some(900)
    );
    assert_eq!(
        app.status_message.as_ref().map(|s| s.text.as_str()),
        Some("settings saved · limit 500 · timeout_ms 900"),
        "the untouched alias and display are left out"
    );
}
