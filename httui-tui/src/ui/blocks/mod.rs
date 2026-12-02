//! Render an executable block as a bordered card.
//!
//! HTTP, DB and shell cards paint the block's raw text — what the user
//! edits — styled by the semantic tokens and diagnostics of
//! `httui-lsp` ([`source`]), between a chrome header and footer and
//! above their result panel. E2E and unknown block types fall through
//! to a generic body.

use ratatui::{
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Paragraph},
    Frame,
};

use std::collections::HashMap;

use crate::buffer::block::{BlockNode, ExecutionState};

mod db_chrome;
pub(crate) mod db_table;
pub(crate) mod http_panel;
pub(crate) mod result_tabs;
pub(crate) mod shell_panel;
pub(crate) mod source;
pub(crate) mod tab_row;
pub(crate) mod token_style;

pub(crate) use db_chrome::{render_footer_bar, render_header_bar, HeaderState};
pub(crate) use source::{BlockMarks, DocMarks};

/// Lookup `connection_id → human_name` so DB block footers can show
/// `connection: prod-db` instead of a UUID. Empty map = render the
/// raw fence value as-is.
pub type ConnectionNames = HashMap<String, String>;

/// Block chords as the active input profile types them, for the card
/// hints, remaps included.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CardHints {
    pub run: String,
    pub history: String,
    pub export: String,
    pub settings: String,
}

impl CardHints {
    pub(crate) fn for_app(app: &crate::app::App) -> Self {
        Self::with_run(app, "run_block")
    }

    /// The BLOCKS pane's hints: its own run key (`r`), the rest as in
    /// the editor, where its unbound keys fall through to.
    pub(crate) fn for_blocks(app: &crate::app::App) -> Self {
        Self::with_run(app, "blocks_run")
    }

    fn with_run(app: &crate::app::App, run: &str) -> Self {
        use crate::input::registry::hints::{first_key, key};
        Self {
            run: key(app, run),
            history: key(app, "open_block_history"),
            export: key(app, "open_export_picker"),
            settings: first_key(app, &["block_settings", "open_settings"]),
        }
    }
}

/// The vim profile's chords.
impl Default for CardHints {
    fn default() -> Self {
        Self {
            run: "r".into(),
            history: "gh".into(),
            export: "gx".into(),
            settings: "gs".into(),
        }
    }
}

/// How one card is painted this frame.
pub(crate) struct CardView<'a> {
    /// The document cursor is on the block: the fence rows show and
    /// the raw text pans by `body_left`. Must agree with the
    /// `cursor_on_block` that `buffer::layout` sized the card with.
    pub selected: bool,
    /// Paint the focus border (the focused pane's cursor block).
    pub focused: bool,
    /// The cursor row inside the result panel (`InBlockResult`).
    pub selected_row: Option<usize>,
    pub result_tab: crate::app::ResultPanelTab,
    pub body_left: u16,
    pub marks: Option<&'a BlockMarks>,
    pub hints: &'a CardHints,
}

