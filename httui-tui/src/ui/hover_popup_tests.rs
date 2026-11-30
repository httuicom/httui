use ratatui::{backend::TestBackend, Terminal};
use tempfile::TempDir;

use super::*;
use crate::config::Config;
use crate::vault::ResolvedVault;

fn popup(markdown: &str) -> HoverPopup {
    HoverPopup {
        markdown: markdown.into(),
        segment_idx: 0,
    }
}

fn paint(
    size: (u16, u16),
    p: &HoverPopup,
    caret: Option<(u16, u16)>,
    anchor: Option<BlockAnchor>,
) -> Vec<String> {
    let (w, h) = size;
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    terminal
        .draw(|f| render(f, Rect::new(0, 0, w, h), p, caret, anchor))
        .unwrap();
    let buf = terminal.backend().buffer().clone();
    (0..h)
        .map(|y| (0..w).map(|x| buf[(x, y)].symbol()).collect())
        .collect()
}

fn top_border(rows: &[String]) -> (usize, usize) {
    rows.iter()
        .enumerate()
        .find_map(|(y, r)| r.find('╭').map(|x| (r[..x].chars().count(), y)))
        .expect("a popup on screen")
}

#[test]
fn opens_one_row_under_the_caret_and_fits_short_content() {
    let rows = paint((60, 20), &popup("**name** — `string`"), Some((5, 3)), None);
    assert_eq!(top_border(&rows), (5, 4));
    assert!(rows[4].contains(" hover "), "{}", rows[4]);
    assert!(rows[5].contains("name — string"), "{}", rows[5]);
    let width = rows[4].chars().filter(|c| *c != ' ').count();
    assert!(width <= usize::from(MIN_WIDTH), "{}", rows[4]);
}

#[test]
fn flips_above_the_caret_near_the_bottom() {
    let rows = paint((60, 12), &popup("one\n\ntwo"), Some((2, 10)), None);
    let (_, y) = top_border(&rows);
    assert_eq!(y, 10 - 5, "a 5-row popup ends right above the caret");
    assert!(rows[10].contains("╰") || rows[9].contains("╰"));
}

#[test]
fn without_a_caret_it_sits_by_the_block() {
    let anchor = BlockAnchor {
        screen_top: 10,
        height: 3,
    };
    let rows = paint((60, 20), &popup("text"), None, Some(anchor));
    assert_eq!(top_border(&rows), (2, 7), "above the block");
}

#[test]
fn long_hovers_are_cut_with_an_ellipsis_and_wrap_to_the_width() {
    let md = (0..30)
        .map(|i| format!("- item {i}"))
        .collect::<Vec<_>>()
        .join("\n");
    let rows = paint((100, 40), &popup(&md), Some((0, 0)), None);
    assert!(rows.iter().any(|r| r.contains("• item 12")));
    assert!(!rows.iter().any(|r| r.contains("item 13")));
    assert!(rows.iter().any(|r| r.contains("│…")));

    // 62 columns inside the widest popup hold 12 five-cell words: 59.
    let long = "word ".repeat(40);
    let rows = paint((100, 40), &popup(&long), Some((0, 0)), None);
    let (x, y) = top_border(&rows);
    let right = rows[y].rfind('╮').map(|b| rows[y][..b].chars().count());
    assert_eq!(right.unwrap() - x + 1, 59 + 2);
    assert!(rows[y + 1].contains(&"word ".repeat(11)));
}

#[test]
fn a_too_small_area_paints_nothing() {
    let rows = paint((20, 10), &popup("x"), Some((0, 0)), None);
    assert!(rows.iter().all(|r| r.trim().is_empty()));
    let rows = paint((60, 2), &popup("x"), Some((0, 0)), None);
    assert!(rows.iter().all(|r| r.trim().is_empty()));
}

const NOTE: &str = "intro 🎉 line\n\n```http alias=a\nGET https://x.test/{{a}}\n```\n";

async fn app_on_note() -> (App, TempDir, TempDir) {
    let data = TempDir::new().unwrap();
    let vault = TempDir::new().unwrap();
    std::fs::write(vault.path().join("a.md"), NOTE).unwrap();
    let pool = httui_core::db::init_db(data.path()).await.unwrap();
    let resolved = ResolvedVault {
        vault: vault.path().to_path_buf(),
    };
    (App::new(Config::default(), resolved, pool), data, vault)
}

fn set_cursor(app: &mut App, cursor: Cursor) {
    app.tabs.active_document_mut().unwrap().set_cursor(cursor);
}

fn block_seg(app: &App) -> usize {
    app.document()
        .unwrap()
        .segments()
        .iter()
        .position(Segment::is_block)
        .unwrap()
}

fn block_top(app: &App, area: Rect) -> u16 {
    let doc = app.document().unwrap();
    let seg = block_seg(app);
    let layouts = layout_document(doc, area.width);
    layouts
        .iter()
        .find(|l| l.segment_idx == seg)
        .unwrap()
        .y_start
}

#[tokio::test(flavor = "multi_thread")]
async fn the_caret_cell_follows_prose_columns_by_display_width() {
    let (mut app, _d, _v) = app_on_note().await;
    let area = Rect::new(3, 2, 60, 20);
    // After `intro 🎉 `: 6 chars + a two-cell emoji + a space.
    set_cursor(
        &mut app,
        Cursor::InProse {
            segment_idx: 0,
            offset: 8,
        },
    );
    assert_eq!(doc_caret_cell(&app, area), Some((3 + 9, 2)));
    app.active_pane_mut().unwrap().viewport_left = 20;
    assert_eq!(doc_caret_cell(&app, area), None, "panned out of view");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_caret_cell_inside_a_block_skips_the_card_chrome() {
    let (mut app, _d, _v) = app_on_note().await;
    let area = Rect::new(0, 1, 60, 20);
    let seg = block_seg(&app);
    let top = block_top(&app, area);
    let header = "```http alias=a\n".chars().count();
    set_cursor(
        &mut app,
        Cursor::InBlock {
            segment_idx: seg,
            offset: header + 4,
        },
    );
    assert_eq!(doc_caret_cell(&app, area), Some((1 + 4, 1 + top + 3)));
    set_cursor(
        &mut app,
        Cursor::InBlock {
            segment_idx: seg,
            offset: 2,
        },
    );
    assert_eq!(doc_caret_cell(&app, area), Some((1 + 2, 1 + top + 2)));
    set_cursor(
        &mut app,
        Cursor::InBlockResult {
            segment_idx: seg,
            row: 0,
        },
    );
    assert_eq!(doc_caret_cell(&app, area), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn no_caret_cell_once_scrolled_away_or_without_a_note() {
    let (mut app, _d, _v) = app_on_note().await;
    let area = Rect::new(0, 0, 60, 3);
    let seg = block_seg(&app);
    set_cursor(
        &mut app,
        Cursor::InBlock {
            segment_idx: seg,
            offset: 20,
        },
    );
    assert_eq!(doc_caret_cell(&app, area), None, "below the area");
    app.active_pane_mut().unwrap().viewport_top = 50;
    assert_eq!(doc_caret_cell(&app, area), None, "above the viewport");
    app.active_pane_mut().unwrap().document = None;
    assert_eq!(doc_caret_cell(&app, area), None);
}
