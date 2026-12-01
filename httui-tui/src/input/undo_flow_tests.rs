//! Undo / redo and the dirty flag driven by real keys through the
//! scope walker: edits inside a block's raw text rewind like prose,
//! and history moves that land on the saved revision leave the note
//! clean.

use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use httui_core::db::init_db;
use tempfile::TempDir;

use crate::app::{App, AppView};
use crate::buffer::{Cursor, Segment};
use crate::config::{Config, EditorMode};
use crate::input::scope::dispatch;
use crate::vault::ResolvedVault;

const NOTE: &str =
    "# api\n\nintro prose\n\n```http alias=first\nGET https://one.example\n```\n\ntail prose\n";

async fn app_on_note(mode: EditorMode) -> (App, TempDir, TempDir) {
    let data = TempDir::new().unwrap();
    let vault = TempDir::new().unwrap();
    std::fs::write(vault.path().join("api.md"), NOTE).unwrap();
    let pool = init_db(data.path()).await.unwrap();
    let resolved = ResolvedVault {
        vault: vault.path().to_path_buf(),
    };
    let mut app = App::new(Config::default(), resolved, pool);
    app.config.editor.mode = mode;
    app.open_document(PathBuf::from("api.md"), true).unwrap();
    (app, data, vault)
}

fn block_idx(app: &App) -> usize {
    app.document()
        .unwrap()
        .segments()
        .iter()
        .position(Segment::is_block)
        .unwrap()
}

/// Park the cursor at the start of the block's request line.
fn cursor_on_request_line(app: &mut App) -> usize {
    let idx = block_idx(app);
    let doc = app.document_mut().unwrap();
    let offset = doc.block_at(idx).unwrap().raw.line_to_char(1);
    doc.set_cursor(Cursor::InBlock {
        segment_idx: idx,
        offset,
    });
    idx
}

/// Park the cursor at the start of the intro prose run.
fn cursor_in_prose(app: &mut App) {
    app.document_mut().unwrap().set_cursor(Cursor::InProse {
        segment_idx: 0,
        offset: 0,
    });
}

fn raw(app: &App) -> String {
    let doc = app.document().unwrap();
    doc.block_at(block_idx(app)).unwrap().raw.to_string()
}

fn request_line(app: &App) -> String {
    raw(app).lines().nth(1).unwrap().to_string()
}

fn press(app: &mut App, code: KeyCode, mods: KeyModifiers) {
    dispatch(app, KeyEvent::new(code, mods));
}

fn ctrl(app: &mut App, c: char) {
    press(app, KeyCode::Char(c), KeyModifiers::CONTROL);
}

fn keys(app: &mut App, text: &str) {
    for c in text.chars() {
        press(app, KeyCode::Char(c), KeyModifiers::NONE);
    }
}

fn dirty(app: &App) -> bool {
    app.document().unwrap().is_dirty()
}

#[tokio::test(flavor = "multi_thread")]
async fn standard_typing_in_a_block_undoes_and_redoes() {
    let (mut app, _d, _v) = app_on_note(EditorMode::Standard).await;
    cursor_on_request_line(&mut app);
    keys(&mut app, "xy");
    assert_eq!(request_line(&app), "xyGET https://one.example");

    ctrl(&mut app, 'z');
    assert_eq!(request_line(&app), "GET https://one.example");
    assert!(!dirty(&app), "undo landed on the loaded content");

    ctrl(&mut app, 'y');
    assert_eq!(request_line(&app), "xyGET https://one.example");
    assert!(dirty(&app));
}

#[tokio::test(flavor = "multi_thread")]
async fn standard_end_in_a_block_appends_after_the_last_char() {
    let (mut app, _d, _v) = app_on_note(EditorMode::Standard).await;
    cursor_on_request_line(&mut app);
    press(&mut app, KeyCode::End, KeyModifiers::NONE);
    keys(&mut app, "/x");
    assert_eq!(request_line(&app), "GET https://one.example/x");
}

#[tokio::test(flavor = "multi_thread")]
async fn vim_insert_end_in_a_block_appends_after_the_last_char() {
    let (mut app, _d, _v) = app_on_note(EditorMode::Vim).await;
    cursor_on_request_line(&mut app);
    keys(&mut app, "i");
    press(&mut app, KeyCode::End, KeyModifiers::NONE);
    keys(&mut app, "/x");
    assert_eq!(request_line(&app), "GET https://one.example/x");
}