/// Paint a single block segment. `viewport_top` is `Some(&mut)` for
/// the focused block; the result-table scroll uses it as persistent
/// state — the window only slides when the cursor would otherwise
/// leave it (`clamp_result_viewport`). Other blocks pass `None` and
/// default to viewport_top = 0 (rows 0..MAX_VISIBLE).
pub(crate) fn render_block_with_selection(
    frame: &mut Frame,
    area: Rect,
    b: &BlockNode,
    view: &CardView<'_>,
    viewport_top: Option<&mut u16>,
    names: &ConnectionNames,
) {
    let selected = view.selected;
    // Inside the card, sections stack top-to-bottom: header bar →
    // (fence header if selected) → body/result panel → (fence closer
    // if selected) → footer bar.
    let inner = card_frame(frame, area, &b.state, view.focused);
    if inner.height < 2 || inner.width == 0 {
        return;
    }

    // Top: header bar.
    let header_rect = Rect {
        x: inner.x,
        y: inner.y,
        width: inner.width,
        height: 1,
    };
    render_header_bar(
        frame,
        header_rect,
        b,
        names,
        view.hints,
        HeaderState::default(),
    );

    // Bottom: footer bar.
    let footer_rect = Rect {
        x: inner.x,
        y: inner.y.saturating_add(inner.height.saturating_sub(1)),
        width: inner.width,
        height: 1,
    };
    render_footer_bar(frame, footer_rect, b, names, view.hints);

    // Middle: everything between header (1) and footer (1).
    let mut middle = Rect {
        x: inner.x,
        y: inner.y.saturating_add(1),
        width: inner.width,
        height: inner.height.saturating_sub(2),
    };
    if middle.height == 0 {
        return;
    }

    // HTTP and DB blocks paint the fence closer themselves —
    // between the editable region and the result panel — so the
    // ` ``` ` line visually fences only the source the user edits.
    // The result panel belongs to the card chrome, not to the
    // markdown source.
    let block_owns_closer = b.is_http() || b.is_db() || b.is_shell();

    // Carve fence rows when the cursor is on, just below header and
    // just above footer. When the block owns its own closer (HTTP /
    // DB) we carve only the header here; the closer is positioned by
    // the per-kind inner renderer between raw input and result panel.
    if selected && middle.height >= 2 {
        let fence_header_rect = Rect {
            x: middle.x,
            y: middle.y,
            width: middle.width,
            height: 1,
        };
        render_fence_header_row(frame, fence_header_rect, b, view.marks);
        if !block_owns_closer {
            let fence_closer_rect = Rect {
                x: middle.x,
                y: middle.y.saturating_add(middle.height.saturating_sub(1)),
                width: middle.width,
                height: 1,
            };
            render_fence_closer_row(frame, fence_closer_rect, b, view.marks);
            middle = Rect {
                x: middle.x,
                y: middle.y.saturating_add(1),
                width: middle.width,
                height: middle.height.saturating_sub(2),
            };
        } else {
            middle = Rect {
                x: middle.x,
                y: middle.y.saturating_add(1),
                width: middle.width,
                height: middle.height.saturating_sub(1),
            };
        }
    }

    if b.is_db() {
        db_table::render_db_inner(frame, middle, b, view, viewport_top);
        return;
    }

    if b.is_shell() {
        shell_panel::render_shell_inner(frame, middle, b, view);
        return;
    }

    if b.is_http() {
        http_panel::render_http_inner(frame, middle, b, view);
        return;
    }

    if selected {
        // Cursor on, non-DB / non-HTTP: paint the raw body lines so
        // what the user is editing is what they see (parity with
        // CM6 desktop).
        let body = source::body_lines(&b.raw);
        let lines: Vec<Line<'static>> = if body.is_empty() {
            if b.is_e2e() {
                e2e_body(b)
            } else {
                generic_body(b)
            }
        } else {
            body.into_iter().map(Line::from).collect()
        };
        frame.render_widget(Paragraph::new(lines).scroll((0, view.body_left)), middle);
        return;
    }

    let lines = if b.is_e2e() {
        e2e_body(b)
    } else {
        generic_body(b)
    };

    frame.render_widget(Paragraph::new(lines), middle);
}

/// The rounded card every block is drawn in, DOC and BLOCKS alike: the
/// border colored by run state (focus wins), the body bg filled so the
/// card reads as one surface. Returns the area inside the border.
pub(crate) fn card_frame(
    frame: &mut Frame,
    area: Rect,
    state: &ExecutionState,
    focused: bool,
) -> Rect {
    let outer = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(state_color(state, focused)));
    let inner = outer.inner(area);
    frame.render_widget(outer, area);
    frame.render_widget(
        Block::default().style(Style::default().bg(crate::ui::palette::block_body_bg())),
        inner,
    );
    inner
}

/// Paint the fence header row inside the inner area (just under the
/// chrome header bar, when the cursor sits on the block). Reads from
/// `b.raw` so what the user types is what the row paints; the fence
/// tokens (language, info, alias) color it over a muted base.
fn render_fence_header_row(
    frame: &mut Frame,
    area: Rect,
    b: &BlockNode,
    marks: Option<&BlockMarks>,
) {
    let text = if b.raw.len_chars() == 0 {
        "```".to_string()
    } else {
        source::line_text(&b.raw, 0)
    };
    render_fence_row(frame, area, marks, 0, &text);
}

