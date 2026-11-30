use super::*;
use crate::buffer::block::{BlockId, ExecutionState};
use crate::ui::blocks::CardHints;
use serde_json::json;

fn db_block(result: Option<serde_json::Value>) -> BlockNode {
    BlockNode {
        id: BlockId(0),
        raw: ropey::Rope::from_str("```db-sqlite\nSELECT 1\n```"),
        block_type: "db-sqlite".into(),
        alias: None,
        display_mode: None,
        params: json!({"query": "SELECT 1"}),
        state: if result.is_some() {
            ExecutionState::Success
        } else {
            ExecutionState::Idle
        },
        cached_result: result,
        result_idx: 0,
    }
}

#[test]
fn db_summary_select_with_count_and_elapsed() {
    let b = db_block(Some(json!({
        "stats": {"elapsed_ms": 12},
        "results": [{"kind": "select", "rows": [{"a": 1}, {"a": 2}], "has_more": false}],
    })));
    let s = db_summary(&b).unwrap();
    assert!(s.contains("2 rows"));
    assert!(s.contains("12ms"));
}

#[test]
fn db_summary_select_has_more_appends_plus() {
    let b = db_block(Some(json!({
        "stats": {"elapsed_ms": 1},
        "results": [{"kind": "select", "rows": [{"a": 1}], "has_more": true}],
    })));
    let s = db_summary(&b).unwrap();
    assert!(s.contains("1+"));
}

#[test]
fn db_summary_mutation_format() {
    let b = db_block(Some(json!({
        "stats": {"elapsed_ms": 4},
        "results": [{"kind": "mutation", "rows_affected": 3}],
    })));
    let s = db_summary(&b).unwrap();
    assert!(s.contains("3 affected"));
}

#[test]
fn db_summary_error_includes_position_suffix() {
    let b = db_block(Some(json!({
        "stats": {"elapsed_ms": 1},
        "results": [{"kind": "error", "message": "bad sql", "line": 2, "column": 5}],
    })));
    let s = db_summary(&b).unwrap();
    assert!(s.contains("bad sql"));
    assert!(s.contains("at 2:5"));
}

#[test]
fn db_summary_multi_result_shows_the_active_statement() {
    let mut b = db_block(Some(json!({
        "stats": {"elapsed_ms": 1},
        "results": [
            {"kind": "select", "rows": [], "has_more": false},
            {"kind": "mutation", "rows_affected": 2},
        ],
    })));
    assert_eq!(db_summary(&b).unwrap(), "0 rows · 1ms · 1/2");
    b.result_idx = 1;
    assert_eq!(db_summary(&b).unwrap(), "2 affected · 1ms · 2/2");
}

#[test]
fn db_summary_returns_none_for_unknown_kind() {
    let b = db_block(Some(json!({
        "stats": {"elapsed_ms": 1},
        "results": [{"kind": "wat", "rows": []}],
    })));
    assert!(db_summary(&b).is_none());
}

#[test]
fn error_position_extracts_line_and_column() {
    let b = db_block(Some(json!({
        "results": [{"kind": "error", "line": 7, "column": 3}],
    })));
    assert_eq!(error_position(&b), Some((7, 3)));
}

#[test]
fn error_position_defaults_column_when_missing() {
    let b = db_block(Some(json!({
        "results": [{"kind": "error", "line": 4}],
    })));
    assert_eq!(error_position(&b), Some((4, 1)));
}

#[test]
fn error_position_returns_none_for_select_result() {
    let b = db_block(Some(json!({
        "results": [{"kind": "select", "rows": []}],
    })));
    assert!(error_position(&b).is_none());
}

#[test]
fn clamp_viewport_no_scroll_when_total_fits_window() {
    assert_eq!(clamp_result_viewport(0, 10, 4, 5), 0);
}

#[test]
fn clamp_viewport_scrolls_down_to_keep_cursor_visible() {
    assert_eq!(clamp_result_viewport(0, 10, 25, 80), 18);
}

