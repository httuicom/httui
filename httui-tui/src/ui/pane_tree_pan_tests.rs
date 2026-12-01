//! The horizontal pan of a DOC pane tracks the text on screen: a block
//! line that grew past the card pans, and undoing it back to a short
//! line shows that line from its start without moving the cursor.

use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use httui_core::db::init_db;
use ratatui::{backend::TestBackend, Terminal};
use tempfile::TempDir;

use crate::app::App;
use crate::buffer::{Cursor, Segment};
use crate::config::{Config, EditorMode};
use crate::input::scope::dispatch;
use crate::vault::ResolvedVault;

const SQL: &str = "SELECT id, email FROM users";

async fn app_on(note: &str, mode: EditorMode) -> (App, TempDir, TempDir) {
    let data = TempDir::new().unwrap();
    let vault = TempDir::new().unwrap();
    std::fs::write(vault.path().join("n.md"), note).unwrap();
    let pool = init_db(data.path()).await.unwrap();
    let resolved = ResolvedVault {
        vault: vault.path().to_path_buf(),
    };
    let mut app = App::new(Config::default(), resolved, pool);
    app.config.editor.mode = mode;
    app.open_document(PathBuf::from("n.md"), true).unwrap();
    (app, data, vault)
}

fn screen(app: &mut App) -> String {
    let (w, h) = (60, 16);
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    terminal.draw(|f| crate::ui::render(f, app)).unwrap();
    let buf = terminal.backend().buffer().clone();
    (0..h)
        .map(|y| (0..w).map(|x| buf[(x, y)].symbol()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}

fn press(app: &mut App, code: KeyCode, mods: KeyModifiers) {
    dispatch(app, KeyEvent::new(code, mods));
}

/// Open the note with the caret after the query's last char, painted
/// once so the pane knows its width.
async fn caret_after_query(mode: EditorMode) -> (App, TempDir, TempDir) {
    let note = format!("intro\n\n```db-postgres alias=q\n{SQL}\n```\n");
    let (mut app, d, v) = app_on(&note, mode).await;
    let doc = app.document_mut().unwrap();
    let idx = doc.segments().iter().position(Segment::is_block).unwrap();
    let offset = doc.block_at(idx).unwrap().raw.line_to_char(1) + SQL.chars().count();
    doc.set_cursor(Cursor::InBlock {
        segment_idx: idx,
        offset,
    });
    screen(&mut app);
    (app, d, v)
}

fn type_past_the_card(app: &mut App) {
    for _ in 0..50 {
        press(app, KeyCode::Char('x'), KeyModifiers::NONE);
    }
    let panned = screen(app);
    assert!(
        !panned.contains("SELECT"),
        "the grown line pans its head away:\n{panned}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn standard_undo_back_to_a_short_line_unpans_the_card() {
    let (mut app, _d, _v) = caret_after_query(EditorMode::Standard).await;
    type_past_the_card(&mut app);
    press(&mut app, KeyCode::Char('z'), KeyModifiers::CONTROL);
    let after = screen(&mut app);
    assert!(after.contains(SQL), "query shown from its start:\n{after}");
    assert_eq!(app.active_pane().unwrap().viewport_left, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn vim_undo_back_to_a_short_line_unpans_the_card() {
    let (mut app, _d, _v) = caret_after_query(EditorMode::Vim).await;
    press(&mut app, KeyCode::Char('a'), KeyModifiers::NONE);
    type_past_the_card(&mut app);
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    press(&mut app, KeyCode::Char('u'), KeyModifiers::NONE);
    let after = screen(&mut app);
    assert!(after.contains(SQL), "query shown from its start:\n{after}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_change_made_outside_the_keys_unpans_on_the_next_frame() {
    let (mut app, _d, _v) = caret_after_query(EditorMode::Standard).await;
    type_past_the_card(&mut app);
    assert!(app.document_mut().unwrap().undo());
    let after = screen(&mut app);
    assert!(after.contains(SQL), "query shown from its start:\n{after}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_long_line_keeps_the_pan_its_caret_needs() {
    let (mut app, _d, _v) = caret_after_query(EditorMode::Standard).await;
    type_past_the_card(&mut app);
    let left = app.active_pane().unwrap().viewport_left;
    assert!(left > 0);
    screen(&mut app);
    assert_eq!(app.active_pane().unwrap().viewport_left, left, "stable");
}
