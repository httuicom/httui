//! Compact popup that lists environments so the user can swap the
//! active one without leaving the editor. Triggered by `gE`;
//! navigated with `j`/`k` or arrows; `Enter` activates, `Esc`/
//! `Ctrl-C` close.
//!
//! Visual: a small bordered box as wide as its footer, centered
//! horizontally and floated near the top. Envs are global state —
//! there's no source block to anchor to, so we always center.
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Style},
    text::{Line, Span},
    widgets::{List, ListItem, ListState, Paragraph},
    Frame,
};

use crate::app::EnvironmentPickerState;

/// Maximum body rows shown at once. The list scrolls past this via
/// `ListState`'s built-in selection-aware offset.
const MAX_VISIBLE_ROWS: usize = 12;

pub fn render(frame: &mut Frame, editor_area: Rect, state: &EnvironmentPickerState) {
    let popup = compute_popup_rect(frame.area(), editor_area, state);
    let bg_style = Style::default()
        .bg(crate::ui::palette::popup_bg())
        .fg(crate::ui::palette::foreground());

    crate::ui::modal_frame::fill_panel(frame, popup);

    let title = format!(
        " Pick environment · {}/{} ",
        state.selected + 1,
        state.entries.len()
    );
    let outer = crate::ui::modal_frame::modal_block(title);
    let inner = outer.inner(popup);
    frame.render_widget(outer, popup);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(1), Constraint::Length(1)])
        .split(inner);
    let body_area = chunks[0];
    let footer_area = chunks[1];

    // Build list items: name in white; the active env gets a leading
    // `●` glyph in magenta (matches the status-bar chip color).
    let items: Vec<ListItem> = state
        .entries
        .iter()
        .map(|e| {
            let is_active = state.active_id.as_deref() == Some(e.id.as_str());
            let marker = if is_active { "● " } else { "  " };
            ListItem::new(Line::from(vec![
                Span::styled(
                    marker,
                    Style::default()
                        .bg(crate::ui::palette::popup_bg())
                        .fg(Color::LightMagenta),
                ),
                Span::styled(
                    e.name.clone(),
                    Style::default()
                        .bg(crate::ui::palette::popup_bg())
                        .fg(crate::ui::palette::foreground()),
                ),
            ]))
        })
        .collect();
    let list = List::new(items)
        .style(bg_style)
        .highlight_style(crate::ui::modal_frame::selected_row());
    let mut list_state = ListState::default();
    list_state.select(Some(
        state.selected.min(state.entries.len().saturating_sub(1)),
    ));
    frame.render_stateful_widget(list, body_area, &mut list_state);

    let footer = crate::ui::modal_frame::hint_line_fit(
        crate::ui::modal_hints::ENV_PICKER,
        footer_area.width,
    );
    frame.render_widget(Paragraph::new(footer).style(bg_style), footer_area);
}

/// Width fits the longest env name and the footer (at least 30, at
/// most the screen); height is `min(envs, MAX_VISIBLE_ROWS) + chrome`.
/// Centered over the editor; vertically dropped 3 rows below its top
/// so the popup feels like an overlay, not a modal taking over.
fn compute_popup_rect(screen: Rect, area: Rect, state: &EnvironmentPickerState) -> Rect {
    const PADDING: u16 = 6; // borders + spacing + marker glyph
    let longest = state
        .entries
        .iter()
        .map(|e| e.name.chars().count())
        .max()
        .unwrap_or(20) as u16;
    let width = crate::ui::modal_frame::popup_width(
        longest.saturating_add(PADDING).max(30),
        crate::ui::modal_hints::ENV_PICKER,
        screen,
    );
    let visible = state.entries.len().min(MAX_VISIBLE_ROWS) as u16;
    let height = visible + 3; // top border + footer + bottom border

    let x = crate::ui::modal_frame::centered_x(area, screen, width);
    let y = area.y + 3u16.min(area.height.saturating_sub(height));
    Rect {
        x,
        y,
        width,
        height,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::EnvironmentEntry;
    use ratatui::{backend::TestBackend, Terminal};

    fn state(names: &[&str]) -> EnvironmentPickerState {
        EnvironmentPickerState {
            entries: names
                .iter()
                .map(|n| EnvironmentEntry {
                    id: format!("id-{n}"),
                    name: (*n).to_string(),
                })
                .collect(),
            selected: 0,
            active_id: Some("id-dev".into()),
        }
    }

    fn draw(w: u16, editor: Rect, s: &EnvironmentPickerState) -> Vec<String> {
        let mut t = Terminal::new(TestBackend::new(w, 25)).unwrap();
        t.draw(|f| render(f, editor, s)).unwrap();
        let buf = t.backend().buffer().clone();
        (0..25)
            .map(|y| (0..w).map(|x| buf[(x, y)].symbol().to_string()).collect())
            .collect()
    }

    #[test]
    fn beside_the_sidebar_at_80_cols_the_whole_footer_shows() {
        let rows = draw(80, Rect::new(30, 1, 50, 22), &state(&["dev", "prod"]));
        let footer = rows.iter().find(|r| r.contains("j/k move")).unwrap();
        assert!(footer.contains("Enter activate  Esc/q close"), "{footer}");
        assert!(rows.iter().any(|r| r.contains("● dev")), "{rows:#?}");
    }

    #[test]
    fn a_narrow_screen_drops_trailing_hints_whole() {
        let rows = draw(36, Rect::new(0, 1, 36, 22), &state(&["dev"]));
        let footer = rows.iter().find(|r| r.contains("j/k move")).unwrap();
        assert!(footer.contains("1-9 pick"), "{footer}");
        assert!(!footer.contains("Enter"), "partial hint dropped: {footer}");
    }
}
