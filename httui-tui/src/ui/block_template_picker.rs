//! Block-template picker listing the `BlockTemplate::ALL` set. Centered
//! over the editor for `gN` / `/`; beside the sidebar's cursor row when
//! `n` opened it there. j/k or arrows navigate, Enter creates, Esc closes.

use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::Style,
    text::{Line, Span},
    widgets::{List, ListItem, ListState, Paragraph},
    Frame,
};

use crate::app::{BlockTemplate, BlockTemplatePickerState};

const MAX_VISIBLE_ROWS: usize = 12;

pub fn render(
    frame: &mut Frame,
    editor_area: Rect,
    state: &BlockTemplatePickerState,
    beside: Option<Rect>,
) {
    let templates = BlockTemplate::ALL;
    let bg_style = Style::default()
        .bg(crate::ui::palette::popup_bg())
        .fg(crate::ui::palette::foreground());

    let title = match state.target.as_ref() {
        Some(t) => {
            let file = t.rel_path.rsplit('/').next().unwrap_or(&t.rel_path);
            format!(" New block in {file} ")
        }
        None => format!(" New block · {}/{} ", state.selected + 1, templates.len()),
    };
    let footer_w = crate::ui::modal_frame::hints_width(crate::ui::modal_hints::BLOCK_TEMPLATES);
    let content_w = templates
        .iter()
        .map(|t| t.label.chars().count())
        .chain([title.chars().count() + 2, usize::from(footer_w)])
        .max()
        .unwrap_or(20) as u16;
    let popup = popup_rect(frame.area(), editor_area, content_w + 2, beside);
    crate::ui::modal_frame::fill_panel(frame, popup);
    let outer = crate::ui::modal_frame::modal_block(title);
    let inner = outer.inner(popup);
    frame.render_widget(outer, popup);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(1), Constraint::Length(1)])
        .split(inner);
    let body_area = chunks[0];
    let footer_area = chunks[1];

    let items: Vec<ListItem> = templates
        .iter()
        .map(|t| {
            ListItem::new(Line::from(vec![Span::styled(
                t.label,
                Style::default()
                    .bg(crate::ui::palette::popup_bg())
                    .fg(crate::ui::palette::foreground()),
            )]))
        })
        .collect();
    let list = List::new(items)
        .style(bg_style)
        .highlight_style(crate::ui::modal_frame::selected_row());
    let mut list_state = ListState::default();
    list_state.select(Some(state.selected.min(templates.len().saturating_sub(1))));
    frame.render_stateful_widget(list, body_area, &mut list_state);

    let footer = crate::ui::modal_frame::hint_line_fit(
        crate::ui::modal_hints::BLOCK_TEMPLATES,
        footer_area.width,
    );
    frame.render_widget(Paragraph::new(footer).style(bg_style), footer_area);
}

/// Centered over the editor, or — given the sidebar row the picker was
/// opened from — just right of it with the first entry on that row,
/// kept inside the screen.
fn popup_rect(screen: Rect, editor_area: Rect, width: u16, beside: Option<Rect>) -> Rect {
    let rows = BlockTemplate::ALL.len().min(MAX_VISIBLE_ROWS) as u16;
    let height = rows + 3;
    let width = width.max(28).min(screen.width.saturating_sub(2));
    let (x, y) = match beside {
        Some(row) => (row.x.saturating_add(row.width), row.y.saturating_sub(1)),
        None => (
            editor_area.x + editor_area.width.saturating_sub(width) / 2,
            editor_area.y + 3u16.min(editor_area.height.saturating_sub(height)),
        ),
    };
    let max_x = screen.x + screen.width.saturating_sub(width);
    let max_y = screen.y + screen.height.saturating_sub(height);
    Rect {
        x: x.min(max_x),
        y: y.min(max_y),
        width,
        height,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::BlockInsertTarget;
    use ratatui::{backend::TestBackend, Terminal};

    fn draw(state: &BlockTemplatePickerState, beside: Option<Rect>) -> Vec<String> {
        let mut t = Terminal::new(TestBackend::new(100, 20)).unwrap();
        t.draw(|f| render(f, Rect::new(30, 0, 70, 20), state, beside))
            .unwrap();
        let buf = t.backend().buffer().clone();
        (0..20)
            .map(|y| (0..100).map(|x| buf[(x, y)].symbol().to_string()).collect())
            .collect()
    }

    #[test]
    fn from_the_sidebar_it_opens_beside_the_cursor_row() {
        let state = BlockTemplatePickerState {
            selected: 0,
            target: Some(BlockInsertTarget {
                rel_path: "runbooks/teste.md".into(),
                after_block: None,
            }),
        };
        let rows = draw(&state, Some(Rect::new(0, 6, 30, 1)));
        assert!(rows[5].contains("New block in teste.md"), "{rows:#?}");
        assert_eq!(rows[5].find('╭'), Some(30), "right of the sidebar");
        assert!(rows[6].contains("HTTP"), "first entry on the cursor row");
        let footer = rows.iter().find(|r| r.contains("j/k move")).unwrap();
        assert!(footer.contains("Esc/q close"), "footer fits: {footer}");
    }

    #[test]
    fn a_narrow_screen_drops_trailing_hints_whole() {
        let mut t = Terminal::new(TestBackend::new(30, 12)).unwrap();
        let state = BlockTemplatePickerState::new();
        t.draw(|f| render(f, f.area(), &state, None)).unwrap();
        let buf = t.backend().buffer().clone();
        let footer: String = (0..12)
            .map(|y| (0..30).map(|x| buf[(x, y)].symbol()).collect::<String>())
            .find(|r| r.contains("j/k move"))
            .unwrap();
        assert!(footer.contains("Enter insert"), "{footer}");
        assert!(!footer.contains("Esc"), "partial hint dropped: {footer}");
    }

    #[test]
    fn near_the_bottom_it_stays_on_screen_and_otherwise_centers() {
        let state = BlockTemplatePickerState::new();
        let rows = draw(&state, Some(Rect::new(0, 19, 30, 1)));
        assert!(rows[19].contains('╰'), "bottom border kept on screen");
        let centered = draw(&state, None);
        assert!(centered[3].contains("New block · 1/3"), "{centered:#?}");
        assert!(
            centered[3].find('╭').unwrap() > 40,
            "centered over the editor"
        );
    }
}
