//! Settings → Keymaps renderer: an ACTION / STANDARD / VIM table grouped
//! by category, and a detail panel for the selected row. Pure over a
//! [`KeymapsView`] so it renders against a `TestBackend` without an App.
//!
//! Labels are cut before keys: the binding columns keep their width and
//! the label column takes what is left.

use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph},
    Frame,
};

use crate::input::apply::settings_keymaps_view::{Cell, DetailView, KeymapRow, RowView};
use crate::input::registry::Profile;
use crate::ui::palette;

/// Everything the Keymaps section draws, resolved from the app.
#[derive(Debug, Clone)]
pub struct KeymapsView {
    pub rows: Vec<RowView>,
    pub cursor: usize,
    pub column: Profile,
    pub detail: DetailView,
    pub search: String,
    pub searching: bool,
    /// The profile a binding is being recorded for.
    pub capturing: Option<Profile>,
}

const KEY_MIN: usize = 8;
/// Past this a key column stops growing and long lists end in `+N`,
/// so a few long built-in lists don't push every row apart.
const KEY_MAX: usize = 24;
const LABEL_MIN: usize = 8;
/// Columns the label keeps before the key columns grow past
/// [`KEY_MIN`] to fit every alternate.
const LABEL_KEEP: usize = 28;
/// Rows under the list: separator, title, config line, status.
const DETAIL_HEIGHT: u16 = 4;

pub fn render(frame: &mut Frame, area: Rect, view: &KeymapsView) {
    let detail_h = if area.height > DETAIL_HEIGHT + 3 {
        DETAIL_HEIGHT
    } else {
        0
    };
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Min(1),
            Constraint::Length(detail_h),
        ])
        .split(area);
    let key_w = key_width(&view.rows, area.width);
    frame.render_widget(
        Paragraph::new(header_line(view.column, key_w, area.width)),
        chunks[0],
    );
    render_rows(frame, chunks[1], view, key_w);
    if detail_h > 0 {
        render_detail(frame, chunks[2], &view.detail);
    }
}

/// `/ search: text` for the right of the tab strip.
pub fn search_spans(view: &KeymapsView) -> Vec<Span<'static>> {
    if view.search.is_empty() && !view.searching {
        return vec![Span::styled(
            "/ search",
            Style::default().fg(palette::muted()),
        )];
    }
    let caret = if view.searching { "_" } else { "" };
    vec![
        Span::styled("/ search: ", Style::default().fg(palette::muted())),
        Span::styled(
            format!("{}{caret}", view.search),
            Style::default()
                .fg(palette::amber())
                .add_modifier(Modifier::BOLD),
        ),
    ]
}

fn cell_text(cell: &Cell, width: usize) -> String {
    match cell {
        Cell::Keys(keys) => keys_text(keys, width),
        Cell::Unbound => "—".into(),
        Cell::NotAvailable => "n/a".into(),
    }
}

/// Every key joined with `, ` when that fits `width`; otherwise the
/// keys that fit (at least the first) and `+N` for the rest.
fn keys_text(keys: &[String], width: usize) -> String {
    let all = keys.join(", ");
    if all.chars().count() <= width {
        return all;
    }
    let mut shown = keys[0].clone();
    let mut n = 1;
    while n + 1 < keys.len() {
        let next = format!("{shown}, {}", keys[n]);
        let rest = format!(" +{}", keys.len() - n - 1);
        if next.chars().count() + rest.chars().count() > width {
            break;
        }
        shown = next;
        n += 1;
    }
    format!("{shown} +{}", keys.len() - n)
}

/// Wide enough for the longest cell with every alternate, up to
/// [`KEY_MAX`] and as long as the label keeps [`LABEL_KEEP`] columns
/// of a `width`-wide table.
fn key_width(rows: &[RowView], width: u16) -> usize {
    let wanted = rows
        .iter()
        .filter(|r| !matches!(r.row, KeymapRow::Header { .. }))
        .flat_map(|r| [&r.std, &r.vim])
        .map(|c| cell_text(c, usize::MAX).chars().count())
        .max()
        .unwrap_or(KEY_MIN);
    let room = usize::from(width).saturating_sub(2 + 2 * 2 + 2 + LABEL_KEEP) / 2;
    wanted.min(room).clamp(KEY_MIN, KEY_MAX)
}

/// Label column width for a row of `width` cells: indent 2, two key
/// columns with a 2-cell gap each, and the change mark.
fn label_width(width: u16, key_w: usize) -> usize {
    usize::from(width)
        .saturating_sub(2 + 2 * (key_w + 2) + 2)
        .max(LABEL_MIN)
}

