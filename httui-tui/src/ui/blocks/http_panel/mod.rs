//! HTTP block rendering — the raw request text, the response panel and
//! the header/footer chips. Mirrors the desktop `HttpFencedPanel`
//! shell: the HTTP message as typed, then a result panel (Body /
//! Headers / Cookies / Stats tabs).

use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::Span,
    widgets::Paragraph,
    Frame,
};

use crate::buffer::block::{BlockNode, ExecutionState};

use super::db_chrome::FooterParts;
use super::result_tabs::{render_result_separator, render_result_tab_bar_for};
use super::{
    paint_panel_focus_bg, paint_panel_focus_hint, render_fence_closer_row, source_body, CardView,
};

pub(crate) mod body_highlight;
pub(crate) mod response;

// The BLOCKS view paints HTTP bodies with the same JSON lexer the
// response panel uses, so both surfaces colour identically.
pub(crate) use body_highlight::highlight_json_line;

pub(super) fn http_header_left_spans(b: &BlockNode, bg: Style) -> Vec<Span<'static>> {
    let alias = b.alias.clone().unwrap_or_else(|| "—".into());
    let method = b
        .params
        .get("method")
        .and_then(|v| v.as_str())
        .unwrap_or("GET")
        .to_string();
    let url = b.params.get("url").and_then(|v| v.as_str()).unwrap_or("");
    let host = http_host_of(url);
    vec![
        Span::raw(" "),
        Span::styled(
            " HTTP ",
            Style::default()
                .bg(Color::Magenta)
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
        Span::styled(
            format!(" {method} "),
            Style::default()
                .bg(method_color(&method))
                .fg(Color::Black)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled("  ", bg),
        Span::styled(host, bg.fg(crate::ui::palette::secondary())),
    ]
}

/// Pull the host (and optional port) out of an HTTP URL — `https://
/// api.x.com:443/v1/foo?q=1` → `api.x.com:443`. Returns the original
/// string when it doesn't parse as a URL (incomplete fences, refs).
pub(super) fn http_host_of(url: &str) -> String {
    let after_scheme = url.find("://").map(|i| &url[i + 3..]).unwrap_or(url);
    let host_end = after_scheme
        .find(['/', '?', '#'])
        .unwrap_or(after_scheme.len());
    let host = &after_scheme[..host_end];
    if host.is_empty() {
        "—".into()
    } else {
        host.to_string()
    }
}

pub(super) fn http_footer_spans(
    b: &BlockNode,
    bg: Style,
    dot_color: Color,
    dot_label: &'static str,
) -> FooterParts {
    let dim = bg.fg(crate::ui::palette::muted());
    let method = b
        .params
        .get("method")
        .and_then(|v| v.as_str())
        .unwrap_or("GET")
        .to_string();
    let url = b
        .params
        .get("url")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    // Trim long URL to fit — `path` only when host fits in the badge.
    let path = http_path_of(&url);

    let mut left: Vec<Span<'static>> = Vec::new();
    left.push(Span::raw(" "));
    left.push(Span::styled("●", bg.fg(dot_color)));
    left.push(Span::styled("  ", bg));
    left.push(Span::styled(
        dot_label,
        bg.fg(crate::ui::palette::secondary()),
    ));
    left.push(Span::styled("  ·  ", dim));
    left.push(Span::styled(
        format!(" {method} "),
        Style::default()
            .bg(method_color(&method))
            .fg(Color::Black)
            .add_modifier(Modifier::BOLD),
    ));
    left.push(Span::styled("  ", bg));
    let flex = left.len();
    left.push(Span::styled(path, bg.fg(crate::ui::palette::secondary())));
    left.push(Span::styled("  │  ", dim));

    let mut right: Vec<Span<'static>> = Vec::new();
    if let Some(s) = http_summary(b) {
        right.push(Span::styled(s, bg.fg(crate::ui::palette::secondary())));
    }
    if matches!(b.state, ExecutionState::Cached) {
        right.push(Span::styled("cached", bg.fg(Color::Cyan)));
    }
    FooterParts {
        left,
        flex: Some(flex),
        // The state label and its separator.
        spare: &[&[3, 4]],
        right,
        run_hint: true,
    }
}

/// Pull the path + query out of an HTTP URL. Returns `/` when the
/// URL has no path (just a host) or empty.
fn http_path_of(url: &str) -> String {
    let after_scheme = url.find("://").map(|i| &url[i + 3..]).unwrap_or(url);
    let path_start = after_scheme.find('/').unwrap_or(after_scheme.len());
    let path = &after_scheme[path_start..];
    if path.is_empty() {
        "/".into()
    } else {
        path.to_string()
    }
}

/// One-line summary of an HTTP block's `cached_result`. Returns
/// `None` when the cache is empty / shape doesn't match. Format:
/// `200 OK · 124ms · 4 KB`.
fn http_summary(b: &BlockNode) -> Option<String> {
    let result = b.cached_result.as_ref()?;
    let status = result.get("status").and_then(|v| v.as_u64()).unwrap_or(0);
    let status_text = result
        .get("status_text")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let elapsed = result
        .get("timing")
        .and_then(|t| t.get("total_ms"))
        .and_then(|v| v.as_u64())
        .or_else(|| result.get("elapsed_ms").and_then(|v| v.as_u64()));
    let size = result
        .get("size_bytes")
        .and_then(|v| v.as_u64())
        .or_else(|| {
            result
                .get("body")
                .and_then(|v| v.as_str())
                .map(|s| s.len() as u64)
        });
    let mut parts: Vec<String> = Vec::new();
    if status > 0 {
        if status_text.is_empty() {
            parts.push(format!("{status}"));
        } else {
            parts.push(format!("{status} {status_text}"));
        }
    }
    if let Some(ms) = elapsed {
        parts.push(format!("{ms}ms"));
    }
    if let Some(bytes) = size {
        parts.push(format_byte_size(bytes));
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" · "))
    }
}

