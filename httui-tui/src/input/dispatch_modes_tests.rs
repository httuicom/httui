//! The direct vim dispatcher (`input::dispatch::dispatch`): every mode
//! reaches its parser, modal keys reach the open modal, and a form
//! field only takes text editing.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use httui_core::db::init_db;
use tempfile::TempDir;

use crate::app::{App, SettingsPageState, SettingsSection};
use crate::config::Config;
use crate::input::dispatch::dispatch;
use crate::modal::Modal;
use crate::vault::ResolvedVault;
use crate::vim::mode::Mode;

async fn app_on(body: &str) -> (App, TempDir, TempDir) {
    let data = TempDir::new().unwrap();
    let vault = TempDir::new().unwrap();
    std::fs::write(vault.path().join("n.md"), body).unwrap();
    let pool = init_db(data.path()).await.unwrap();
    let resolved = ResolvedVault {
        vault: vault.path().to_path_buf(),
    };
    let mut app = App::new(Config::default(), resolved, pool);
    app.open_document(std::path::PathBuf::from("n.md"), true)
        .unwrap();
    (app, data, vault)
}

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

#[tokio::test(flavor = "multi_thread")]
async fn esc_in_every_parser_mode_reaches_its_parser_without_panicking() {
    let (mut app, _d, _v) = app_on("# n\n\nprose\n").await;
    for mode in [
        Mode::CommandLine,
        Mode::Search,
        Mode::QuickOpen,
        Mode::Tree,
        Mode::TreePrompt,
        Mode::Visual,
        Mode::VisualLine,
        Mode::DbRowDetail,
        Mode::HttpResponseDetail,
        Mode::FenceEdit,
        Mode::ContentSearch,
        Mode::Git,
    ] {
        app.vim.mode = mode;
        dispatch(&mut app, key(KeyCode::Esc));
        assert_ne!(
            app.vim.mode,
            Mode::Insert,
            "Esc from {mode:?} never lands in Insert"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn command_line_mode_collects_the_typed_command() {
    let (mut app, _d, _v) = app_on("# n\n").await;
    dispatch(&mut app, key(KeyCode::Char(':')));
    assert_eq!(app.vim.mode, Mode::CommandLine);
    dispatch(&mut app, key(KeyCode::Char('w')));
    assert_eq!(app.vim.mode, Mode::CommandLine, "typing stays on the line");
    dispatch(&mut app, key(KeyCode::Esc));
    assert_eq!(app.vim.mode, Mode::Normal);
}

#[tokio::test(flavor = "multi_thread")]
async fn modal_keys_reach_the_settings_page() {
    let (mut app, data, _v) = app_on("# n\n").await;
    let mut page = SettingsPageState::new(data.path().join("config.toml"));
    page.section = SettingsSection::Editor;
    page.editor_cursor = crate::input::apply::settings_page::editor_view(&app)
        .iter()
        .position(|r| r.label.contains("min height"))
        .unwrap();
    app.modal = Some(Modal::Settings(page));
    app.vim.mode = Mode::Modal;
    dispatch(&mut app, key(KeyCode::Char('-')));
    assert_eq!(app.config.blocks.input_min_rows, 3, "5 steps back to 3");
    dispatch(&mut app, key(KeyCode::Char('+')));
    assert_eq!(app.config.blocks.input_min_rows, 5);
    dispatch(&mut app, key(KeyCode::Esc));
    assert!(app.modal.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_closing_modal_returns_to_normal_mode() {
    let (mut app, _d, _v) = app_on("# n\n").await;
    app.modal = Some(Modal::Help);
    app.vim.mode = Mode::Modal;
    dispatch(&mut app, key(KeyCode::Esc));
    assert!(app.modal.is_none());
    assert_eq!(app.vim.mode, Mode::Normal);
}

#[tokio::test(flavor = "multi_thread")]
async fn modal_mode_without_a_modal_falls_back_to_normal() {
    let (mut app, _d, _v) = app_on("# n\n").await;
    app.modal = None;
    app.vim.mode = Mode::Modal;
    dispatch(&mut app, key(KeyCode::Char('j')));
    assert_eq!(app.vim.mode, Mode::Normal);
}

#[tokio::test(flavor = "multi_thread")]
async fn ctrl_space_in_insert_asks_for_completions() {
    let (mut app, _d, _v) = app_on("# n\n\n```db-sqlite alias=q connection=none\nSEL\n```\n").await;
    let doc = app.document_mut().unwrap();
    let idx = doc.segments().iter().position(|s| s.is_block()).unwrap();
    doc.set_cursor(crate::buffer::Cursor::InBlock {
        segment_idx: idx,
        offset: 3,
    });
    app.vim.mode = Mode::Insert;
    let before = app.document().unwrap().to_markdown();
    dispatch(
        &mut app,
        KeyEvent::new(KeyCode::Char(' '), KeyModifiers::CONTROL),
    );
    assert_eq!(app.vim.mode, Mode::Insert);
    assert_eq!(
        app.document().unwrap().to_markdown(),
        before,
        "Ctrl+Space opens completions instead of typing a space"
    );
}