/// Paint the fence closer row (just above the chrome footer bar, or
/// under the body for cards that own their closer).
fn render_fence_closer_row(
    frame: &mut Frame,
    area: Rect,
    b: &BlockNode,
    marks: Option<&BlockMarks>,
) {
    match source::closer_line(&b.raw) {
        Some(idx) => render_fence_row(frame, area, marks, idx, &source::line_text(&b.raw, idx)),
        None => render_fence_row(frame, area, None, 0, "```"),
    }
}

fn render_fence_row(
    frame: &mut Frame,
    area: Rect,
    marks: Option<&BlockMarks>,
    line: usize,
    text: &str,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let base = Style::default().fg(crate::ui::palette::muted());
    frame.render_widget(
        Paragraph::new(source::source_line(marks, line, text, base)),
        area,
    );
}

/// The block's body lines as painted: raw text styled by `marks`, one
/// row per body line (an empty body still takes one row).
pub(crate) fn source_body(b: &BlockNode, marks: Option<&BlockMarks>) -> Vec<Line<'static>> {
    let mut lines: Vec<Line<'static>> = source::body_lines(&b.raw)
        .iter()
        .enumerate()
        .map(|(i, text)| source::source_line(marks, i + 1, text, Style::default()))
        .collect();
    if lines.is_empty() {
        lines.push(Line::default());
    }
    lines
}

/// Paint a faint bg over `area` to signal "cursor lives here". Used
/// when the cursor enters the HTTP response panel via `j` — without
/// it nothing changes visually (HTTP has no selected-row highlight
/// like DB tables) and the motion looks like a no-op.
fn paint_panel_focus_bg(frame: &mut Frame, area: Rect) {
    let buf = frame.buffer_mut();
    let tint = Style::default().bg(crate::ui::palette::block_body_bg());
    for y in area.y..area.y.saturating_add(area.height) {
        for x in area.x..area.x.saturating_add(area.width) {
            if let Some(cell) = buf.cell_mut((x, y)) {
                cell.set_style(cell.style().patch(tint));
            }
        }
    }
}

/// Bottom-right hint chip on the focused response panel: `<CR>
/// detail`. Cheap discoverability signal — the user just walked
/// into the panel with `j`; they need to know `<CR>` opens a fuller
/// view. Renders only when there's room (panel ≥ 3 rows tall).
fn paint_panel_focus_hint(frame: &mut Frame, area: Rect) {
    if area.height < 3 || area.width < 16 {
        return;
    }
    let chip_key = Style::default()
        .bg(Color::LightBlue)
        .fg(Color::Black)
        .add_modifier(Modifier::BOLD);
    let chip_label = Style::default()
        .fg(Color::Gray)
        .bg(crate::ui::palette::block_body_bg());
    let hint = Line::from(vec![
        Span::styled(" <CR> ", chip_key),
        Span::styled(" detail ", chip_label),
    ]);
    let hint_width: u16 = hint
        .spans
        .iter()
        .map(|s| s.content.chars().count() as u16)
        .sum();
    let x = area
        .x
        .saturating_add(area.width.saturating_sub(hint_width.saturating_add(1)));
    let y = area.y.saturating_add(area.height.saturating_sub(1));
    let hint_rect = Rect {
        x,
        y,
        width: hint_width.min(area.width),
        height: 1,
    };
    frame.render_widget(Paragraph::new(hint), hint_rect);
}

/// Border color for the block card. Selection wins over execution
/// state — the user expects the focused block to stand out
/// regardless of its run history.
fn state_color(state: &ExecutionState, selected: bool) -> Color {
    if selected {
        return Color::Cyan;
    }
    match state {
        ExecutionState::Idle => Color::DarkGray,
        ExecutionState::Cached => Color::Blue,
        ExecutionState::Running => Color::Yellow,
        ExecutionState::Success => Color::Green,
        ExecutionState::Error(_) => Color::Red,
    }
}