#[test]
fn clamp_viewport_scrolls_up_to_keep_cursor_visible() {
    assert_eq!(clamp_result_viewport(20, 10, 5, 80), 3);
}

#[test]
fn clamp_viewport_zero_returns_zero() {
    assert_eq!(clamp_result_viewport(7, 0, 50, 100), 0);
}

#[test]
fn build_result_table_none_without_cache() {
    let b = db_block(None);
    assert!(build_result_table(&b, None, None, MAX_VISIBLE_ROWS).is_none());
}

#[test]
fn build_result_table_none_for_mutation_kind() {
    let b = db_block(Some(json!({
        "stats": {"elapsed_ms": 1},
        "results": [{"kind": "mutation", "rows_affected": 3}],
    })));
    assert!(build_result_table(&b, None, None, MAX_VISIBLE_ROWS).is_none());
}

#[test]
fn build_result_table_some_for_select_with_columns() {
    let b = db_block(Some(json!({
        "stats": {"elapsed_ms": 1},
        "results": [{
            "kind": "select",
            "columns": [{"name": "id", "type": "int"}],
            "rows": [{"id": 1}, {"id": 2}],
            "has_more": false,
        }],
    })));
    let (_, sel) = build_result_table(&b, Some(1), None, MAX_VISIBLE_ROWS).unwrap();
    assert_eq!(sel, Some(1));
}

fn select_block_with_rows(n: usize) -> BlockNode {
    let rows: Vec<serde_json::Value> = (0..n).map(|i| json!({"id": i})).collect();
    db_block(Some(json!({
        "stats": {"elapsed_ms": 1},
        "results": [{
            "kind": "select",
            "columns": [{"name": "id", "type": "int"}],
            "rows": rows,
            "has_more": false,
        }],
    })))
}

#[test]
fn build_result_table_persistent_viewport_slides() {
    let b = select_block_with_rows(30);
    let mut vt: u16 = 0;
    build_result_table(&b, Some(15), Some(&mut vt), MAX_VISIBLE_ROWS);
    assert_eq!(vt, 8);
}

#[test]
fn build_result_table_fills_a_taller_window() {
    // A 25-row budget shows all 25 rows of a 30-row result at
    // once (the old fixed cap would clip at 10).
    let b = select_block_with_rows(30);
    let mut vt: u16 = 0;
    let (table, _) = build_result_table(&b, Some(0), Some(&mut vt), 25).unwrap();
    // Window did not need to slide for the first row.
    assert_eq!(vt, 0);
    // Visible slice covers max_rows: cursor at the end forces the
    // window to start at total - max_rows.
    build_result_table(&b, Some(29), Some(&mut vt), 25).unwrap();
    assert_eq!(vt as usize, 30 - 25);
    drop(table);
}

#[test]
fn build_result_table_zero_budget_still_shows_one_row() {
    let b = select_block_with_rows(5);
    let mut vt: u16 = 0;
    assert!(build_result_table(&b, Some(0), Some(&mut vt), 0).is_some());
}

#[test]
fn clamp_viewport_adapts_to_a_larger_window() {
    // viewport 25, cursor at the last of 80 rows → window pinned
    // to the tail (80 - 25 = 55).
    assert_eq!(clamp_result_viewport(0, 25, 79, 80), 55);
    // Everything fits → no scroll.
    assert_eq!(clamp_result_viewport(3, 25, 10, 20), 0);
}

#[test]
fn db_result_table_height_zero_when_no_cache() {
    let b = db_block(None);
    assert_eq!(db_result_table_height(&b), 0);
}

#[test]
fn db_result_table_height_for_select_with_rows() {
    let b = db_block(Some(json!({
        "results": [{
            "kind": "select",
            "columns": [{"name": "id", "type": "int"}],
            "rows": [{"id": 1}, {"id": 2}, {"id": 3}],
            "has_more": false,
        }],
    })));
    // header (1) + 3 rows + tab bar + separator = 6
    assert_eq!(db_result_table_height(&b), 6);
}