#[tokio::test(flavor = "multi_thread")]
async fn standard_r_and_dot_in_a_block_are_undoable() {
    let (mut app, _d, _v) = app_on_note(EditorMode::Standard).await;
    cursor_on_request_line(&mut app);
    keys(&mut app, "r");
    assert_eq!(request_line(&app), "rGET https://one.example");
    ctrl(&mut app, 'z');
    assert_eq!(request_line(&app), "GET https://one.example");

    keys(&mut app, ".");
    assert_eq!(request_line(&app), ".GET https://one.example");
    ctrl(&mut app, 'z');
    assert_eq!(request_line(&app), "GET https://one.example");
    assert!(!dirty(&app));
}

#[tokio::test(flavor = "multi_thread")]
async fn standard_newline_and_deletes_in_a_block_are_undoable() {
    let (mut app, _d, _v) = app_on_note(EditorMode::Standard).await;
    let idx = cursor_on_request_line(&mut app);
    let before = raw(&app);

    press(&mut app, KeyCode::Delete, KeyModifiers::NONE);
    assert_eq!(request_line(&app), "ET https://one.example");
    ctrl(&mut app, 'z');
    assert_eq!(raw(&app), before);

    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert_ne!(raw(&app), before);
    press(&mut app, KeyCode::Backspace, KeyModifiers::NONE);
    ctrl(&mut app, 'z');
    ctrl(&mut app, 'z');
    assert_eq!(raw(&app), before);
    assert!(app.document().unwrap().block_at(idx).is_some());
    assert!(!dirty(&app));
}

#[tokio::test(flavor = "multi_thread")]
async fn standard_paste_in_a_block_undoes_and_redoes() {
    let (mut app, _d, _v) = app_on_note(EditorMode::Standard).await;
    cursor_on_request_line(&mut app);
    crate::input::apply::standard_sel::insert_text_at_caret(&mut app, "zz");
    assert_eq!(request_line(&app), "zzGET https://one.example");
    ctrl(&mut app, 'z');
    assert_eq!(request_line(&app), "GET https://one.example");
    assert!(!dirty(&app));
    ctrl(&mut app, 'y');
    assert_eq!(request_line(&app), "zzGET https://one.example");
    assert!(dirty(&app));
}

#[tokio::test(flavor = "multi_thread")]
async fn vim_insert_in_a_block_then_u_restores_and_ctrl_r_redoes() {
    let (mut app, _d, _v) = app_on_note(EditorMode::Vim).await;
    cursor_on_request_line(&mut app);
    keys(&mut app, "iab");
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    assert_eq!(request_line(&app), "abGET https://one.example");

    keys(&mut app, "u");
    assert_eq!(request_line(&app), "GET https://one.example");
    assert!(!dirty(&app));

    ctrl(&mut app, 'r');
    assert_eq!(request_line(&app), "abGET https://one.example");
    assert!(dirty(&app));
}

#[tokio::test(flavor = "multi_thread")]
async fn vim_x_in_a_block_then_u_restores() {
    let (mut app, _d, _v) = app_on_note(EditorMode::Vim).await;
    cursor_on_request_line(&mut app);
    keys(&mut app, "x");
    assert_eq!(request_line(&app), "ET https://one.example");
    keys(&mut app, "u");
    assert_eq!(request_line(&app), "GET https://one.example");
    assert!(!dirty(&app));
}

