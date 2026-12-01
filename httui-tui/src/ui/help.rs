//! Keymap help modal — every binding of the active profile, grouped by
//! registry category, with the user's remaps applied. Built-in keys
//! (vim grammar, sidebar, dialogs) follow each group, dimmed.
//! `j`/`k` move the highlight, `Esc` / `q` close.

use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
    Frame,
};

use crate::input::registry::keymap::Keymap;
use crate::input::registry::seq::{display_seq, parse_seq};
use crate::input::registry::{builtins, entries, Category, Profile};

/// Widest the key column grows before keys are cut.
const KEY_COL_MAX: usize = 26;

/// One line of the help body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HelpRow {
    Header(&'static str),
    Binding {
        keys: String,
        label: &'static str,
        /// The entry's description; for a built-in key, also why it is
        /// not remappable.
        desc: String,
        builtin: bool,
    },
}

/// Highlight position, clamped to the rows the modal opened with.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HelpState {
    pub cursor: usize,
    pub total: usize,
}

impl HelpState {
    /// Opens on the first binding, below the first category header.
    pub fn new(total: usize) -> Self {
        Self {
            cursor: usize::from(total > 1),
            total,
        }
    }

    pub fn step(&mut self, delta: i64) {
        let last = self.total.saturating_sub(1) as i64;
        self.cursor = (self.cursor as i64 + delta).clamp(0, last.max(0)) as usize;
    }
}

/// The help body for `profile`: registry entries with a binding, then
/// the built-in keys of the same category. Cmd chords are listed only
/// when `cmd_keys` says the terminal can deliver them.
pub fn help_rows(keymap: &Keymap, profile: Profile, cmd_keys: bool) -> Vec<HelpRow> {
    let mut rows = Vec::new();
    for cat in Category::ALL {
        let mut group: Vec<HelpRow> = Vec::new();
        for (idx, e) in entries().iter().enumerate() {
            if e.category != cat || !e.available(profile) {
                continue;
            }
            let keys: Vec<String> = keymap
                .bound(profile)
                .iter()
                .filter(|b| b.entry == idx && (cmd_keys || !b.seq.iter().any(|k| k.cmd)))
                .map(|b| display_seq(&b.seq))
                .collect();
            if !keys.is_empty() {
                group.push(HelpRow::Binding {
                    keys: keys.join(" / "),
                    label: e.label,
                    desc: e.desc.to_string(),
                    builtin: false,
                });
            }
        }
        for b in builtins().iter().filter(|b| b.category == cat) {
            let keys: Vec<String> = b
                .keys(profile)
                .iter()
                .map(|k| parse_seq(k).map_or_else(|| (*k).to_string(), |s| display_seq(&s)))
                .collect();
            if !keys.is_empty() {
                group.push(HelpRow::Binding {
                    keys: keys.join(" "),
                    label: b.label,
                    desc: format!("{} — {}", b.desc, b.why),
                    builtin: true,
                });
            }
        }
        if !group.is_empty() {
            rows.push(HelpRow::Header(cat.label()));
            rows.extend(group);
        }
    }
    rows
}

