//! Settings page renderer.
//!
//! Three-section fullscreen modal mirroring the
//! `ConnectionsPage`/`EnvsPage` layout: tab strip at the top,
//! per-section body underneath, fixed footer hint.
//!
//! Takes pre-resolved views so it stays `App`-free and unit-testable
//! against a `TestBackend`; the Keymaps section draws through
//! `crate::ui::settings_keymaps`.

use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph},
    Frame,
};

use crate::app::{SettingsPageState, SettingsSection};
use crate::input::apply::settings_page::{EditorRowView, ThemeRowView};
use crate::ui::palette;
use crate::ui::settings_keymaps::{self, KeymapsView};

pub fn render(
    frame: &mut Frame,
    area: Rect,
    state: &SettingsPageState,
    keymaps: &KeymapsView,
    theme_rows: &[ThemeRowView],
    editor_rows: &[EditorRowView],
    settings_key: &str,
) {
    crate::ui::modal_frame::fill_panel(frame, area);

    let title = if settings_key.is_empty() {
        " Settings ".to_string()
    } else {
        format!(" Settings · {settings_key} ")
    };
    let outer = crate::ui::modal_frame::modal_block(title);
    let inner = outer.inner(area);
    frame.render_widget(outer, area);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2), // tab strip
            Constraint::Min(1),    // body
            Constraint::Length(1), // footer hint
        ])
        .split(inner);
    render_tab_strip(frame, chunks[0], state.section, keymaps);
    render_body(frame, chunks[1], state, keymaps, theme_rows, editor_rows);
    render_footer(frame, chunks[2], state, keymaps);
}

fn render_tab_strip(frame: &mut Frame, area: Rect, active: SettingsSection, keymaps: &KeymapsView) {
    let mut spans: Vec<Span> = Vec::new();
    for (idx, section) in SettingsSection::ALL.iter().enumerate() {
        if idx > 0 {
            spans.push(Span::raw("  "));
        }
        let label = format!(" {} ", section.label());
        let style = if *section == active {
            Style::default()
                .fg(palette::accent())
                .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
        } else {
            Style::default().fg(palette::muted())
        };
        spans.push(Span::styled(label, style));
    }
    if active == SettingsSection::Keymaps {
        let search = settings_keymaps::search_spans(keymaps);
        let used: usize = spans
            .iter()
            .chain(search.iter())
            .map(|s| s.content.chars().count())
            .sum();
        let gap = usize::from(area.width).saturating_sub(used + 1).max(2);
        spans.push(Span::raw(" ".repeat(gap)));
        spans.extend(search);
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn render_body(
    frame: &mut Frame,
    area: Rect,
    state: &SettingsPageState,
    keymaps: &KeymapsView,
    theme_rows: &[ThemeRowView],
    editor_rows: &[EditorRowView],
) {
    let block = Block::default()
        .borders(Borders::TOP)
        .border_style(Style::default().fg(palette::border()));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    match state.section {
        SettingsSection::Keymaps => settings_keymaps::render(frame, inner, keymaps),
        SettingsSection::Theme => render_theme(frame, inner, state, theme_rows),
        SettingsSection::Editor => render_editor(frame, inner, state, editor_rows),
    }
}

fn render_editor(frame: &mut Frame, area: Rect, state: &SettingsPageState, rows: &[EditorRowView]) {
    if rows.is_empty() {
        return;
    }
    let label_width = rows
        .iter()
        .map(|r| r.label.chars().count())
        .max()
        .unwrap_or(20);
    let value_width = rows
        .iter()
        .map(|r| r.value.chars().count())
        .max()
        .unwrap_or(8)
        .max(8);
    let cursor = state.editor_cursor.min(rows.len().saturating_sub(1));

    let mut lines: Vec<Line> = Vec::with_capacity(rows.len() + 2);
    lines.push(Line::from(""));
    for (idx, row) in rows.iter().enumerate() {
        let label_pad = " ".repeat(label_width.saturating_sub(row.label.chars().count()));
        let value_pad = " ".repeat(value_width.saturating_sub(row.value.chars().count()));
        let value_style = Style::default()
            .fg(palette::amber())
            .add_modifier(Modifier::BOLD);
        let mut spans: Vec<Span<'static>> = vec![
            Span::raw("    "),
            Span::styled(row.label.clone(), Style::default().fg(palette::secondary())),
            Span::raw(label_pad),
            Span::raw("  "),
            Span::styled(row.value.clone(), value_style),
            Span::raw(value_pad),
        ];
        if !row.hint.is_empty() {
            spans.push(Span::raw("  "));
            spans.push(Span::styled(
                row.hint.clone(),
                Style::default().fg(palette::muted()),
            ));
        }
        lines.push(row_line(spans, idx == cursor, area.width));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "  Enter changes the value of a row; - steps back.",
        Style::default().fg(palette::muted()),
    )));
    frame.render_widget(Paragraph::new(lines), area);
}

