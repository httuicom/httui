use super::*;
use crate::app::{BlockIndex, BlockRef, BlocksWorkspace, EditField};
use crate::buffer::Document;
use crate::pane::Pane;
use crate::ui::blocks_view::{BlocksRenderCtx, FocusedPane};
use ratatui::backend::{Backend, TestBackend};
use ratatui::buffer::Buffer;
use ratatui::style::Color;
use ratatui::Terminal;
use std::collections::HashMap;
use std::path::PathBuf;
use tempfile::TempDir;

const HTTP: &str = "# api\n\n```http alias=user\nGET http://127.0.0.1:18767/user.json\nAccept: application/json\n```\n";
const DB: &str = "# db\n\n```db-sqlite alias=q connection=local\nSELECT 1\n```\n";
const SHELL: &str = "# sh\n\n```shell alias=s cwd=/tmp\necho hi\n```\n";

struct Fixture {
    _dir: TempDir,
    vault: PathBuf,
    ws: BlocksWorkspace,
    note: &'static str,
}

fn fixture(note: &'static str) -> Fixture {
    let dir = TempDir::new().unwrap();
    std::fs::write(dir.path().join("n.md"), note).unwrap();
    let vault = dir.path().to_path_buf();
    let ws = BlocksWorkspace::new(BlockIndex::build(&vault));
    Fixture {
        _dir: dir,
        vault,
        ws,
        note,
    }
}

impl Fixture {
    fn pane(&self, region: usize) -> Pane {
        let mut pane = Pane::empty();
        pane.view = crate::app::AppView::Blocks;
        pane.block_selected = Some(BlockRef {
            file_idx: 0,
            block_idx: 0,
        });
        pane.block_region = region;
        pane
    }

    /// A pane whose document holds `result` as the block's last run.
    fn pane_with_result(&self, region: usize, result: serde_json::Value) -> Pane {
        let mut doc = Document::from_markdown(self.note).unwrap();
        let idx = doc.segments().iter().position(|s| s.is_block()).unwrap();
        let b = doc.block_at_mut(idx).unwrap();
        b.cached_result = Some(result);
        b.state = crate::buffer::block::ExecutionState::Success;
        let mut pane = self.pane(region);
        pane.document = Some(doc);
        pane.document_path = Some(self.vault.join("n.md"));
        pane
    }
}

struct Shot {
    buf: Buffer,
    cursor: Option<(u16, u16)>,
    popup: Option<(u16, u16)>,
    focused_pane: Option<FocusedPane>,
}

impl Shot {
    fn row(&self, y: u16) -> String {
        (0..self.buf.area.width)
            .map(|x| self.buf[(x, y)].symbol().to_string())
            .collect()
    }

    fn rows(&self) -> Vec<String> {
        (0..self.buf.area.height).map(|y| self.row(y)).collect()
    }

    fn find(&self, needle: &str) -> (u16, u16) {
        for y in 0..self.buf.area.height {
            let row = self.row(y);
            if let Some(byte) = row.find(needle) {
                return (row[..byte].chars().count() as u16, y);
            }
        }
        panic!("{needle:?} not painted:\n{}", self.rows().join("\n"));
    }

    fn cell(&self, needle: &str) -> &ratatui::buffer::Cell {
        let (x, y) = self.find(needle);
        &self.buf[(x, y)]
    }

    fn underlined_accent(&self, needle: &str) -> bool {
        let c = self.cell(needle);
        c.fg == crate::ui::palette::accent() && c.modifier.contains(Modifier::UNDERLINED)
    }

    /// Cells drawn underlined in the accent color.
    fn accent_underlines(&self) -> usize {
        self.buf
            .content()
            .iter()
            .filter(|c| {
                c.fg == crate::ui::palette::accent() && c.modifier.contains(Modifier::UNDERLINED)
            })
            .count()
    }
}

fn shoot(fx: &Fixture, pane: &Pane, focused: bool, w: u16, h: u16) -> Shot {
    shoot_with(fx, pane, focused, w, h, Default::default(), None)
}

