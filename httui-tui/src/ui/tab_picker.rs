//! Tab picker (`gb`). Centered popup listing every open tab by
//! its focused leaf — a note's path or a block; j/k or arrows navigate;
//! Enter switches `tabs.active`; Esc closes.
//!
//! Same chrome as the env / template pickers — blue border to match
//! `Mode::TabPicker`'s LightBlue bg, distinguishing "switch buffer"
//! from `gE`'s "switch env" (magenta) and `gN`'s "create new"
//! (green).

use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Style},
    text::{Line, Span},
    widgets::{List, ListItem, ListState, Paragraph},
    Frame,
};

use crate::app::TabPickerState;

const MAX_VISIBLE_ROWS: usize = 14;

pub fn render(frame: &mut Frame, editor_area: Rect, state: &TabPickerState, active: usize) {
    if state.entries.is_empty() {
        return;
    }

    let popup = compute_popup_rect(frame.area(), editor_area, state);
    let bg_style = Style::default()
        .bg(crate::ui::palette::popup_bg())
        .fg(crate::ui::palette::foreground());

    crate::ui::modal_frame::fill_panel(frame, popup);

    let title = format!(
        " Pick tab · {}/{} ",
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

    // Build list items: `●` for the active tab, `*` after a note with
    // unsaved edits, `•` after a block with an unsaved draft.
    let items: Vec<ListItem> = state
        .entries
        .iter()
        .map(|e| {
            let active_marker = if e.idx == active { "● " } else { "  " };
            let dirty_marker = match e.mark {
                crate::app::TabMark::Clean => "",
                crate::app::TabMark::Dirty => " *",
                crate::app::TabMark::Draft => " •",
            };
            ListItem::new(Line::from(vec![
                Span::styled(
                    active_marker,
                    Style::default()
                        .bg(crate::ui::palette::popup_bg())
                        .fg(Color::LightBlue),
                ),
                Span::styled(
                    e.label.clone(),
                    Style::default()
                        .bg(crate::ui::palette::popup_bg())
                        .fg(crate::ui::palette::foreground()),
                ),
                Span::styled(
                    dirty_marker,
                    Style::default()
                        .bg(crate::ui::palette::popup_bg())
                        .fg(crate::ui::palette::popup_border_accent()),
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
        crate::ui::modal_hints::TAB_PICKER,
        footer_area.width,
    );
    frame.render_widget(Paragraph::new(footer).style(bg_style), footer_area);
}

/// Wide enough for the longest label and the footer (at least 40, at
/// most the screen), centered over `area`.
fn compute_popup_rect(screen: Rect, area: Rect, state: &TabPickerState) -> Rect {
    const PADDING: u16 = 8; // borders + spacing + markers
    let longest = state
        .entries
        .iter()
        .map(|e| e.label.chars().count())
        .max()
        .unwrap_or(20) as u16;
    let width = crate::ui::modal_frame::popup_width(
        longest.saturating_add(PADDING).max(40),
        crate::ui::modal_hints::TAB_PICKER,
        screen,
    );
    let visible = state.entries.len().min(MAX_VISIBLE_ROWS) as u16;
    let height = visible + 3;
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
    use crate::app::TabPickerEntry;
    use ratatui::{backend::TestBackend, Terminal};

    fn state(labels: &[&str]) -> TabPickerState {
        TabPickerState {
            entries: labels
                .iter()
                .enumerate()
                .map(|(idx, l)| TabPickerEntry {
                    idx,
                    label: (*l).to_string(),
                    mark: match idx {
                        1 => crate::app::TabMark::Dirty,
                        2 => crate::app::TabMark::Draft,
                        _ => crate::app::TabMark::Clean,
                    },
                })
                .collect(),
            selected: 0,
        }
    }

    fn draw(w: u16, editor: Rect, s: &TabPickerState) -> Vec<String> {
        let mut t = Terminal::new(TestBackend::new(w, 20)).unwrap();
        t.draw(|f| render(f, editor, s, 0)).unwrap();
        let buf = t.backend().buffer().clone();
        (0..20)
            .map(|y| (0..w).map(|x| buf[(x, y)].symbol().to_string()).collect())
            .collect()
    }

    #[test]
    fn lists_tabs_with_markers_and_the_whole_footer() {
        let rows = draw(
            80,
            Rect::new(30, 1, 50, 18),
            &state(&["a.md", "b.md", "POST req2 · api.md"]),
        );
        assert!(rows.iter().any(|r| r.contains("● a.md")), "{rows:#?}");
        assert!(rows.iter().any(|r| r.contains("b.md *")), "{rows:#?}");
        assert!(
            rows.iter().any(|r| r.contains("POST req2 · api.md •")),
            "{rows:#?}"
        );
        let footer = rows.iter().find(|r| r.contains("j/k move")).unwrap();
        assert!(footer.contains("Esc/q close"), "{footer}");
    }

    #[test]
    fn a_narrow_screen_drops_trailing_hints_whole() {
        let rows = draw(30, Rect::new(0, 1, 30, 18), &state(&["a.md"]));
        let footer = rows.iter().find(|r| r.contains("j/k move")).unwrap();
        assert!(footer.contains("Enter switch"), "{footer}");
        assert!(!footer.contains("Esc"), "partial hint dropped: {footer}");
    }

    #[test]
    fn no_tabs_paints_nothing() {
        let rows = draw(40, Rect::new(0, 0, 40, 20), &state(&[]));
        assert!(rows.iter().all(|r| r.trim().is_empty()));
    }
}