#[test]
fn db_result_table_height_caps_at_viewport_for_huge_result() {
    let rows: Vec<serde_json::Value> = (0..40).map(|i| json!({"id": i})).collect();
    let b = db_block(Some(json!({
        "results": [{
            "kind": "select",
            "columns": [{"name": "id", "type": "int"}],
            "rows": rows,
            "has_more": false,
        }],
    })));
    assert_eq!(
        db_result_table_height(&b),
        (1 + MAX_VISIBLE_ROWS + 2) as u16
    );
}

#[test]
fn db_result_table_height_error_kind_gets_fixed_panel() {
    let b = db_block(Some(json!({
        "results": [{"kind": "error", "message": "x"}],
    })));
    // ERROR_PANEL_ROWS (6) + 2 chrome rows = 8
    assert_eq!(db_result_table_height(&b), 8);
}

#[test]
fn is_numeric_type_matches_common_sql_types() {
    for t in &[
        "int", "INTEGER", "bigint", "float", "real", "decimal", "numeric", "money", "int4",
        "FLOAT8",
    ] {
        assert!(is_numeric_type(t), "expected {t} numeric");
    }
    assert!(!is_numeric_type("text"));
    assert!(!is_numeric_type("varchar"));
}

#[test]
fn truncate_with_ellipsis_passes_short_strings_through() {
    assert_eq!(truncate_with_ellipsis("abc", 5), "abc");
    assert_eq!(truncate_with_ellipsis("abc", 3), "abc");
}

#[test]
fn truncate_with_ellipsis_drops_with_ellipsis_when_over_width() {
    let r = truncate_with_ellipsis("abcdef", 4);
    assert_eq!(r.chars().count(), 4);
    assert!(r.ends_with('…'));
}

#[test]
fn truncate_with_ellipsis_zero_width_yields_empty() {
    assert_eq!(truncate_with_ellipsis("abc", 0), "");
}

#[test]
fn format_cell_translates_each_json_kind() {
    use serde_json::json;
    assert_eq!(format_cell(&json!(null)), "(null)");
    assert_eq!(format_cell(&json!(true)), "true");
    assert_eq!(format_cell(&json!(42)), "42");
    assert_eq!(format_cell(&json!("hi")), "hi");
    assert_eq!(format_cell(&json!([1, 2])), "[…]");
    assert_eq!(format_cell(&json!({"k": 1})), "{…}");
}

// ---- render_db_inner panel -----------------------------------------

fn view(tab: crate::app::ResultPanelTab, selected: bool, hints: &CardHints) -> CardView<'_> {
    CardView {
        selected,
        focused: selected,
        selected_row: Some(0),
        result_tab: tab,
        body_left: 0,
        marks: None,
        hints,
    }
}

fn paint_buffer(
    b: &BlockNode,
    tab: crate::app::ResultPanelTab,
    selected: bool,
) -> ratatui::buffer::Buffer {
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;
    let backend = TestBackend::new(60, 24);
    let mut terminal = Terminal::new(backend).unwrap();
    let hints = CardHints::default();
    let mut vt: u16 = 0;
    terminal
        .draw(|f| {
            render_db_inner(
                f,
                ratatui::layout::Rect::new(0, 0, 60, 24),
                b,
                &view(tab, selected, &hints),
                Some(&mut vt),
            );
        })
        .unwrap();
    terminal.backend().buffer().clone()
}

fn paint_inner(b: &BlockNode, tab: crate::app::ResultPanelTab, selected: bool) -> String {
    let buf = paint_buffer(b, tab, selected);
    (0..24u16)
        .flat_map(|y| (0..60u16).map(move |x| (x, y)))
        .map(|(x, y)| buf.cell((x, y)).unwrap().symbol().to_string())
        .collect()
}

#[test]
fn render_db_inner_paints_table_panel_with_tab_bar() {
    let b = select_block_with_rows(5);
    let text = paint_inner(&b, crate::app::ResultPanelTab::Result, true);
    assert!(text.contains("id"), "column header visible: {text:?}");
    assert!(text.contains("Result"), "tab bar visible");
}

