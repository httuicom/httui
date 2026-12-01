//! Where the completion popup lands: below the caret when the list
//! fits, above it when the caret sits low on screen — in a DOC block
//! card and in an open BLOCKS field.

use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use httui_core::db::init_db;
use ratatui::{backend::TestBackend, layout::Rect, Terminal};
use tempfile::TempDir;

use super::*;
use crate::app::{App, AppView, BlockIndex, BlockRef, BlocksWorkspace};
use crate::buffer::{Cursor, Segment};
use crate::config::{Config, EditorMode};
use crate::modal::Modal;
use crate::sql_completion::{CompletionItem, CompletionKind};
use crate::vault::ResolvedVault;

const LABELS: [&str; 6] = [
    "name_one",
    "name_two",
    "name_three",
    "name_four",
    "name_five",
    "name_six",
];

fn popup(segment_idx: usize) -> CompletionPopupState {
    CompletionPopupState {
        segment_idx,
        items: LABELS
            .iter()
            .map(|l| CompletionItem {
                label: (*l).into(),
                kind: CompletionKind::Column,
                detail: None,
            })
            .collect(),
        selected: 0,
        anchor_line: 0,
        anchor_offset: 7,
        prefix: "na".into(),
    }
}

async fn app_on(note: &str) -> (App, TempDir, TempDir) {
    let data = TempDir::new().unwrap();
    let vault = TempDir::new().unwrap();
    std::fs::write(vault.path().join("n.md"), note).unwrap();
    let pool = init_db(data.path()).await.unwrap();
    let resolved = ResolvedVault {
        vault: vault.path().to_path_buf(),
    };
    let mut app = App::new(Config::default(), resolved, pool);
    app.config.editor.mode = EditorMode::Standard;
    app.open_document(PathBuf::from("n.md"), true).unwrap();
    (app, data, vault)
}

fn screen(app: &mut App, w: u16, h: u16) -> Vec<String> {
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    terminal.draw(|f| crate::ui::render(f, app)).unwrap();
    let buf = terminal.backend().buffer().clone();
    (0..h)
        .map(|y| (0..w).map(|x| buf[(x, y)].symbol()).collect::<String>())
        .collect()
}

fn row_of(rows: &[String], needle: &str) -> usize {
    rows.iter()
        .position(|r| r.contains(needle))
        .unwrap_or_else(|| panic!("`{needle}` not on screen:\n{}", rows.join("\n")))
}

/// Every label is listed, and the popup — title row to bottom border —
/// ends above the caret row.
fn assert_full_popup_above(rows: &[String], caret_row: usize) {
    let title = row_of(rows, " complete · na ");
    let bottom = title + LABELS.len() + 1;
    assert!(
        bottom < caret_row,
        "popup rows {title}..={bottom} must end above the caret row {caret_row}:\n{}",
        rows.join("\n")
    );
    for label in LABELS {
        let row = row_of(rows, label);
        assert!(row > title && row < bottom, "{label} on row {row}");
    }
}

#[test]
fn a_caret_with_room_below_keeps_the_popup_below() {
    let area = Rect::new(0, 0, 60, 30);
    let anchor = Some(BlockAnchor {
        screen_top: 2,
        height: 5,
    });
    let rect = compute_popup_rect(area, &popup(0), anchor, None, None);
    assert_eq!((rect.y, rect.height), (6, 8), "caret row 5, six items");
}

#[test]
fn a_low_caret_opens_the_popup_above() {
    let area = Rect::new(0, 0, 60, 20);
    let anchor = Some(BlockAnchor {
        screen_top: 14,
        height: 5,
    });
    let rect = compute_popup_rect(area, &popup(0), anchor, None, None);
    assert_eq!(
        (rect.y, rect.height),
        (9, 8),
        "caret row 17, two rows below"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn doc_block_low_on_screen_lists_every_item_above_the_caret() {
    let prose: String = (0..10).map(|i| format!("prose line {i}\n")).collect();
    let note = format!("{prose}\n```db-postgres alias=q\nSELECT na FROM users\n```\n");
    let (mut app, _d, _v) = app_on(&note).await;
    let doc = app.document_mut().unwrap();
    let idx = doc.segments().iter().position(Segment::is_block).unwrap();
    let offset = doc.block_at(idx).unwrap().raw.line_to_char(1) + 9;
    doc.set_cursor(Cursor::InBlock {
        segment_idx: idx,
        offset,
    });
    app.modal = Some(Modal::CompletionPopup(popup(idx)));

    let rows = screen(&mut app, 60, 20);
    assert_full_popup_above(&rows, row_of(&rows, "SELECT na FROM users"));
}

#[tokio::test(flavor = "multi_thread")]
async fn blocks_field_low_on_screen_lists_every_item_above_the_caret() {
    let sql: String = (0..12).map(|i| format!("  , col_{i}\n")).collect();
    let note = format!("```db-postgres alias=q\nSELECT id\n{sql}WHERE na\n```\n");
    let (mut app, _d, _v) = app_on(&note).await;
    app.blocks_workspace = Some(BlocksWorkspace::new(BlockIndex::build(&app.vault_path)));
    let pane = app.active_pane_mut().unwrap();
    pane.view = AppView::Blocks;
    pane.block_selected = Some(BlockRef {
        file_idx: 0,
        block_idx: 0,
    });
    pane.block_region = 1;
    pane.block_row = 0;
    pane.block_col = 1;
    crate::input::scope::dispatch(&mut app, KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    let field = app.document_mut().unwrap();
    let Some(Segment::Prose(rope)) = field.segments().first() else {
        panic!("an open field edits a prose run")
    };
    let last_line = rope.line_to_char(13) + 8;
    field.set_cursor(Cursor::InProse {
        segment_idx: 0,
        offset: last_line,
    });
    app.modal = Some(Modal::CompletionPopup(popup(0)));

    // Wide enough for the query to sit beside the result, so it runs
    // the full pane height and the caret ends up near the bottom.
    let rows = screen(&mut app, 150, 20);
    assert_full_popup_above(&rows, row_of(&rows, "WHERE na"));
}