fn render_theme(frame: &mut Frame, area: Rect, state: &SettingsPageState, rows: &[ThemeRowView]) {
    if rows.is_empty() {
        return;
    }
    let cursor = state.theme_cursor.min(rows.len().saturating_sub(1));
    let mut lines: Vec<Line> = Vec::with_capacity(rows.len() + 2);
    lines.push(Line::from(""));
    for (idx, row) in rows.iter().enumerate() {
        let suffix = if row.is_active { "  (active)" } else { "" };
        let label_style = if row.is_active {
            Style::default().fg(palette::accent())
        } else {
            Style::default().fg(palette::secondary())
        };
        let spans = vec![
            Span::raw("    "),
            Span::styled(row.name.clone(), label_style),
            Span::styled(suffix, Style::default().fg(palette::amber())),
        ];
        lines.push(row_line(spans, idx == cursor, area.width));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "  Per-color overrides go in `~/.config/httui/config.toml` under `[palette]`.",
        Style::default().fg(palette::muted()),
    )));
    frame.render_widget(Paragraph::new(lines), area);
}

/// A settings row; the selected one takes the shared selected-row
/// highlight across the whole row, its text in the highlight's colors.
fn row_line(spans: Vec<Span<'static>>, selected: bool, width: u16) -> Line<'static> {
    if !selected {
        return Line::from(spans);
    }
    let mut spans: Vec<Span<'static>> = spans.into_iter().map(|s| Span::raw(s.content)).collect();
    // Pad to the row's width so the highlight spans it like a list's.
    let used: usize = spans.iter().map(|s| s.content.chars().count()).sum();
    spans.push(Span::raw(
        " ".repeat(usize::from(width).saturating_sub(used)),
    ));
    Line::from(spans).style(crate::ui::modal_frame::selected_row())
}

pub(crate) fn scroll_offset(cursor: usize, visible: usize, total: usize) -> usize {
    if total <= visible {
        return 0;
    }
    let margin = (visible / 4).max(1);
    let max_scroll = total.saturating_sub(visible);
    if cursor < margin {
        0
    } else if cursor + margin >= total {
        max_scroll
    } else {
        cursor.saturating_sub(visible / 2).min(max_scroll)
    }
}

fn render_footer(frame: &mut Frame, area: Rect, state: &SettingsPageState, keymaps: &KeymapsView) {
    let hints = match (state.section, keymaps.capturing, keymaps.searching) {
        (SettingsSection::Keymaps, Some(crate::input::registry::Profile::Vim), _) => {
            crate::ui::modal_hints::KEYMAP_CAPTURE_VIM
        }
        (SettingsSection::Keymaps, Some(_), _) => crate::ui::modal_hints::KEYMAP_CAPTURE,
        (SettingsSection::Keymaps, None, true) => crate::ui::modal_hints::KEYMAP_SEARCH,
        (SettingsSection::Keymaps, None, false) => crate::ui::modal_hints::KEYMAPS,
        _ => crate::ui::modal_hints::SETTINGS,
    };
    let mut line = crate::ui::modal_frame::hint_line_fit(hints, area.width);
    if let Some(err) = state.last_error.as_deref() {
        line.spans.push(Span::raw("   "));
        line.spans.push(Span::styled(
            format!("⚠ {err}"),
            Style::default().fg(palette::error()),
        ));
    }
    frame.render_widget(Paragraph::new(line), area);
}

#[cfg(test)]
#[path = "settings_page_tests.rs"]
mod tests;
