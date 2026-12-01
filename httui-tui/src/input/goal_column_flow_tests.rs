//! Up/Down keep the caret's column through real keys: clamped on a
//! short line, restored on the next long one, and re-anchored by any
//! horizontal move or edit. Covers prose and block bodies in both
//! profiles.

use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use httui_core::db::init_db;
use tempfile::TempDir;

use crate::app::App;
use crate::buffer::block::{raw_section_at, RawSection};
use crate::buffer::{Cursor, Segment};
use crate::config::{Config, EditorMode};
use crate::input::scope::dispatch;
use crate::vault::ResolvedVault;

const PROSE: &str = "abcdefghij\nab\nabcdefghij\n";

const BLOCK: &str = "intro line here\n\n```http alias=a\nGET https://example.test/users\nAccept: x\nAuthorization: Bearer token123\n```\n\ntail\n";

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

fn press(app: &mut App, code: KeyCode) {
    dispatch(app, KeyEvent::new(code, KeyModifiers::NONE));
}

fn keys(app: &mut App, text: &str) {
    for c in text.chars() {
        press(app, KeyCode::Char(c));
    }
}

fn block_idx(app: &App) -> usize {
    app.document()
        .unwrap()
        .segments()
        .iter()
        .position(Segment::is_block)
        .unwrap()
}

/// `(line, col)` of the cursor inside the rope it lives in — the prose
/// run, or the block's raw text (header = line 0).
fn line_col(app: &App) -> (usize, usize) {
    let doc = app.document().unwrap();
    let (rope, offset) = match doc.cursor() {
        Cursor::InProse {
            segment_idx,
            offset,
        } => match &doc.segments()[segment_idx] {
            Segment::Prose(r) => (r.clone(), offset),
            _ => unreachable!(),
        },
        Cursor::InBlock {
            segment_idx,
            offset,
        } => (doc.block_at(segment_idx).unwrap().raw.clone(), offset),
        Cursor::InBlockResult { .. } => panic!("cursor on a result row"),
    };
    let line = rope.char_to_line(offset);
    (line, offset - rope.line_to_char(line))
}

fn in_body(app: &App) -> bool {
    let doc = app.document().unwrap();
    match doc.cursor() {
        Cursor::InBlock {
            segment_idx,
            offset,
        } => matches!(
            raw_section_at(&doc.block_at(segment_idx).unwrap().raw, offset),
            RawSection::Body { .. }
        ),
        _ => false,
    }
}

fn park_prose(app: &mut App, offset: usize) {
    app.document_mut().unwrap().set_cursor(Cursor::InProse {
        segment_idx: 0,
        offset,
    });
}

/// Park the cursor on raw line `line`, column `col` of the block.
fn park_block(app: &mut App, line: usize, col: usize) {
    let idx = block_idx(app);
    let doc = app.document_mut().unwrap();
    let offset = doc.block_at(idx).unwrap().raw.line_to_char(line) + col;
    doc.set_cursor(Cursor::InBlock {
        segment_idx: idx,
        offset,
    });
}

#[tokio::test(flavor = "multi_thread")]
async fn standard_arrows_keep_the_column_across_a_short_line() {
    let (mut app, _d, _v) = app_on(PROSE, EditorMode::Standard).await;
    park_prose(&mut app, 8);
    press(&mut app, KeyCode::Down);
    assert_eq!(line_col(&app), (1, 2), "clamped to the short line");
    press(&mut app, KeyCode::Down);
    assert_eq!(line_col(&app), (2, 8), "goal restored");
    press(&mut app, KeyCode::Up);
    press(&mut app, KeyCode::Up);
    assert_eq!(line_col(&app), (0, 8));
}