pub fn render(
    frame: &mut Frame,
    editor_area: Rect,
    state: &HelpState,
    keymap: &Keymap,
    profile: Profile,
    cmd_keys: bool,
    title_key: &str,
) {
    let popup = compute_popup_rect(editor_area);
    let bg_style = Style::default()
        .bg(crate::ui::palette::popup_bg())
        .fg(crate::ui::palette::foreground());
    crate::ui::modal_frame::fill_panel(frame, popup);
    let title = if title_key.is_empty() {
        " Keymap help ".to_string()
    } else {
        format!(" Keymap help · {title_key} ")
    };
    let outer = crate::ui::modal_frame::modal_block(title.as_str());
    let inner = outer.inner(popup);
    frame.render_widget(outer, popup);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(1),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .split(inner);
    let (body, desc_area, footer_area) = (chunks[0], chunks[1], chunks[2]);

    let rows = help_rows(keymap, profile, cmd_keys);
    let key_w = rows
        .iter()
        .filter_map(|r| match r {
            HelpRow::Binding { keys, .. } => Some(keys.chars().count()),
            HelpRow::Header(_) => None,
        })
        .max()
        .unwrap_or(8)
        .min(KEY_COL_MAX);
    let visible = body.height as usize;
    let cursor = state.cursor.min(rows.len().saturating_sub(1));
    let top = crate::ui::settings_page::scroll_offset(cursor, visible, rows.len());
    let lines: Vec<Line> = rows
        .iter()
        .enumerate()
        .skip(top)
        .take(visible)
        .map(|(i, row)| row_line(row, key_w, i == cursor, body.width))
        .collect();
    frame.render_widget(Paragraph::new(lines).style(bg_style), body);

    let desc = match rows.get(cursor) {
        Some(HelpRow::Binding { desc, .. }) => {
            fit(desc, usize::from(desc_area.width).saturating_sub(2))
        }
        _ => String::new(),
    };
    let desc_line = Line::from(Span::styled(
        format!("  {desc}"),
        Style::default().fg(crate::ui::palette::muted()),
    ));
    frame.render_widget(Paragraph::new(desc_line).style(bg_style), desc_area);

    let footer =
        crate::ui::modal_frame::hint_line_fit(crate::ui::modal_hints::HELP, footer_area.width);
    frame.render_widget(Paragraph::new(footer).style(bg_style), footer_area);
}

fn row_line(row: &HelpRow, key_w: usize, selected: bool, width: u16) -> Line<'static> {
    let line = match row {
        HelpRow::Header(title) => Line::from(Span::styled(
            format!("  {title}"),
            Style::default()
                .fg(crate::ui::palette::accent())
                .add_modifier(Modifier::BOLD),
        )),
        HelpRow::Binding {
            keys,
            label,
            builtin,
            ..
        } => {
            let keys = fit(keys, key_w);
            let pad = key_w.saturating_sub(keys.chars().count());
            let (key_style, label_style) = if *builtin {
                let dim = Style::default().fg(crate::ui::palette::muted());
                (dim, dim)
            } else {
                (
                    Style::default()
                        .fg(crate::ui::palette::popup_border_accent())
                        .add_modifier(Modifier::BOLD),
                    Style::default().fg(crate::ui::palette::foreground()),
                )
            };
            Line::from(vec![
                Span::styled(format!("    {keys}{:pad$}  ", ""), key_style),
                Span::styled(label.to_string(), label_style),
            ])
        }
    };
    if !selected {
        return line;
    }
    let used: usize = line.spans.iter().map(|s| s.content.chars().count()).sum();
    let mut spans: Vec<Span<'static>> = line
        .spans
        .into_iter()
        .map(|s| Span::raw(s.content))
        .collect();
    spans.push(Span::raw(
        " ".repeat(usize::from(width).saturating_sub(used)),
    ));
    Line::from(spans).style(crate::ui::modal_frame::selected_row())
}

/// `s` cut to `width` columns with an ellipsis.
fn fit(s: &str, width: usize) -> String {
    if s.chars().count() <= width {
        return s.to_string();
    }
    let mut out: String = s.chars().take(width.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// A roomy box centered horizontally, floated 2 rows below the editor
/// top, as tall as the editor allows.
fn compute_popup_rect(area: Rect) -> Rect {
    let height = area.height.saturating_sub(4).max(10).min(area.height);
    let width = 76u16.min(area.width.saturating_sub(2));
    let x = area.x + area.width.saturating_sub(width) / 2;
    let y = area.y + 2u16.min(area.height.saturating_sub(height));
    Rect {
        x,
        y,
        width,
        height,
    }
}

#[cfg(test)]
#[path = "help_tests.rs"]
mod tests;
