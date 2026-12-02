//! Header / footer chrome bars for block cards. Each row is one cell
//! tall and renders a subtle dark bg so the chrome visually separates
//! from the block body.

use ratatui::{
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
    Frame,
};

use crate::buffer::block::{BlockNode, ExecutionState};

use super::db_table::db_summary;
use super::http_panel;
use super::{CardHints, ConnectionNames};

/// A footer bar's content before it is fitted to its row.
pub(super) struct FooterParts {
    pub left: Vec<Span<'static>>,
    /// Index into `left` of the span shortened when even the bare
    /// right side doesn't fit (a URL path, a connection name).
    pub flex: Option<usize>,
    /// Groups of indices into `left` dropped, group by group, before
    /// the flex span is shortened: the state label and its separator
    /// say less than the path or the connection they stand next to.
    pub spare: &'static [&'static [usize]],
    /// Flush-right items, joined by ` · `.
    pub right: Vec<Span<'static>>,
    /// Trail `right` with the run hint, room permitting.
    pub run_hint: bool,
}

/// Subtle bg used by the header / footer chrome bars. Pulls from
/// the active theme so light presets pick a light chrome strip.
pub(super) fn chrome_bg() -> Color {
    crate::ui::palette::block_chrome_bg()
}

/// What a header shows besides the block itself. DOC cards use the
/// default; a BLOCKS pane marks its focused header field and a draft
/// not yet saved.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct HeaderState {
    /// Underline what the block talks to — its host, connection or cwd
    /// — in the accent color: the field has the focus.
    pub target_focused: bool,
    /// Trail the identity with an amber `•`.
    pub dirty: bool,
}

/// Header bar dispatcher — paints kind-specific content on a chrome
/// bg row. DB blocks get `[DB] alias · vault [RW] subtype`; HTTP
/// gets `[HTTP] alias · METHOD host`; E2E and unknown kinds get a
/// minimal `[BLK] alias`. Right-aligned keymap hint applies to all.
pub(crate) fn render_header_bar(
    frame: &mut Frame,
    area: Rect,
    b: &BlockNode,
    names: &ConnectionNames,
    hints: &CardHints,
    state: HeaderState,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let bg = Style::default().bg(chrome_bg());
    // Fill the whole row with the chrome bg first.
    let pad: String = " ".repeat(area.width as usize);
    frame.render_widget(Paragraph::new(Line::from(Span::styled(pad, bg))), area);

    let mut left = if b.is_http() {
        http_panel::http_header_left_spans(b, bg)
    } else if b.is_db() {
        db_header_left_spans(b, names, bg)
    } else if b.is_shell() {
        super::shell_panel::shell_header_left_spans(b, bg)
    } else if b.is_e2e() {
        generic_header_left_spans(b, "E2E", Color::Green, bg)
    } else {
        generic_header_left_spans(b, "BLK", Color::DarkGray, bg)
    };
    if state.target_focused {
        if let Some(span) = target_index(b).and_then(|i| left.get_mut(i)) {
            span.style = span
                .style
                .fg(crate::ui::palette::accent())
                .add_modifier(Modifier::UNDERLINED);
        }
    }
    if state.dirty {
        left.push(Span::styled(
            "  •",
            bg.fg(crate::ui::palette::amber())
                .add_modifier(Modifier::BOLD),
        ));
    }
    // Prepend a state dot so the user can see at a glance whether
    // the block is idle / cached / running / errored. Inserted at
    // index 1 so it follows the leading single-space pad — the
    // existing `*_header_left_spans` paths all start with that pad.
    let dot = state_dot(&b.state, bg);
    if left.len() >= 2 {
        left.insert(1, dot);
        left.insert(2, Span::styled(" ", bg));
    } else {
        left.insert(0, dot);
        left.insert(1, Span::styled(" ", bg));
    }

    let used = spans_width(&left);
    let space_for_hint = (area.width as usize).saturating_sub(used);
    let mut all_spans = left;
    // The longest hint that fits a cell clear of the identity; none
    // when even the run chord doesn't.
    if let Some(hint) = header_hints(b, hints)
        .into_iter()
        .find(|h| h.chars().count() < space_for_hint)
    {
        let pad_len = space_for_hint - hint.chars().count();
        all_spans.push(Span::styled(" ".repeat(pad_len), bg));
        all_spans.push(Span::styled(hint, bg.fg(crate::ui::palette::muted())));
    }
    frame.render_widget(Paragraph::new(Line::from(all_spans)), area);
}