#[test]
fn render_db_inner_renders_every_result_tab() {
    let b = select_block_with_rows(3);
    for tab in [
        crate::app::ResultPanelTab::Messages,
        crate::app::ResultPanelTab::Plan,
        crate::app::ResultPanelTab::Stats,
        // DB has no Raw — must fall back to Stats, not panic.
        crate::app::ResultPanelTab::Raw,
    ] {
        let _ = paint_inner(&b, tab, true);
    }
}

#[test]
fn render_db_inner_multi_statement_paints_subtabs() {
    let b = db_block(Some(json!({
        "stats": {"elapsed_ms": 1},
        "results": [
            {
                "kind": "select",
                "columns": [{"name": "id", "type": "int"}],
                "rows": [{"id": 1}],
                "has_more": false,
            },
            {"kind": "mutation", "rows_affected": 2},
        ],
    })));
    let text = paint_inner(&b, crate::app::ResultPanelTab::Result, true);
    assert!(text.contains("id"), "first statement table painted");
}

#[test]
fn render_db_inner_highlights_the_error_line() {
    let mut b = db_block(Some(json!({
        "stats": {"elapsed_ms": 1},
        "results": [{"kind": "error", "message": "boom", "line": 1, "column": 2}],
    })));
    b.state = ExecutionState::Error("boom".into());
    let buf = paint_buffer(&b, crate::app::ResultPanelTab::Result, true);
    let row0: String = (0..8).map(|x| buf[(x, 0)].symbol()).collect();
    assert_eq!(row0, "SELECT 1", "the raw SQL is the first row");
    assert_eq!(buf[(0, 0)].bg, crate::ui::palette::error_line_bg());
}

#[test]
fn the_sql_paints_as_typed_in_both_cursor_states() {
    let mut b = db_block(None);
    b.raw = ropey::Rope::from_str("```db-sqlite alias=q\nSELECT *\n  FROM t\n```");
    b.params = json!({"query": "SELECT * FROM t"});
    for selected in [false, true] {
        let buf = paint_buffer(&b, crate::app::ResultPanelTab::Result, selected);
        let row = |y| (0..10).map(|x| buf[(x, y)].symbol()).collect::<String>();
        assert_eq!(row(0).trim_end(), "SELECT *");
        assert_eq!(row(1).trim_end(), "  FROM t");
        let closer = if selected { "```" } else { "" };
        assert_eq!(row(2).trim_end(), closer, "selected={selected}");
    }
}

#[test]
fn render_db_inner_zero_area_is_a_noop() {
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;
    let b = select_block_with_rows(2);
    let backend = TestBackend::new(10, 4);
    let mut terminal = Terminal::new(backend).unwrap();
    let hints = CardHints::default();
    terminal
        .draw(|f| {
            render_db_inner(
                f,
                ratatui::layout::Rect::new(0, 0, 0, 0),
                &b,
                &view(crate::app::ResultPanelTab::Result, false, &hints),
                None,
            );
        })
        .unwrap();
}

#[test]
fn the_header_lists_column_names_without_types() {
    use ratatui::{backend::TestBackend, Terminal};
    let b = db_block(Some(json!({
        "stats": {"elapsed_ms": 1},
        "results": [{
            "kind": "select",
            "columns": [
                {"name": "name", "type": "TEXT"},
                {"name": "n", "type": ""}
            ],
            "rows": [{"name": "a long enough value", "n": 1}],
            "has_more": false,
        }],
    })));
    let (table, _) = build_result_table(&b, None, None, MAX_VISIBLE_ROWS).unwrap();
    let mut terminal = Terminal::new(TestBackend::new(60, 3)).unwrap();
    terminal
        .draw(|f| f.render_widget(table, ratatui::layout::Rect::new(0, 0, 60, 3)))
        .unwrap();
    let buf = terminal.backend().buffer().clone();
    let header: String = (0..60).map(|x| buf[(x, 0)].symbol().to_string()).collect();
    assert!(header.contains("name"), "{header}");
    assert!(!header.contains("TEXT"), "no type labels: {header}");
    assert_eq!(buf[(0, 0)].fg, crate::ui::palette::foreground());
}