/// `s` cut to `width` columns with an ellipsis, padded to `width`.
fn fit(s: &str, width: usize) -> String {
    let n = s.chars().count();
    if n <= width {
        return format!("{s}{}", " ".repeat(width - n));
    }
    let mut out: String = s.chars().take(width.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn header_line(column: Profile, key_w: usize, width: u16) -> Line<'static> {
    let style_for = |p: Profile| {
        if p == column {
            Style::default()
                .fg(palette::accent())
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(palette::muted())
        }
    };
    let label_w = label_width(width, key_w);
    Line::from(vec![
        Span::styled(
            format!("  {}  ", fit("ACTION", label_w)),
            Style::default().fg(palette::muted()),
        ),
        Span::styled(fit("STANDARD", key_w), style_for(Profile::Standard)),
        Span::raw("  "),
        Span::styled(fit("VIM", key_w), style_for(Profile::Vim)),
    ])
}

fn render_rows(frame: &mut Frame, area: Rect, view: &KeymapsView, key_w: usize) {
    if view.rows.is_empty() {
        let line = Line::from(Span::styled(
            "  No action matches the search",
            Style::default().fg(palette::muted()),
        ));
        frame.render_widget(Paragraph::new(line), area);
        return;
    }
    let visible = area.height as usize;
    let cursor = view.cursor.min(view.rows.len() - 1);
    let top = crate::ui::settings_page::scroll_offset(cursor, visible, view.rows.len());
    let lines: Vec<Line> = view
        .rows
        .iter()
        .enumerate()
        .skip(top)
        .take(visible)
        .map(|(i, r)| row_line(r, view, key_w, area.width, i == cursor))
        .collect();
    frame.render_widget(Paragraph::new(lines), area);
}

fn row_line(
    r: &RowView,
    view: &KeymapsView,
    key_w: usize,
    width: u16,
    selected: bool,
) -> Line<'static> {
    let label_w = label_width(width, key_w);
    let marker = if selected { "▸ " } else { "  " };
    if let KeymapRow::Header {
        collapsed, count, ..
    } = r.row
    {
        let fold = if collapsed { "▸" } else { "▾" };
        let text = if collapsed {
            format!("{fold} {} ({count})", r.label)
        } else {
            format!("{fold} {}", r.label)
        };
        let style = Style::default()
            .fg(palette::accent())
            .add_modifier(Modifier::BOLD);
        return finish(vec![Span::styled(text, style)], selected, width);
    }
    let readonly = matches!(r.row, KeymapRow::Builtin(_));
    let base = if readonly {
        Style::default().fg(palette::muted())
    } else {
        Style::default().fg(palette::foreground())
    };
    let cell_span = |p: Profile, cell: &Cell| {
        let mut text = cell_text(cell, key_w);
        let mut style = match cell {
            Cell::Keys(..) if !readonly => Style::default().fg(palette::secondary()),
            _ => Style::default().fg(palette::muted()),
        };
        if selected && p == view.column {
            if view.capturing == Some(p) {
                text = "…".into();
                style = Style::default().fg(palette::amber());
            }
            style = style.add_modifier(Modifier::BOLD | Modifier::UNDERLINED);
        }
        Span::styled(fit(&text, key_w), style)
    };
    let mark = if r.changed { " ●" } else { "  " };
    let spans = vec![
        Span::styled(format!("{marker}{}  ", fit(&r.label, label_w)), base),
        cell_span(Profile::Standard, &r.std),
        Span::raw("  "),
        cell_span(Profile::Vim, &r.vim),
        Span::styled(mark, Style::default().fg(palette::amber())),
    ];
    finish(spans, selected, width)
}

/// The selected row takes the shared highlight across its width; its
/// spans keep their modifiers (the active column stays underlined).
fn finish(mut spans: Vec<Span<'static>>, selected: bool, width: u16) -> Line<'static> {
    if !selected {
        return Line::from(spans);
    }
    let used: usize = spans.iter().map(|s| s.content.chars().count()).sum();
    spans.push(Span::raw(
        " ".repeat(usize::from(width).saturating_sub(used)),
    ));
    let spans = spans
        .into_iter()
        .map(|s| {
            let mods = s.style.add_modifier;
            Span::styled(s.content, Style::default().add_modifier(mods))
        })
        .collect::<Vec<_>>();
    Line::from(spans).style(crate::ui::modal_frame::selected_row())
}

fn render_detail(frame: &mut Frame, area: Rect, d: &DetailView) {
    let block = Block::default()
        .borders(Borders::TOP)
        .border_style(Style::default().fg(palette::border()));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let w = usize::from(inner.width).saturating_sub(1);
    let status_style = if d.status_error {
        Style::default().fg(palette::error())
    } else {
        Style::default().fg(palette::amber())
    };
    let lines = vec![
        Line::from(Span::styled(
            fit(&d.title, w),
            Style::default().fg(palette::foreground()),
        )),
        Line::from(Span::styled(
            fit(&d.config, w),
            Style::default().fg(palette::secondary()),
        )),
        Line::from(Span::styled(fit(&d.status, w), status_style)),
    ];
    frame.render_widget(Paragraph::new(lines), inner);
}

#[cfg(test)]
#[path = "settings_keymaps_tests.rs"]
mod tests;