#[tokio::test(flavor = "multi_thread")]
async fn shift_arrows_keep_the_column_too() {
    let (mut app, _d, _v) = app_on(PROSE, EditorMode::Standard).await;
    park_prose(&mut app, 8);
    for _ in 0..2 {
        dispatch(&mut app, KeyEvent::new(KeyCode::Down, KeyModifiers::SHIFT));
    }
    assert_eq!(line_col(&app), (2, 8));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_horizontal_move_re_anchors_the_column() {
    let (mut app, _d, _v) = app_on(PROSE, EditorMode::Standard).await;
    park_prose(&mut app, 8);
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Left);
    press(&mut app, KeyCode::Right);
    assert_eq!(line_col(&app), (1, 2));
    press(&mut app, KeyCode::Down);
    assert_eq!(line_col(&app), (2, 2), "the round trip left the caret at 2");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_edit_re_anchors_the_column() {
    let (mut app, _d, _v) = app_on(PROSE, EditorMode::Standard).await;
    park_prose(&mut app, 8);
    press(&mut app, KeyCode::Down);
    keys(&mut app, "x");
    press(&mut app, KeyCode::Backspace);
    assert_eq!(line_col(&app), (1, 2));
    press(&mut app, KeyCode::Down);
    assert_eq!(line_col(&app), (2, 2));

    press(&mut app, KeyCode::Up);
    keys(&mut app, "x");
    press(&mut app, KeyCode::Down);
    assert_eq!(line_col(&app), (2, 3), "typed past the old column");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_last_line_does_not_slide_the_caret_to_the_goal() {
    let (mut app, _d, _v) = app_on("abcdefghij\nab", EditorMode::Standard).await;
    park_prose(&mut app, 8);
    press(&mut app, KeyCode::Down);
    let bottom = line_col(&app);
    press(&mut app, KeyCode::Down);
    assert_eq!(line_col(&app), bottom);
}

#[tokio::test(flavor = "multi_thread")]
async fn vim_j_and_k_keep_the_column() {
    let (mut app, _d, _v) = app_on(PROSE, EditorMode::Vim).await;
    park_prose(&mut app, 8);
    keys(&mut app, "j");
    assert_eq!(line_col(&app), (1, 1), "normal mode rests on the last char");
    keys(&mut app, "j");
    assert_eq!(line_col(&app), (2, 8));
    keys(&mut app, "kk");
    assert_eq!(line_col(&app), (0, 8));
    keys(&mut app, "2j");
    assert_eq!(
        line_col(&app),
        (2, 8),
        "a count walks every step on the goal"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn vim_insert_arrows_keep_the_column() {
    let (mut app, _d, _v) = app_on(PROSE, EditorMode::Vim).await;
    park_prose(&mut app, 8);
    keys(&mut app, "i");
    press(&mut app, KeyCode::Down);
    assert_eq!(line_col(&app), (1, 2));
    press(&mut app, KeyCode::Down);
    assert_eq!(line_col(&app), (2, 8));
}

#[tokio::test(flavor = "multi_thread")]
async fn block_body_lines_keep_the_column_through_the_closer() {
    let (mut app, _d, _v) = app_on(BLOCK, EditorMode::Standard).await;
    park_block(&mut app, 1, 20);
    press(&mut app, KeyCode::Down);
    assert_eq!(line_col(&app), (2, 9), "`Accept: x` is nine chars");
    press(&mut app, KeyCode::Down);
    assert_eq!(line_col(&app), (3, 20));
    press(&mut app, KeyCode::Down);
    assert_eq!(line_col(&app), (4, 3), "closer fence");
    press(&mut app, KeyCode::Up);
    assert_eq!(line_col(&app), (3, 20));
}

#[tokio::test(flavor = "multi_thread")]
async fn entering_a_block_from_prose_carries_the_column_into_the_body() {
    let (mut app, _d, _v) = app_on(BLOCK, EditorMode::Vim).await;
    park_prose(&mut app, 12);
    for _ in 0..8 {
        if in_body(&app) {
            break;
        }
        keys(&mut app, "j");
    }
    assert!(in_body(&app));
    assert_eq!(line_col(&app), (1, 12));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_column_survives_a_trip_through_the_result_panel() {
    let note = "```db-postgres alias=q\nSELECT id, email FROM users\n```\n";
    let (mut app, _d, _v) = app_on(note, EditorMode::Standard).await;
    let idx = block_idx(&app);
    app.document_mut()
        .unwrap()
        .block_at_mut(idx)
        .unwrap()
        .cached_result = Some(serde_json::json!({
        "results": [{"kind": "select", "columns": ["id"], "rows": [[1], [2]]}]
    }));
    park_block(&mut app, 1, 17);
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Down);
    assert!(matches!(
        app.document().unwrap().cursor(),
        Cursor::InBlockResult { row: 0, .. }
    ));
    press(&mut app, KeyCode::Up);
    press(&mut app, KeyCode::Up);
    assert_eq!(line_col(&app), (1, 17));
}

#[tokio::test(flavor = "multi_thread")]
async fn wide_chars_keep_the_screen_column() {
    let (mut app, _d, _v) = app_on("日本語テキスト\nabcdefghij\n", EditorMode::Standard).await;
    park_prose(&mut app, 2);
    press(&mut app, KeyCode::Down);
    assert_eq!(line_col(&app), (1, 4), "two wide chars are four cells");
    press(&mut app, KeyCode::Left);
    press(&mut app, KeyCode::Up);
    assert_eq!(line_col(&app), (0, 1), "cell 3 is the second half of 本");
}