#[tokio::test(flavor = "multi_thread")]
async fn vim_undo_of_a_block_edit_from_prose_keeps_the_block() {
    let (mut app, _d, _v) = app_on_note(EditorMode::Vim).await;
    let idx = cursor_on_request_line(&mut app);
    keys(&mut app, "x");
    cursor_in_prose(&mut app);
    keys(&mut app, "u");
    let doc = app.document().unwrap();
    assert!(
        doc.block_at(idx).is_some(),
        "the history never stores the block as prose"
    );
    assert_eq!(request_line(&app), "GET https://one.example");
    assert!(matches!(
        app.document().unwrap().cursor(),
        Cursor::InBlock { segment_idx, .. } if segment_idx == idx
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn vim_prose_edit_undone_inside_a_block_restores_the_prose() {
    let (mut app, _d, _v) = app_on_note(EditorMode::Vim).await;
    let loaded = app.document().unwrap().to_markdown();
    cursor_in_prose(&mut app);
    keys(&mut app, "x");
    assert_ne!(app.document().unwrap().to_markdown(), loaded);
    cursor_on_request_line(&mut app);
    keys(&mut app, "u");
    assert_eq!(app.document().unwrap().to_markdown(), loaded);
    assert!(!dirty(&app));
    // The redo entry was taken with the cursor in the block: it must
    // hold the block form too.
    cursor_in_prose(&mut app);
    ctrl(&mut app, 'r');
    assert!(app.document().unwrap().block_at(block_idx(&app)).is_some());
    assert!(dirty(&app));
}

#[tokio::test(flavor = "multi_thread")]
async fn type_then_undo_is_clean_and_go_opens_blocks() {
    let (mut app, _d, _v) = app_on_note(EditorMode::Vim).await;
    cursor_in_prose(&mut app);
    keys(&mut app, "i:");
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    assert!(dirty(&app));
    keys(&mut app, "u");
    assert!(!dirty(&app), "back on the content from disk");

    cursor_on_request_line(&mut app);
    keys(&mut app, "go");
    assert_eq!(app.view(), AppView::Blocks, "{:?}", app.status_message);
}

#[tokio::test(flavor = "multi_thread")]
async fn standard_type_undo_redo_tracks_dirty() {
    let (mut app, _d, _v) = app_on_note(EditorMode::Standard).await;
    cursor_in_prose(&mut app);
    keys(&mut app, ":");
    assert!(dirty(&app));
    ctrl(&mut app, 'z');
    assert!(!dirty(&app));
    ctrl(&mut app, 'y');
    assert!(dirty(&app), "redo moves away from the saved revision");
    ctrl(&mut app, 'z');
    assert!(!dirty(&app));
}

#[tokio::test(flavor = "multi_thread")]
async fn save_then_type_and_undo_is_clean_and_undo_past_save_is_dirty() {
    let (mut app, _d, vault) = app_on_note(EditorMode::Standard).await;
    cursor_in_prose(&mut app);
    keys(&mut app, "a");
    ctrl(&mut app, 's');
    assert!(!dirty(&app), "Ctrl+S clears dirty");
    let on_disk = std::fs::read_to_string(vault.path().join("api.md")).unwrap();
    assert!(on_disk.starts_with("a# api"));

    keys(&mut app, " b");
    assert!(dirty(&app));
    ctrl(&mut app, 'z');
    assert!(!dirty(&app), "undo back to the saved revision");
    ctrl(&mut app, 'z');
    assert!(dirty(&app), "the pre-save revision differs from disk");
}

/// Undo and the byte-faithful save meet here: typing in a block, then
/// undoing it in either profile, leaves the note exactly as it was on
/// disk — blank lines around the block and the final newline included —
/// and clean.
#[tokio::test(flavor = "multi_thread")]
async fn undoing_a_block_edit_gives_back_the_file_byte_for_byte() {
    for mode in [EditorMode::Standard, EditorMode::Vim] {
        let (mut app, _d, _v) = app_on_note(mode).await;
        cursor_on_request_line(&mut app);
        if mode == EditorMode::Vim {
            for c in "iXY".chars() {
                dispatch(
                    &mut app,
                    KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE),
                );
            }
            dispatch(&mut app, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
            dispatch(
                &mut app,
                KeyEvent::new(KeyCode::Char('u'), KeyModifiers::NONE),
            );
        } else {
            for c in "XY".chars() {
                dispatch(
                    &mut app,
                    KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE),
                );
            }
            dispatch(
                &mut app,
                KeyEvent::new(KeyCode::Char('z'), KeyModifiers::CONTROL),
            );
        }
        let doc = app.document().unwrap();
        assert_eq!(doc.to_markdown(), NOTE, "{mode:?}");
        assert!(!doc.is_dirty(), "{mode:?}");
    }
}