fn shoot_with(
    fx: &Fixture,
    pane: &Pane,
    focused: bool,
    w: u16,
    h: u16,
    layout: crate::ui::blocks_view::RegionLayout,
    running: Option<&str>,
) -> Shot {
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    let names: HashMap<String, String> = HashMap::new();
    let result_tabs = HashMap::new();
    let mut viewport = HashMap::new();
    let mut popup = None;
    let mut focused_pane = None;
    let lsp = crate::lsp::LspHost::default();
    terminal
        .draw(|f| {
            let mut ctx = BlocksRenderCtx {
                vault: &fx.vault,
                workspace: Some(&fx.ws),
                connection_names: &names,
                result_tabs: &result_tabs,
                result_viewport_top: &mut viewport,
                visual_overlay: None,
                running: None,
                popup_cursor_cell: &mut popup,
                focused_pane: &mut focused_pane,
                layout,
                hints: Default::default(),
            };
            let paint = super::super::Paint {
                focused,
                visual_overlay: None,
                running,
                lsp: &lsp,
            };
            super::super::render_leaf(f, Rect::new(0, 0, w, h), pane, paint, &mut ctx);
        })
        .unwrap();
    let cursor = terminal
        .backend_mut()
        .get_cursor_position()
        .ok()
        .map(|p| (p.x, p.y));
    Shot {
        buf: terminal.backend().buffer().clone(),
        cursor,
        popup,
        focused_pane,
    }
}

fn result() -> serde_json::Value {
    serde_json::json!({
        "status": 200, "status_text": "OK",
        "headers": [{"key": "content-type", "value": "application/json"}],
        "body": "{\"id\": 7}", "elapsed_ms": 1, "size_bytes": 46
    })
}

#[test]
fn an_http_block_sits_in_the_doc_card() {
    let fx = fixture(HTTP);
    let shot = shoot(&fx, &fx.pane(1), true, 80, 24);
    let rows = shot.rows();
    assert!(
        rows[0].starts_with('╭') && rows[0].ends_with('╮'),
        "{}",
        rows[0]
    );
    assert!(rows[23].starts_with('╰') && rows[23].ends_with('╯'));
    assert_eq!(shot.buf[(0, 0)].fg, Color::Cyan, "focused card border");
    let header = &rows[1];
    for part in ["●", "HTTP", "user", "GET", "127.0.0.1:18767", " r run │"] {
        assert!(header.contains(part), "{part:?} in {header:?}");
    }
    let wide = shoot(&fx, &fx.pane(1), true, 120, 24);
    assert!(
        wide.row(1)
            .ends_with("r run  ·  gh history  ·  gx export  ·  gs settings │"),
        "the BLOCKS keys, longest that fits: {}",
        wide.row(1)
    );
    assert!(
        rows[2].starts_with("│ GET http://127.0.0.1:18767/user.json"),
        "{}",
        rows[2]
    );
    let (_, tabs) = shot.find("Params    Headers 1    Body");
    let rule = &rows[tabs as usize + 1];
    assert_eq!(
        rule,
        &format!("│{}│", "─".repeat(78)),
        "rule under the tab row"
    );
    assert!(
        rows[tabs as usize + 2].starts_with("│ [x] Accept"),
        "{rows:?}"
    );
    let (_, resp) = shot.find("Body    Headers    Cookies    Timing    Raw");
    assert!(rows[resp as usize + 1].contains("────"));
    let footer = &rows[22];
    assert!(
        footer.contains("connected") && footer.contains("/user.json"),
        "{footer}"
    );
    assert_eq!(
        shot.focused_pane,
        Some(FocusedPane::Blocks {
            header: Rect::new(1, 1, 78, 1)
        })
    );
}

#[test]
fn focus_is_only_the_accent_underlined_tab_with_no_background() {
    let fx = fixture(HTTP);
    let shot = shoot(&fx, &fx.pane(1), true, 80, 24);
    assert!(
        shot.underlined_accent("Headers 1"),
        "focused region's active tab"
    );
    let (x, y) = shot.find("Body    Headers    Cookies");
    let body = &shot.buf[(x, y)];
    assert!(
        body.modifier.contains(Modifier::BOLD),
        "active elsewhere: bold"
    );
    assert!(
        !body.modifier.contains(Modifier::UNDERLINED),
        "but not underlined"
    );
    assert_no_region_bg(&shot, 2..22);
}

/// The lifted panel the focused region used to sit on.
const OLD_REGION_BG: Color = Color::Rgb(34, 38, 52);

