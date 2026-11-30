//! A shell block's card in DOC view. Inside the shared chrome:
//!
//! ```text
//! command lines  (raw text while the cursor is on the block)
//! fence closer   (1 row, cursor on)
//! tab bar        (Output / Stderr / Raw, once it has run)
//! separator
//! output         (OUTPUT_ROWS)
//! ```

pub(crate) mod output;

use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
    Frame,
};

use crate::buffer::block::{BlockNode, ExecutionState};
use crate::buffer::shell_result::ShellView;
use crate::ui::palette;

use super::result_tabs::{render_result_separator, render_result_tab_bar_for};
use super::{paint_panel_focus_bg, raw_body_text, render_fence_closer_row};

/// Rows of output the card shows; `buffer::layout` reserves the same.
pub(crate) const OUTPUT_ROWS: u16 = 8;

/// The block's kind label and color everywhere a block is named.
pub(crate) const KIND_LABEL: &str = "SH";
pub(crate) fn kind_color() -> Color {
    Color::LightMagenta
}

pub(super) fn render_shell_inner(
    frame: &mut Frame,
    inner: Rect,
    b: &BlockNode,
    result_tab: crate::app::ResultPanelTab,
    selected: bool,
    cursor_in_result: bool,
    body_left: u16,
) {
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    let command = if selected {
        raw_body_text(b)
    } else {
        command_text(b).to_string()
    };
    let command_lines = command_lines(&command, b);
    let output_height = if b.cached_result.is_some() {
        2 + OUTPUT_ROWS
    } else {
        0
    };
    let closer = u16::from(selected);
    let mut constraints = vec![Constraint::Length(command_lines.len() as u16)];
    if closer > 0 {
        constraints.push(Constraint::Length(closer));
    }
    if output_height > 0 {
        constraints.push(Constraint::Length(output_height));
    }
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints(constraints)
        .split(inner);
    let left = if selected { body_left } else { 0 };
    frame.render_widget(Paragraph::new(command_lines).scroll((0, left)), chunks[0]);
    let mut idx = 1;
    if closer > 0 {
        render_fence_closer_row(frame, chunks[idx], b);
        idx += 1;
    }
    let Some(result) = b.cached_result.as_ref().filter(|_| output_height > 0) else {
        return;
    };
    let panel = chunks[idx];
    if cursor_in_result {
        paint_panel_focus_bg(frame, panel);
    }
    let row = |dy: u16| Rect {
        y: panel.y.saturating_add(dy),
        height: 1,
        ..panel
    };
    render_result_tab_bar_for(frame, row(0), result_tab, None, "shell");
    render_result_separator(frame, row(1));
    let content = Rect {
        y: panel.y.saturating_add(2),
        height: panel.height.saturating_sub(2),
        ..panel
    };
    let view = ShellView::of(result);
    let lines = output::tab_lines(&view, result_tab);
    let top = output::scroll_top(&view, lines.len(), content.height);
    frame.render_widget(Paragraph::new(lines).scroll((top, 0)), content);
}

pub(crate) fn command_text(b: &BlockNode) -> &str {
    b.params
        .get("command")
        .and_then(|v| v.as_str())
        .unwrap_or("")
}

/// The command with `{{refs}}` as chips and `#` comment lines muted.
fn command_lines(command: &str, b: &BlockNode) -> Vec<Line<'static>> {
    let error_refs = match &b.state {
        ExecutionState::Error(msg) => super::ref_highlight::parse_error_refs(msg),
        _ => Default::default(),
    };
    let mut lines: Vec<Line<'static>> = command
        .lines()
        .map(|l| {
            if l.trim_start().starts_with('#') {
                Line::from(Span::styled(
                    format!(" {l}"),
                    Style::default().fg(palette::muted()),
                ))
            } else {
                let mut spans = vec![Span::raw(" ")];
                spans.extend(super::ref_highlight::highlight_refs(l, &error_refs));
                Line::from(spans)
            }
        })
        .collect();
    if lines.is_empty() {
        lines.push(Line::from(Span::styled(
            " (empty command)",
            Style::default()
                .fg(palette::muted())
                .add_modifier(Modifier::ITALIC),
        )));
    }
    lines
}

/// ` SH  alias  ~/infra` — or a warning in place of the cwd when the
/// fence has none, since the block can't run without it.
pub(super) fn shell_header_left_spans(b: &BlockNode, bg: Style) -> Vec<Span<'static>> {
    let alias = b.alias.clone().unwrap_or_else(|| "—".into());
    let mut spans = vec![
        Span::raw(" "),
        Span::styled(
            format!(" {KIND_LABEL} "),
            Style::default()
                .bg(kind_color())
                .fg(Color::Black)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled("  ", bg),
        Span::styled(
            alias,
            bg.fg(palette::foreground()).add_modifier(Modifier::BOLD),
        ),
        Span::styled("  ", bg),
    ];
    spans.push(cwd_span(b, bg));
    spans
}

pub(crate) fn cwd_span(b: &BlockNode, bg: Style) -> Span<'static> {
    match b.params.get("cwd").and_then(|v| v.as_str()) {
        Some(cwd) => Span::styled(cwd.to_string(), bg.fg(palette::muted())),
        None => Span::styled("cwd= required", bg.fg(palette::amber())),
    }
}

/// Left: state dot and label. Right: the last run's summary, colored by
/// outcome.
pub(super) fn shell_footer_spans(
    b: &BlockNode,
    bg: Style,
    dot_color: Color,
) -> (Vec<Span<'static>>, Vec<Span<'static>>) {
    let label = match &b.state {
        ExecutionState::Running => "running",
        ExecutionState::Error(_) => "failed",
        ExecutionState::Success | ExecutionState::Cached => "done",
        ExecutionState::Idle => "ready",
    };
    let left = vec![
        Span::raw(" "),
        Span::styled("●", bg.fg(dot_color)),
        Span::styled("  ", bg),
        Span::styled(label, bg.fg(palette::secondary())),
    ];
    let right = match b.cached_result.as_ref().map(ShellView::of) {
        Some(view) if !view.running => {
            let color = if view.succeeded() {
                palette::success()
            } else {
                palette::error()
            };
            vec![Span::styled(
                format!("{} ", crate::commands::shell::summary(&view)),
                bg.fg(color),
            )]
        }
        _ => vec![Span::styled("press `r` to run ", bg.fg(palette::muted()))],
    };
    (left, right)
}

#[cfg(test)]
mod tests;