pub(super) fn format_byte_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.1} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}

/// Mirror `render_db_inner` for HTTP blocks. Layout inside the
/// chrome-bordered card middle:
/// ```text
/// request text   (one row per raw body line)
/// fence closer   (1 row, only when cursor is on the block)
/// tab bar        (1 row, only when cached_result exists)
/// separator      (1 row, only when cached_result exists)
/// response panel (rest)
/// ```
///
/// Note the `fence closer` slot: the ` ``` ` line lives between raw
/// input and response panel, not at the very bottom of the card.
/// This matches the user's mental model — ` ``` ` fences the
/// editable region, and the response panel is card chrome (not
/// markdown source).
pub(super) fn render_http_inner(
    frame: &mut Frame,
    inner: Rect,
    b: &BlockNode,
    view: &CardView<'_>,
) {
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    let selected = view.selected;
    // With the cursor parked in the response panel (`InBlockResult`)
    // the panel paints a focus cue: HTTP has no selected-row
    // highlight like DB tables, so `j` into it would look like a no-op.
    let cursor_in_result = view.selected_row.is_some();
    let request_lines = source_body(b, view.marks);
    let request_height = request_lines.len() as u16;

    let has_response = b.cached_result.is_some();
    let response_height = if has_response {
        response::http_response_panel_height(b)
    } else {
        0
    };
    // Fence closer takes 1 row whenever the cursor is on the block.
    // When the cursor is off, the raw text is hidden anyway and the
    // closer would be visual noise — `render_block_with_selection`
    // also gates fence rendering on `selected`.
    let closer_height = if selected { 1 } else { 0 };

    let mut constraints: Vec<Constraint> = Vec::new();
    constraints.push(Constraint::Length(request_height));
    if closer_height > 0 {
        constraints.push(Constraint::Length(closer_height));
    }
    if response_height > 0 {
        constraints.push(Constraint::Length(response_height));
    }
    if constraints.is_empty() {
        return;
    }

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints(constraints)
        .split(inner);

    let mut idx = 0;
    // Pre-fill with the card body bg so the trailing cells past the
    // last styled span still match the card (Paragraph leaves them
    // untouched, and the outer fill in `render_block_with_selection`
    // can be cleared by intermediate widget paints).
    frame.render_widget(
        ratatui::widgets::Block::default()
            .style(ratatui::style::Style::default().bg(crate::ui::palette::block_body_bg())),
        chunks[idx],
    );
    // Pan only the text of the cursor's block; the chrome and the
    // response stay put.
    let request_left = if selected { view.body_left } else { 0 };
    frame.render_widget(
        Paragraph::new(request_lines).scroll((0, request_left)),
        chunks[idx],
    );
    idx += 1;
    if closer_height > 0 {
        render_fence_closer_row(frame, chunks[idx], b, view.marks);
        idx += 1;
    }

    if response_height > 0 {
        let panel_chunk = chunks[idx];
        let mut y = panel_chunk.y;
        let row = |y: u16| Rect {
            x: panel_chunk.x,
            y,
            width: panel_chunk.width,
            height: 1,
        };
        let tab_bar_rect = row(y);
        y = y.saturating_add(1);
        let separator_rect = row(y);
        y = y.saturating_add(1);
        let used = y.saturating_sub(panel_chunk.y);
        let content_rect = Rect {
            x: panel_chunk.x,
            y,
            width: panel_chunk.width,
            height: panel_chunk.height.saturating_sub(used),
        };
        // Subtle background tint over the whole response panel when
        // the cursor is parked there — without this nothing changes
        // visually as `j` walks into the panel, so users think the
        // motion didn't do anything. The tint is dim enough to leave
        // text readable but distinct from the editor background.
        if cursor_in_result {
            paint_panel_focus_bg(frame, panel_chunk);
        }
        render_result_tab_bar_for(
            frame,
            tab_bar_rect,
            view.result_tab,
            None, /* http never multi-statement */
            "http",
        );
        render_result_separator(frame, separator_rect);
        response::render_http_response_panel(frame, content_rect, b, view.result_tab);
        // Hint paragraph at the bottom of the panel: tells the user
        // they can `<CR>` for the full body. Painted last so it
        // overwrites whatever the body lines wrote on the bottom row.
        if cursor_in_result {
            paint_panel_focus_hint(frame, panel_chunk);
        }
    }
}

pub(crate) fn method_color(method: &str) -> Color {
    match method {
        "GET" => Color::Green,
        "POST" => Color::Blue,
        "PUT" => Color::Rgb(0xff, 0xa5, 0x00),
        "PATCH" => Color::Yellow,
        "DELETE" => Color::Red,
        "HEAD" => Color::Magenta,
        _ => Color::Gray,
    }
}

#[cfg(test)]
mod tests;