/// No cell sits on the old region panel, and every cell of `rows` (the
/// regions, between the header and footer chips) is on the card body.
fn assert_no_region_bg(shot: &Shot, rows: std::ops::Range<u16>) {
    assert!(shot.buf.content().iter().all(|c| c.bg != OLD_REGION_BG));
    for y in rows {
        for x in 0..shot.buf.area.width {
            let bg = shot.buf[(x, y)].bg;
            assert_eq!(bg, crate::ui::palette::block_body_bg(), "({x},{y})");
        }
    }
}

#[test]
fn the_focused_header_cell_is_underlined_and_anchors_popups() {
    let fx = fixture(HTTP);
    let mut pane = fx.pane(1);
    pane.block_row = 0;
    pane.block_col = 1;
    let shot = shoot(&fx, &pane, true, 80, 24);
    assert!(shot.underlined_accent("application/json"));
    assert_eq!(
        shot.popup,
        Some(shot.find("application/json")),
        "nav anchor"
    );
    pane.block_col = 0;
    let shot = shoot(&fx, &pane, true, 80, 24);
    assert!(shot.underlined_accent("Accept"));
    assert_eq!(shot.popup, Some(shot.find("Accept")));
}

#[test]
fn the_request_line_is_region_zero() {
    let fx = fixture(HTTP);
    let shot = shoot(&fx, &fx.pane(0), true, 80, 24);
    assert!(shot.underlined_accent("http://127.0.0.1"));
    assert_eq!(shot.popup, Some(shot.find("http://127.0.0.1")));
    let tabs = shot.find("Params    Headers 1");
    assert!(!shot.buf[tabs].modifier.contains(Modifier::UNDERLINED));
    assert_eq!(
        shot.accent_underlines(),
        "http://127.0.0.1:18767/user.json".len()
    );
}

#[test]
fn an_unfocused_pane_shows_no_focus() {
    let fx = fixture(HTTP);
    let shot = shoot(&fx, &fx.pane(1), false, 80, 24);
    assert_eq!(shot.accent_underlines(), 0);
    assert_ne!(shot.buf[(0, 0)].fg, Color::Cyan);
    assert_eq!(shot.popup, None);
    assert_eq!(shot.focused_pane, None);
}

#[test]
fn the_response_region_shows_the_run_and_the_footer_its_summary() {
    let fx = fixture(HTTP);
    let shot = shoot(&fx, &fx.pane_with_result(3, result()), true, 80, 24);
    assert!(shot.underlined_accent("Body    Headers 1    Cookies"));
    assert!(
        shot.rows().iter().any(|r| r.contains("\"id\"")),
        "body painted"
    );
    assert!(
        shot.row(22).contains("200 OK · 1ms · 46 B"),
        "{}",
        shot.row(22)
    );
    assert!(!shot
        .cell("Params    Headers 1")
        .modifier
        .contains(Modifier::UNDERLINED));
}

#[test]
fn a_running_block_names_its_run_on_the_output_tab_row() {
    let fx = fixture(HTTP);
    let layout = Default::default();
    let shot = shoot_with(
        &fx,
        &fx.pane(1),
        true,
        80,
        24,
        layout,
        Some("▶ HTTP · 0.4s"),
    );
    let (_, y) = shot.find("Cookies");
    assert!(
        shot.row(y).trim_end().ends_with("▶ HTTP · 0.4s │"),
        "{}",
        shot.row(y)
    );
    assert_eq!(shot.cell("▶ HTTP").fg, crate::ui::palette::amber());
}

#[test]
fn editing_the_url_places_the_caret_on_the_request_line() {
    let fx = fixture(HTTP);
    let mut pane = fx.pane(0);
    pane.block_edit = Some(Box::new(crate::app::RegionEdit::insert(
        EditField::HttpUrl,
        "http://x",
    )));
    let shot = shoot(&fx, &pane, true, 80, 24);
    let (x, y) = shot.find("GET http://x");
    assert_eq!(
        shot.cursor.map(|c| c.1),
        Some(y),
        "caret on the request line"
    );
    assert!(shot.cursor.unwrap().0 > x + 3, "past the method");
    assert_eq!(shot.popup, shot.cursor);
}

