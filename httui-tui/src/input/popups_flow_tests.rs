//! Popups and chords on a real app at a small terminal, driven by keys
//! through the scope walker: the environment picker beside the
//! sidebar, the Settings editor-mode row, and `gt` in DOC.

use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use httui_core::db::init_db;
use ratatui::backend::TestBackend;
use ratatui::Terminal;
use tempfile::TempDir;

use crate::app::{App, ResultPanelTab};
use crate::buffer::Cursor;
use crate::config::{Config, EditorMode};
use crate::input::scope::dispatch;
use crate::vault::ResolvedVault;

const NOTE: &str = "# api\n\nintro prose\n\n```http alias=first\nGET https://one.example\n```\n";

async fn app_on_note(mode: EditorMode) -> (App, TempDir, TempDir) {
    let data = TempDir::new().unwrap();
    let vault = TempDir::new().unwrap();
    std::fs::write(vault.path().join("api.md"), NOTE).unwrap();
    std::fs::write(vault.path().join("other.md"), "# other\n").unwrap();
    std::fs::create_dir_all(vault.path().join("envs")).unwrap();
    for env in ["dev", "prod"] {
        std::fs::write(vault.path().join(format!("envs/{env}.toml")), "[vars]\n").unwrap();
    }
    let pool = init_db(data.path()).await.unwrap();
    let resolved = ResolvedVault {
        vault: vault.path().to_path_buf(),
    };
    let mut app = App::new(Config::default(), resolved, pool);
    app.config_path = Some(data.path().join("config.toml"));
    app.config.editor.mode = mode;
    app.open_document(PathBuf::from("api.md"), true).unwrap();
    (app, data, vault)
}

fn press(app: &mut App, code: KeyCode, mods: KeyModifiers) {
    dispatch(app, KeyEvent::new(code, mods));
}

fn keys(app: &mut App, text: &str) {
    for c in text.chars() {
        press(app, KeyCode::Char(c), KeyModifiers::NONE);
    }
}

fn rows(app: &mut App, w: u16, h: u16) -> Vec<String> {
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    terminal.draw(|f| crate::ui::render(f, app)).unwrap();
    let buf = terminal.backend().buffer().clone();
    (0..h)
        .map(|y| (0..w).map(|x| buf[(x, y)].symbol()).collect())
        .collect()
}

fn block_segment(app: &App) -> usize {
    app.document()
        .unwrap()
        .segments()
        .iter()
        .position(|s| s.is_block())
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_env_picker_beside_the_sidebar_at_80_cols_shows_its_whole_footer() {
    let (mut app, _d, _v) = app_on_note(EditorMode::Vim).await;
    app.tree.visible = true;
    press(&mut app, KeyCode::Char('e'), KeyModifiers::ALT);
    assert!(matches!(
        app.modal,
        Some(crate::modal::Modal::EnvironmentPicker(_))
    ));
    let rows = rows(&mut app, 80, 25);
    let footer = rows.iter().find(|r| r.contains("j/k move")).unwrap();
    assert!(footer.contains("Enter activate  Esc/q close"), "{footer}");
    assert!(rows.iter().any(|r| r.contains("prod")), "{rows:#?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_editor_mode_description_follows_the_value_it_was_switched_to() {
    let (mut app, _d, _v) = app_on_note(EditorMode::Standard).await;
    press(&mut app, KeyCode::Char(','), KeyModifiers::ALT);
    press(&mut app, KeyCode::Tab, KeyModifiers::NONE);
    press(&mut app, KeyCode::Tab, KeyModifiers::NONE);
    let before = rows(&mut app, 140, 25).join("\n");
    assert!(before.contains("Ctrl-Z/Y/C/V/S"), "{before}");

    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(app.config.editor.mode, EditorMode::Vim);
    let after = rows(&mut app, 140, 25).join("\n");
    assert!(after.contains("Full modal engine"), "{after}");
    assert!(!after.contains("Ctrl-Z/Y/C/V/S"), "{after}");
}

#[tokio::test(flavor = "multi_thread")]
async fn gt_on_prose_switches_editor_tabs() {
    let (mut app, _d, _v) = app_on_note(EditorMode::Vim).await;
    app.open_in_new_tab(PathBuf::from("other.md")).unwrap();
    app.tabs.active = 0;
    app.document_mut().unwrap().set_cursor(Cursor::InProse {
        segment_idx: 0,
        offset: 0,
    });
    keys(&mut app, "gt");
    assert_eq!(app.tabs.active, 1);
    keys(&mut app, "gT");
    assert_eq!(app.tabs.active, 0);
}

/// `gt` / `gT` on a block cycle its result tab — documented in the
/// keymap help as `gt / gT (on block)`; editor tabs stay put.
#[tokio::test(flavor = "multi_thread")]
async fn gt_on_a_block_cycles_its_result_tab_and_keeps_the_editor_tab() {
    let (mut app, _d, _v) = app_on_note(EditorMode::Vim).await;
    app.open_in_new_tab(PathBuf::from("other.md")).unwrap();
    app.tabs.active = 0;
    let seg = block_segment(&app);
    app.document_mut().unwrap().set_cursor(Cursor::InBlock {
        segment_idx: seg,
        offset: 0,
    });
    let id = app.document_mut().unwrap().block_ids().next().unwrap();
    keys(&mut app, "gt");
    assert_eq!(app.tabs.active, 0, "editor tab unchanged");
    assert_eq!(
        app.result_tab_for(id),
        ResultPanelTab::Result.next_for("http")
    );
    keys(&mut app, "gT");
    assert_eq!(app.result_tab_for(id), ResultPanelTab::Result);
}