/// Index, in a kind's left spans, of the span naming what the block
/// talks to: the HTTP host, the DB connection, the shell cwd.
fn target_index(b: &BlockNode) -> Option<usize> {
    if b.is_http() {
        Some(7)
    } else if b.is_db() || b.is_shell() {
        Some(5)
    } else {
        None
    }
}

/// Header hints from longest to shortest.
fn header_hints(b: &BlockNode, h: &CardHints) -> Vec<String> {
    let run = format!("{} run ", h.run);
    let full = if b.is_db() || b.is_http() {
        format!(
            "{} run  ·  {} history  ·  {} export  ·  {} settings ",
            h.run, h.history, h.export, h.settings
        )
    } else if b.is_shell() {
        return vec![run];
    } else {
        format!(
            "{} run  ·  {} history  ·  {} settings ",
            h.run, h.history, h.settings
        )
    };
    vec![full, run]
}

fn spans_width(spans: &[Span<'_>]) -> usize {
    spans.iter().map(|s| s.content.chars().count()).sum()
}

/// Lay `parts` out on a row `width` cells wide: the right items flush
/// right after the longest run hint that still fits (`press … to run`,
/// then `… run`, then none), and — when even the bare items overflow —
/// the left's flex span shortened with an ellipsis. Nothing is cut by
/// the row edge while the flex span has room to give.
fn fit_footer(mut parts: FooterParts, run: &str, width: u16, bg: Style) -> Line<'static> {
    let dim = bg.fg(crate::ui::palette::muted());
    let width = width as usize;
    let mut hints = vec![None];
    if parts.run_hint {
        hints = vec![
            Some(format!("press `{run}` to run")),
            Some(format!("{run} run")),
            None,
        ];
    }
    let left_w = spans_width(&parts.left);
    let mut right = Vec::new();
    for hint in hints {
        right = right_side(&parts.right, hint, bg, dim);
        if left_w + spans_width(&right) <= width {
            break;
        }
    }
    for group in parts.spare {
        if spans_width(&parts.left) + spans_width(&right) <= width {
            break;
        }
        for &i in *group {
            if let Some(span) = parts.left.get_mut(i) {
                span.content = "".into();
            }
        }
    }
    let over = (spans_width(&parts.left) + spans_width(&right)).saturating_sub(width);
    if let Some(span) = parts.flex.and_then(|i| parts.left.get_mut(i)) {
        if over > 0 {
            let keep = span.content.chars().count().saturating_sub(over + 1).max(1);
            let short: String = span.content.chars().take(keep).collect();
            span.content = format!("{short}…").into();
        }
    }
    let pad = width.saturating_sub(spans_width(&parts.left) + spans_width(&right));
    let mut spans = parts.left;
    spans.push(Span::styled(" ".repeat(pad), bg));
    spans.extend(right);
    Line::from(spans)
}

/// `items` joined by ` · `, then the hint, then one cell of padding.
fn right_side(
    items: &[Span<'static>],
    hint: Option<String>,
    bg: Style,
    dim: Style,
) -> Vec<Span<'static>> {
    let mut out: Vec<Span<'static>> = Vec::new();
    let all = items
        .iter()
        .cloned()
        .chain(hint.map(|h| Span::styled(h, dim)));
    for item in all {
        if !out.is_empty() {
            out.push(Span::styled("  ·  ", dim));
        }
        out.push(item);
    }
    if !out.is_empty() {
        out.push(Span::styled(" ", bg));
    }
    out
}

/// Colored `●` glyph reflecting the block's last-known execution
/// state. Painted on every block's chrome header so the user can
/// see the run status at a glance.
fn state_dot(state: &ExecutionState, bg: Style) -> Span<'static> {
    use ExecutionState as ES;
    let color = match state {
        ES::Idle => Color::DarkGray,
        ES::Cached => Color::LightCyan,
        ES::Running => Color::LightYellow,
        ES::Success => Color::LightGreen,
        ES::Error(_) => Color::LightRed,
    };
    Span::styled("●", bg.fg(color).add_modifier(Modifier::BOLD))
}