#[test]
fn editing_a_header_value_places_the_caret_in_its_cell() {
    let fx = fixture(HTTP);
    let mut pane = fx.pane(1);
    pane.block_col = 1;
    pane.block_edit = Some(Box::new(crate::app::RegionEdit::insert(
        EditField::HttpHeaderValue(0),
        "text/plain",
    )));
    let shot = shoot(&fx, &pane, true, 80, 24);
    let (x, y) = shot.find("text/plain");
    let (cx, cy) = shot.cursor.expect("caret");
    assert_eq!(cy, y);
    assert!(cx >= x && cx <= x + 10, "caret {cx} in the cell at {x}");
    assert_eq!(shot.popup, Some((cx, cy)));
}

#[test]
fn a_db_card_marks_its_connection_query_and_result_focus() {
    let fx = fixture(DB);
    let shot = shoot(&fx, &fx.pane(0), true, 80, 24);
    assert!(shot.row(1).contains("DB") && shot.row(1).contains("q"));
    assert!(shot.underlined_accent("local"), "connection in the header");
    let shot = shoot(&fx, &fx.pane(1), true, 80, 24);
    assert!(shot.underlined_accent("Query"));
    assert!(!shot.cell("local").modifier.contains(Modifier::UNDERLINED));
    assert!(shot.rows().iter().any(|r| r.contains("No result yet")));

    let rows = serde_json::json!({
        "results": [{"kind": "select", "columns": ["id"], "rows": [{"id": 1}, {"id": 2}]}],
        "stats": {"elapsed_ms": 3}
    });
    let shot = shoot(&fx, &fx.pane_with_result(2, rows), true, 80, 24);
    assert!(shot.underlined_accent("Result    Messages"));
    let selected = shot
        .buf
        .content()
        .iter()
        .filter(|c| c.bg == crate::ui::palette::selection_bg())
        .count();
    assert!(
        selected > 0,
        "the selected row keeps the DOC table highlight"
    );
    assert!(shot.row(22).contains("2 rows · 3ms"), "{}", shot.row(22));
}

#[test]
fn a_multi_statement_db_result_lists_its_statements() {
    let fx = fixture(DB);
    let rows = serde_json::json!({"results": [
        {"kind": "select", "columns": ["id"], "rows": [{"id": 1}]},
        {"kind": "mutation", "rows_affected": 2}
    ]});
    let shot = shoot(&fx, &fx.pane_with_result(2, rows), true, 80, 24);
    assert!(shot.rows().iter().any(|r| r.contains("Results (2)")));
    assert!(shot.rows().iter().any(|r| r.contains("1 SELECT")));
}

#[test]
fn a_shell_card_marks_its_cwd_command_and_output_focus() {
    let fx = fixture(SHELL);
    let shot = shoot(&fx, &fx.pane(0), true, 80, 24);
    assert!(shot.row(1).contains("SH"));
    assert!(shot.underlined_accent("/tmp"));
    let shot = shoot(&fx, &fx.pane(1), true, 80, 24);
    assert!(shot.underlined_accent("Command"));
    let ran = serde_json::json!({"stdout": "hi\n", "exit_code": 0, "duration_ms": 5});
    let shot = shoot(&fx, &fx.pane_with_result(2, ran), true, 80, 24);
    assert!(shot.underlined_accent("Output"));
    assert!(shot.row(22).contains("exit 0"), "{}", shot.row(22));
}

#[test]
fn a_wide_pane_puts_the_regions_side_by_side_under_one_rule_row() {
    let fx = fixture(HTTP);
    let shot = shoot(&fx, &fx.pane(1), true, 160, 24);
    let (_, req) = shot.find("Params");
    let (_, resp) = shot.find("Cookies");
    assert_eq!(req, resp);
    assert!(shot.row(req + 1).contains("─┼─"), "{}", shot.row(req + 1));
}