fn e2e_body(b: &BlockNode) -> Vec<Line<'static>> {
    let base = b
        .params
        .get("base_url")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let steps = b
        .params
        .get("steps")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    let mut lines = vec![Line::from(Span::styled(
        format!("base: {base}"),
        Style::default().fg(Color::DarkGray),
    ))];
    for (idx, step) in steps.iter().enumerate() {
        let method = step.get("method").and_then(|v| v.as_str()).unwrap_or("GET");
        let url = step.get("url").and_then(|v| v.as_str()).unwrap_or("");
        let name = step.get("name").and_then(|v| v.as_str()).unwrap_or("");
        let prefix = format!("{}.", idx + 1);
        lines.push(Line::from(vec![
            Span::styled(prefix, Style::default().fg(Color::DarkGray)),
            Span::raw(" "),
            Span::styled(
                format!(" {method} "),
                Style::default()
                    .fg(Color::Black)
                    .bg(http_panel::method_color(method))
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(" "),
            Span::raw(url.to_string()),
            Span::raw(if name.is_empty() {
                "".to_string()
            } else {
                format!("  ({name})")
            }),
        ]));
    }
    lines
}

fn generic_body(b: &BlockNode) -> Vec<Line<'static>> {
    let raw = serde_json::to_string(&b.params).unwrap_or_else(|_| "—".into());
    vec![Line::from(Span::styled(
        raw,
        Style::default().fg(Color::DarkGray),
    ))]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::block::{BlockId, ExecutionState};
    use serde_json::json;

    #[test]
    fn e2e_body_lists_steps() {
        let b = BlockNode {
            id: BlockId(0),
            raw: ropey::Rope::new(),
            block_type: "e2e".into(),
            alias: Some("flow".into()),
            display_mode: None,
            params: json!({
                "base_url": "https://x.com",
                "steps": [
                    {"name":"Login","method":"POST","url":"/auth"},
                    {"name":"Me","method":"GET","url":"/me"}
                ]
            }),
            state: ExecutionState::Idle,
            cached_result: None,
            result_idx: 0,
        };
        let lines = e2e_body(&b);
        assert!(lines.len() >= 3); // base + 2 steps
    }

    #[test]
    fn state_color_picks_cyan_when_selected_regardless_of_state() {
        for st in [
            ExecutionState::Idle,
            ExecutionState::Cached,
            ExecutionState::Running,
            ExecutionState::Success,
            ExecutionState::Error("e".into()),
        ] {
            assert_eq!(state_color(&st, true), Color::Cyan);
        }
    }

    #[test]
    fn state_color_distinct_color_per_unselected_state() {
        assert_eq!(state_color(&ExecutionState::Idle, false), Color::DarkGray);
        assert_eq!(state_color(&ExecutionState::Cached, false), Color::Blue);
        assert_eq!(state_color(&ExecutionState::Running, false), Color::Yellow);
        assert_eq!(state_color(&ExecutionState::Success, false), Color::Green);
        assert_eq!(
            state_color(&ExecutionState::Error("e".into()), false),
            Color::Red
        );
    }

    #[test]
    fn source_body_is_one_row_per_raw_body_line() {
        let mut b = BlockNode {
            id: BlockId(0),
            raw: ropey::Rope::from_str("```db-sqlite alias=q\nSELECT 1\n\nFROM t\n```"),
            block_type: "db-sqlite".into(),
            alias: Some("q".into()),
            display_mode: None,
            params: json!({}),
            state: ExecutionState::Idle,
            cached_result: None,
            result_idx: 0,
        };
        let text = |lines: Vec<Line<'static>>| -> Vec<String> {
            lines.iter().map(|l| l.to_string()).collect()
        };
        assert_eq!(text(source_body(&b, None)), ["SELECT 1", "", "FROM t"]);
        // Degenerate (single-line rope) → still one row to paint.
        b.raw = ropey::Rope::from_str("only-one-line");
        assert_eq!(text(source_body(&b, None)), [""]);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn blocks_hints_name_the_blocks_run_key() {
        let data = tempfile::TempDir::new().unwrap();
        let vault = tempfile::TempDir::new().unwrap();
        let pool = httui_core::db::init_db(data.path()).await.unwrap();
        let resolved = crate::vault::ResolvedVault {
            vault: vault.path().to_path_buf(),
        };
        let mut app = crate::app::App::new(crate::config::Config::default(), resolved, pool);
        app.config.editor.mode = crate::config::EditorMode::Vim;
        let doc = CardHints::for_app(&app);
        let blocks = CardHints::for_blocks(&app);
        assert_eq!(blocks.run, "r");
        assert_ne!(doc.run, blocks.run);
        assert_eq!(
            (blocks.history, blocks.settings),
            (doc.history, doc.settings)
        );
    }

    #[test]
    fn default_hints_are_the_vim_chords() {
        assert_eq!(CardHints::default().run, "r");
        assert_eq!(CardHints::default().settings, "gs");
    }

    #[test]
    fn generic_body_renders_params_json_for_unknown_block_types() {
        let b = BlockNode {
            id: BlockId(0),
            raw: ropey::Rope::new(),
            block_type: "weird".into(),
            alias: None,
            display_mode: None,
            params: json!({"key": "val"}),
            state: ExecutionState::Idle,
            cached_result: None,
            result_idx: 0,
        };
        let lines = generic_body(&b);
        let text: String = lines[0].spans.iter().map(|s| s.content.as_ref()).collect();
        assert!(text.contains("\"key\""));
    }

    fn http_block_simple() -> BlockNode {
        BlockNode {
            id: BlockId(0),
            raw: ropey::Rope::from_str("```http alias=q\nGET https://x.com\n```"),
            block_type: "http".into(),
            alias: Some("q".into()),
            display_mode: None,
            params: json!({}),
            state: ExecutionState::Idle,
            cached_result: None,
            result_idx: 0,
        }
    }

    fn fence_rows(b: &BlockNode) -> (String, String) {
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(40, 2)).unwrap();
        terminal
            .draw(|f| {
                render_fence_header_row(f, Rect::new(0, 0, 40, 1), b, None);
                render_fence_closer_row(f, Rect::new(0, 1, 40, 1), b, None);
                render_fence_row(f, Rect::new(0, 0, 0, 0), None, 0, "x");
            })
            .unwrap();
        let buf = terminal.backend().buffer().clone();
        let row = |y| (0..40).map(|x| buf[(x, y)].symbol()).collect::<String>();
        (row(0).trim_end().to_string(), row(1).trim_end().to_string())
    }

    #[test]
    fn fence_rows_paint_the_raw_header_and_closer_muted() {
        let mut b = http_block_simple();
        assert_eq!(fence_rows(&b), ("```http alias=q".into(), "```".into()));
        b.raw = ropey::Rope::new();
        assert_eq!(fence_rows(&b), ("```".into(), "```".into()));
    }

    #[test]
    fn paint_panel_focus_bg_does_not_panic_for_zero_size() {
        let backend = ratatui::backend::TestBackend::new(10, 5);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal
            .draw(|f| {
                paint_panel_focus_bg(
                    f,
                    Rect {
                        x: 0,
                        y: 0,
                        width: 0,
                        height: 0,
                    },
                );
            })
            .unwrap();
    }

    #[test]
    fn paint_panel_focus_hint_skips_when_panel_too_small() {
        let backend = ratatui::backend::TestBackend::new(10, 5);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal
            .draw(|f| {
                paint_panel_focus_hint(
                    f,
                    Rect {
                        x: 0,
                        y: 0,
                        width: 2,
                        height: 1,
                    },
                );
            })
            .unwrap();
    }

    #[test]
    fn paint_panel_focus_hint_renders_when_panel_is_big_enough() {
        let backend = ratatui::backend::TestBackend::new(40, 5);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal
            .draw(|f| {
                paint_panel_focus_hint(
                    f,
                    Rect {
                        x: 0,
                        y: 0,
                        width: 40,
                        height: 5,
                    },
                );
            })
            .unwrap();
    }
}