fn db_header_left_spans(b: &BlockNode, names: &ConnectionNames, bg: Style) -> Vec<Span<'static>> {
    let alias = b.alias.clone().unwrap_or_else(|| "—".into());
    let conn_raw = b
        .params
        .get("connection")
        .or_else(|| b.params.get("connection_id"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let vault = if conn_raw.is_empty() {
        "—".to_string()
    } else {
        names
            .get(conn_raw)
            .cloned()
            .unwrap_or_else(|| conn_raw.to_string())
    };
    let subtype = b
        .block_type
        .strip_prefix("db-")
        .unwrap_or("generic")
        .to_string();
    vec![
        Span::raw(" "),
        Span::styled(
            " DB ",
            Style::default()
                .bg(Color::Blue)
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled("  ", bg),
        Span::styled(
            alias,
            bg.fg(crate::ui::palette::foreground())
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled("  ·  ", bg.fg(crate::ui::palette::muted())),
        Span::styled(vault, bg.fg(crate::ui::palette::secondary())),
        Span::styled("  ", bg),
        Span::styled(
            " RW ",
            Style::default()
                .bg(Color::Green)
                .fg(Color::Black)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled("  ", bg),
        Span::styled(subtype, bg.fg(crate::ui::palette::muted())),
    ]
}

fn generic_header_left_spans(
    b: &BlockNode,
    label: &str,
    badge_bg: Color,
    bg: Style,
) -> Vec<Span<'static>> {
    let alias = b.alias.clone().unwrap_or_else(|| "—".into());
    vec![
        Span::raw(" "),
        Span::styled(
            format!(" {label} "),
            Style::default()
                .bg(badge_bg)
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled("  ", bg),
        Span::styled(
            alias,
            bg.fg(crate::ui::palette::foreground())
                .add_modifier(Modifier::BOLD),
        ),
    ]
}

/// Footer bar dispatcher — kind-specific summary on a chrome-bg row.
pub(crate) fn render_footer_bar(
    frame: &mut Frame,
    area: Rect,
    b: &BlockNode,
    names: &ConnectionNames,
    hints: &CardHints,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let bg = Style::default().bg(chrome_bg());
    let pad: String = " ".repeat(area.width as usize);
    frame.render_widget(Paragraph::new(Line::from(Span::styled(pad, bg))), area);

    let (dot_color, dot_label) = match &b.state {
        ExecutionState::Idle => (Color::Green, "connected"),
        ExecutionState::Running => (Color::Yellow, "running"),
        ExecutionState::Cached => (Color::Green, "connected"),
        ExecutionState::Success => (Color::Green, "connected"),
        ExecutionState::Error(_) => (crate::ui::palette::error(), "error"),
    };

    let parts = if b.is_http() {
        http_panel::http_footer_spans(b, bg, dot_color, dot_label)
    } else if b.is_db() {
        db_footer_spans(b, names, bg, dot_color, dot_label)
    } else if b.is_shell() {
        super::shell_panel::shell_footer_spans(b, bg, dot_color)
    } else {
        FooterParts {
            left: vec![
                Span::raw(" "),
                Span::styled("●", bg.fg(dot_color)),
                Span::styled("  ", bg),
                Span::styled(dot_label, bg.fg(crate::ui::palette::secondary())),
            ],
            flex: None,
            spare: &[],
            right: Vec::new(),
            run_hint: true,
        }
    };
    let line = fit_footer(parts, &hints.run, area.width, bg);
    frame.render_widget(Paragraph::new(line), area);
}

fn db_footer_spans(
    b: &BlockNode,
    names: &ConnectionNames,
    bg: Style,
    dot_color: Color,
    dot_label: &'static str,
) -> FooterParts {
    let dim = bg.fg(crate::ui::palette::muted());
    let conn_raw = b
        .params
        .get("connection")
        .or_else(|| b.params.get("connection_id"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let vault = if conn_raw.is_empty() {
        "—".to_string()
    } else {
        names
            .get(conn_raw)
            .cloned()
            .unwrap_or_else(|| conn_raw.to_string())
    };
    let left: Vec<Span<'static>> = vec![
        Span::raw(" "),
        Span::styled("●", bg.fg(dot_color)),
        Span::styled("  ", bg),
        Span::styled(dot_label, bg.fg(crate::ui::palette::secondary())),
        Span::styled("  ·  ", dim),
        Span::styled(vault, bg.fg(crate::ui::palette::secondary())),
        Span::styled(" (rw)", dim),
        Span::styled("  │  ", dim),
    ];

    let mut right: Vec<Span<'static>> = Vec::new();
    if let Some(s) = db_summary(b) {
        right.push(Span::styled(s, bg.fg(crate::ui::palette::secondary())));
    }
    if matches!(b.state, ExecutionState::Cached) {
        right.push(Span::styled("cached", bg.fg(Color::Cyan)));
    }
    FooterParts {
        left,
        flex: Some(5),
        // The label, its separator, then the ` (rw)` mode.
        spare: &[&[3, 4], &[6]],
        right,
        run_hint: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::block::BlockId;
    use serde_json::json;
    use std::collections::HashMap;

    fn db_block(alias: &str, conn: &str) -> BlockNode {
        BlockNode {
            id: BlockId(0),
            raw: ropey::Rope::new(),
            block_type: "db-postgres".into(),
            alias: Some(alias.into()),
            display_mode: None,
            params: json!({"connection": conn, "query": "SELECT 1"}),
            state: ExecutionState::Idle,
            cached_result: None,
            result_idx: 0,
        }
    }

    fn span_text(spans: &[Span<'static>]) -> String {
        spans.iter().map(|s| s.content.as_ref()).collect()
    }

    #[test]
    fn chrome_bg_pulls_from_active_theme() {
        crate::ui::theme::init("default-dark", &std::collections::BTreeMap::new());
        assert_eq!(
            chrome_bg(),
            crate::ui::theme::Theme::DEFAULT_DARK.block_chrome_bg
        );
        crate::ui::theme::init("default-light", &std::collections::BTreeMap::new());
        assert_eq!(
            chrome_bg(),
            crate::ui::theme::Theme::DEFAULT_LIGHT.block_chrome_bg
        );
        crate::ui::theme::init("default-dark", &std::collections::BTreeMap::new());
    }

    #[test]
    fn state_dot_picks_distinct_colors_per_state() {
        let bg = Style::default();
        let dots = [
            state_dot(&ExecutionState::Idle, bg),
            state_dot(&ExecutionState::Cached, bg),
            state_dot(&ExecutionState::Running, bg),
            state_dot(&ExecutionState::Success, bg),
            state_dot(&ExecutionState::Error("e".into()), bg),
        ];
        let colors: Vec<_> = dots.iter().map(|s| s.style.fg).collect();
        // All distinct.
        assert_eq!(
            colors
                .iter()
                .collect::<std::collections::HashSet<_>>()
                .len(),
            5
        );
    }

    #[test]
    fn db_header_spans_include_alias_and_vault_label() {
        let b = db_block("q", "prod");
        let mut names: ConnectionNames = HashMap::new();
        names.insert("prod".into(), "PROD-DB".into());
        let spans = db_header_left_spans(&b, &names, Style::default());
        let text = span_text(&spans);
        assert!(text.contains("DB"));
        assert!(text.contains("q"));
        assert!(text.contains("PROD-DB"));
        assert!(text.contains("postgres"));
    }

    #[test]
    fn db_header_spans_dash_when_no_connection() {
        let mut b = db_block("q", "");
        b.params = json!({"query": "SELECT 1"});
        let names: ConnectionNames = HashMap::new();
        let spans = db_header_left_spans(&b, &names, Style::default());
        let text = span_text(&spans);
        assert!(text.contains("—"));
    }

    #[test]
    fn generic_header_spans_emit_label_and_alias() {
        let b = db_block("note", "p");
        let spans = generic_header_left_spans(&b, "E2E", Color::Green, Style::default());
        let text = span_text(&spans);
        assert!(text.contains("E2E"));
        assert!(text.contains("note"));
    }

    #[test]
    fn db_footer_spans_carry_status_dot_and_run_hint() {
        let b = db_block("q", "prod");
        let names: ConnectionNames = HashMap::new();
        let parts = db_footer_spans(&b, &names, Style::default(), Color::Green, "connected");
        assert!(span_text(&parts.left).contains("connected"));
        assert_eq!(parts.left[parts.flex.unwrap()].content, "prod");
        assert!(parts.run_hint);
    }

    #[test]
    fn a_narrow_db_footer_drops_the_label_and_the_mode_before_the_connection() {
        let mut b = db_block("q", "production");
        b.cached_result = Some(json!({
            "stats": {"elapsed_ms": 5},
            "results": [{"kind": "select", "rows": [], "has_more": false}]
        }));
        let (_, wide) = bars(&b, &CardHints::default(), 80);
        assert!(wide.contains("connected  ·  production (rw)"), "{wide}");
        let (_, narrow) = bars(&b, &CardHints::default(), 36);
        assert!(narrow.contains("production  │"), "{narrow}");
        assert!(!narrow.contains("connected") && !narrow.contains("(rw)"));
        assert!(narrow.ends_with("0 rows · 5ms "), "{narrow}");
    }

    #[test]
    fn db_footer_spans_surface_cached_when_state_is_cached() {
        let mut b = db_block("q", "prod");
        b.state = ExecutionState::Cached;
        b.cached_result = Some(json!({
            "stats": {"elapsed_ms": 5},
            "results": [{"kind": "select", "rows": [], "has_more": false}]
        }));
        let names: ConnectionNames = HashMap::new();
        let parts = db_footer_spans(&b, &names, Style::default(), Color::Green, "connected");
        assert!(span_text(&parts.right).contains("cached"));
    }

    fn http_block(url: &str) -> BlockNode {
        let md = format!("```http alias=a\nGET {url}\n```\n");
        let doc = crate::buffer::Document::from_markdown(&md).unwrap();
        let mut b = doc
            .segments()
            .iter()
            .find_map(|s| match s {
                crate::buffer::Segment::Block(b) => Some(b.clone()),
                _ => None,
            })
            .unwrap();
        b.state = ExecutionState::Success;
        b.cached_result = Some(json!({
            "status": 200, "status_text": "OK",
            "timing": {"total_ms": 544}, "size_bytes": 395
        }));
        b
    }

    fn bars(b: &BlockNode, hints: &CardHints, width: u16) -> (String, String) {
        let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(width, 2)).unwrap();
        let names = ConnectionNames::new();
        t.draw(|f| {
            render_header_bar(
                f,
                Rect::new(0, 0, width, 1),
                b,
                &names,
                hints,
                HeaderState::default(),
            );
            render_footer_bar(f, Rect::new(0, 1, width, 1), b, &names, hints);
        })
        .unwrap();
        let buf = t.backend().buffer().clone();
        let row = |y| (0..width).map(|x| buf[(x, y)].symbol()).collect::<String>();
        (row(0), row(1))
    }

    fn standard() -> CardHints {
        CardHints {
            run: "Alt-R".into(),
            history: "Alt-H".into(),
            export: "Alt-G".into(),
            settings: "Alt-,".into(),
        }
    }

    #[test]
    fn hints_name_the_profiles_chords() {
        let b = http_block("https://x.com/a");
        let (header, footer) = bars(&b, &CardHints::default(), 140);
        assert!(header.ends_with("r run  ·  gh history  ·  gx export  ·  gs settings "));
        assert!(
            footer.ends_with("200 OK · 544ms · 395 B  ·  press `r` to run "),
            "{footer}"
        );
        let (header, footer) = bars(&b, &standard(), 140);
        assert!(header.contains("Alt-R run  ·  Alt-H history  ·  Alt-G export  ·  Alt-, settings"));
        assert!(footer.ends_with("press `Alt-R` to run "), "{footer}");
        assert!(!header.contains(" r run") && !footer.contains("`r`"));
    }

    #[test]
    fn at_80_columns_the_hints_shrink_before_anything_is_cut() {
        let b = http_block("https://api.example.com/users");
        let (header, footer) = bars(&b, &standard(), 80);
        assert!(
            footer.ends_with("200 OK · 544ms · 395 B  ·  Alt-R run "),
            "{footer}"
        );
        assert!(footer.contains("/users"), "{footer}");
        assert!(header.trim_end().ends_with("Alt-R run"), "{header}");
        // Narrower still: the hint goes, then the path gives way.
        let (_, footer) = bars(&b, &standard(), 64);
        assert!(footer.ends_with("200 OK · 544ms · 395 B "), "{footer}");
        assert!(!footer.contains("run"));
        let long = http_block(&format!("https://x.com/{}", "p".repeat(60)));
        let (_, footer) = bars(&long, &standard(), 80);
        assert!(footer.ends_with("200 OK · 544ms · 395 B "), "{footer}");
        assert!(footer.contains('…'), "{footer}");
        assert!(
            !footer.contains("connected"),
            "the label went first: {footer}"
        );
        // A split pane: the label goes, the path stays whole.
        let (_, footer) = bars(&b, &standard(), 52);
        assert!(footer.contains("/users  │"), "{footer}");
        assert!(footer.ends_with("200 OK · 544ms · 395 B "), "{footer}");
        assert!(!footer.contains("connected"), "{footer}");
    }

    #[test]
    fn shell_and_generic_footers_fit_too() {
        let shell = crate::buffer::Document::from_markdown("```shell cwd=.\nls\n```\n").unwrap();
        let b = shell
            .segments()
            .iter()
            .find_map(|s| match s {
                crate::buffer::Segment::Block(b) => Some(b.clone()),
                _ => None,
            })
            .unwrap();
        let (header, footer) = bars(&b, &standard(), 60);
        assert!(header.ends_with("Alt-R run "), "{header}");
        assert!(footer.ends_with("press `Alt-R` to run "), "{footer}");
        let mut generic = db_block("n", "p");
        generic.block_type = "e2e".into();
        let (header, footer) = bars(&generic, &CardHints::default(), 60);
        assert!(
            header.ends_with("r run  ·  gh history  ·  gs settings "),
            "{header}"
        );
        assert!(footer.ends_with("press `r` to run "), "{footer}");
        let (header, _) = bars(&generic, &CardHints::default(), 14);
        assert!(!header.contains("run"), "no room for any hint: {header}");
    }

    /// The header row of `b` with `state`, and the cells of `needle`.
    fn header_cells(b: &BlockNode, state: HeaderState, needle: &str) -> Vec<ratatui::buffer::Cell> {
        let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 1)).unwrap();
        t.draw(|f| {
            let names = ConnectionNames::new();
            render_header_bar(
                f,
                Rect::new(0, 0, 80, 1),
                b,
                &names,
                &CardHints::default(),
                state,
            )
        })
        .unwrap();
        let buf = t.backend().buffer().clone();
        let row: String = (0..80).map(|x| buf[(x, 0)].symbol()).collect();
        let at = row[..row
            .find(needle)
            .unwrap_or_else(|| panic!("{needle} in {row}"))]
            .chars()
            .count() as u16;
        (at..at + needle.chars().count() as u16)
            .map(|x| buf[(x, 0)].clone())
            .collect()
    }

    #[test]
    fn a_focused_target_is_underlined_in_the_accent_color() {
        let focused = HeaderState {
            target_focused: true,
            dirty: false,
        };
        let shell = crate::buffer::Document::from_markdown("```shell cwd=/srv\nls\n```\n").unwrap();
        let shell = shell
            .segments()
            .iter()
            .find_map(|s| match s {
                crate::buffer::Segment::Block(b) => Some(b.clone()),
                _ => None,
            })
            .unwrap();
        for (b, target) in [
            (db_block("q", "prod"), "prod"),
            (shell, "/srv"),
            (http_block("https://x.com/a"), "x.com"),
        ] {
            for cell in header_cells(&b, focused, target) {
                assert_eq!(cell.fg, crate::ui::palette::accent(), "{target}");
                assert!(cell.modifier.contains(Modifier::UNDERLINED), "{target}");
            }
            let plain = header_cells(&b, HeaderState::default(), target);
            assert!(!plain[0].modifier.contains(Modifier::UNDERLINED));
        }
        let mut generic = db_block("n", "p");
        generic.block_type = "e2e".into();
        let cells = header_cells(&generic, focused, "n");
        assert!(
            !cells[0].modifier.contains(Modifier::UNDERLINED),
            "no target"
        );
    }

    #[test]
    fn the_hint_never_touches_the_identity() {
        let b = db_block("q", "prod");
        let names = ConnectionNames::new();
        let spans = db_header_left_spans(&b, &names, Style::default());
        // The identity, the state dot and its space, then exactly "r run ".
        let width = (spans_width(&spans) + 2 + "r run ".len()) as u16;
        let (header, _) = bars(&b, &CardHints::default(), width);
        assert!(!header.contains("run"), "no gap, no hint: {header}");
        let (header, _) = bars(&b, &CardHints::default(), width + 1);
        assert!(header.ends_with("postgres r run "), "{header}");
    }

    #[test]
    fn a_dirty_header_trails_an_amber_dot() {
        let state = HeaderState {
            target_focused: false,
            dirty: true,
        };
        let dot = header_cells(&db_block("q", "prod"), state, "•");
        assert_eq!(dot[0].fg, crate::ui::palette::amber());
        let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 1)).unwrap();
        t.draw(|f| {
            let names = ConnectionNames::new();
            let b = db_block("q", "prod");
            render_header_bar(
                f,
                Rect::new(0, 0, 80, 1),
                &b,
                &names,
                &CardHints::default(),
                HeaderState::default(),
            );
        })
        .unwrap();
        let row: String = (0..80)
            .map(|x| t.backend().buffer()[(x, 0)].symbol().to_string())
            .collect();
        assert!(!row.contains('•'), "{row}");
    }
}