#[test]
fn narrow_and_short_panes_still_render_the_card() {
    let fx = fixture(HTTP);
    let shot = shoot(&fx, &fx.pane(1), true, 60, 16);
    let rows = shot.rows();
    assert!(rows[0].starts_with('╭') && rows[15].starts_with('╰'));
    assert!(rows[1].ends_with(" r run │"), "the short hint: {}", rows[1]);
    assert!(shot.rows().iter().any(|r| r.contains("Cookies")));
    for h in 1..12 {
        let shot = shoot(&fx, &fx.pane(1), true, 60, h);
        if h >= 2 {
            assert!(shot.row(0).starts_with('╭'), "h={h}");
        }
    }
    let short = shoot(&fx, &fx.pane(1), true, 60, 7);
    let rows = short.rows();
    assert!(
        rows[3].contains("Params") && rows[4].contains("Cookies"),
        "{rows:#?}"
    );
    assert!(rows[5].contains("connected"), "the footer stays");
    let shot = shoot(&fx, &fx.pane(1), true, 3, 3);
    assert_eq!(shot.row(1), "│ │");
}

#[test]
fn a_tab_strip_sits_above_the_card_without_backgrounds() {
    let fx = fixture(HTTP);
    let mut pane = fx.pane(1);
    let _ = pane.push_block_tab(crate::pane_tabs::BlockTab {
        block_selected: Some(BlockRef {
            file_idx: 0,
            block_idx: 0,
        }),
        ..crate::pane_tabs::BlockTab::empty()
    });
    let shot = shoot(&fx, &pane, true, 80, 24);
    assert!(shot.row(0).contains("user  │  GET user"), "{}", shot.row(0));
    assert!(shot.row(1).starts_with('╭'));
    assert_eq!(
        shot.cell("GET user").fg,
        crate::ui::palette::muted(),
        "inactive"
    );
    let (x, y) = shot.find("│  GET user");
    assert_eq!(
        shot.buf[(x + 3, y)].fg,
        crate::ui::blocks::http_panel::method_color("GET"),
        "active"
    );
    assert_eq!(shot.buf[(x + 7, y)].fg, crate::ui::palette::accent());
    assert_no_region_bg(&shot, 0..1);
    assert_no_region_bg(&shot, 3..22);
}

#[test]
fn rows_give_the_regions_room_before_the_usage_lines() {
    let inner = Rect::new(1, 1, 40, 20);
    let rows = card_rows(inner, true, 2);
    assert_eq!(rows.header, Rect::new(1, 1, 40, 1));
    assert_eq!(rows.line, Some(Rect::new(1, 2, 40, 1)));
    assert_eq!(rows.footer, Some(Rect::new(1, 20, 40, 1)));
    assert_eq!(rows.usage, Rect::new(1, 18, 40, 2));
    assert_eq!(rows.body, Rect::new(1, 3, 40, 15));
    let tight = card_rows(Rect::new(0, 0, 40, 9), false, 3);
    assert_eq!(tight.usage.height, 0, "dropped below the body minimum");
    assert_eq!(tight.body, Rect::new(0, 1, 40, 7));
    let two = card_rows(Rect::new(0, 0, 40, 2), true, 0);
    assert_eq!(
        (two.line, two.footer, two.body.height),
        (Some(Rect::new(0, 1, 40, 1)), None, 0)
    );
    let one = card_rows(Rect::new(0, 0, 40, 1), true, 0);
    assert_eq!((one.line, one.body.height), (None, 0));
}

#[test]
fn region_chrome_degrades_with_the_height() {
    let paint = |h: u16| {
        let mut terminal = Terminal::new(TestBackend::new(20, 3)).unwrap();
        let mut content = Rect::default();
        terminal
            .draw(|f| {
                content = region_chrome(
                    f,
                    Rect::new(0, 0, 20, h),
                    &[TabCell::plain("Query")],
                    0,
                    true,
                    Vec::new(),
                );
            })
            .unwrap();
        (terminal.backend().buffer().clone(), content)
    };
    let (buf, content) = paint(1);
    assert_eq!(buf[(1, 0)].symbol(), "Q");
    assert_eq!(buf[(0, 1)].symbol(), " ", "no rule without room");
    assert_eq!(content.height, 0);
    let (buf, content) = paint(3);
    assert_eq!(buf[(0, 1)].symbol(), "─");
    assert_eq!(content, Rect::new(1, 2, 18, 1));
    assert_eq!(inset(Rect::new(0, 0, 1, 1), 5), Rect::new(1, 1, 0, 0));
}

#[test]
fn running_spans_are_empty_without_a_run() {
    assert!(running_spans(None).is_empty());
    assert_eq!(running_spans(Some("▶ DB · 1.0s"))[0].content, "▶ DB · 1.0s");
}
