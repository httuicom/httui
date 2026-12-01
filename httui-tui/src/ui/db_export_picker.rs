//! Compact popup that lists DB export formats (CSV / JSON / Markdown
//! / INSERT) so the user can copy a SELECT result to the clipboard
//! without leaving the editor. Triggered by the `gx` chord on a DB
//! block that has rows; navigated with `j`/`k` (or arrows / Ctrl-n/p);
//! `Enter` copies, `Esc`/`Ctrl-C` close.
//!
//! Visual: a small bordered box anchored above the focused block (or
//! below when there's no headroom), 4 rows of body + 1 row of footer
//! chrome — same rendering style as the other block popups.
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::Style,
    text::{Line, Span},
    widgets::{List, ListItem, ListState, Paragraph},
    Frame,
};

use crate::app::DbExportPickerState;
use crate::ui::BlockAnchor;

pub fn render(
    frame: &mut Frame,
    editor_area: Rect,
    state: &DbExportPickerState,
    anchor: Option<BlockAnchor>,
) {
    let popup = compute_popup_rect(editor_area, state, anchor);
    let bg_style = Style::default()
        .bg(crate::ui::palette::popup_bg())
        .fg(crate::ui::palette::foreground());

    crate::ui::modal_frame::fill_panel(frame, popup);

    let title = format!(" Export · {}/{} ", state.selected + 1, state.formats.len());
    let outer = crate::ui::modal_frame::modal_block(title);
    let inner = outer.inner(popup);
    frame.render_widget(outer, popup);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(1), Constraint::Length(1)])
        .split(inner);
    let body_area = chunks[0];
    let footer_area = chunks[1];

    let items: Vec<ListItem> = state
        .formats
        .iter()
        .map(|f| {
            ListItem::new(Line::from(vec![Span::styled(
                f.label().to_string(),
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
    list_state.select(Some(
        state.selected.min(state.formats.len().saturating_sub(1)),
    ));
    frame.render_stateful_widget(list, body_area, &mut list_state);

    let footer =
        crate::ui::modal_frame::hint_line_fit(crate::ui::modal_hints::DB_EXPORT, footer_area.width);
    frame.render_widget(Paragraph::new(footer).style(bg_style), footer_area);
}

/// Compute the popup rect. Width fits the footer, which is wider than
/// the longest label ("INSERT statements"), kept inside the block's
/// pane; height fits the 4 formats + footer + borders. Aligned with
/// the block's left edge, preferring the slot above; below or centered
/// when there's no room.
fn compute_popup_rect(
    area: Rect,
    state: &DbExportPickerState,
    anchor: Option<BlockAnchor>,
) -> Rect {
    const MIN_WIDTH: u16 = 26;
    let n_items = state.formats.len() as u16;
    let height = n_items + 3; // top border + footer + bottom border

    let width =
        crate::ui::modal_frame::popup_width(MIN_WIDTH, crate::ui::modal_hints::DB_EXPORT, area);
    let (x, y) = match anchor {
        Some(a) => {
            let max_x = area.x + area.width.saturating_sub(width);
            let x = (area.x + 2).min(max_x);
            let above_y = a.screen_top.checked_sub(height);
            let below_y = a.screen_top.saturating_add(a.height);
            let fits_below = below_y.saturating_add(height) <= area.y.saturating_add(area.height);
            let y = match (above_y, fits_below) {
                (Some(top), _) if top >= area.y => top,
                (_, true) => below_y,
                (Some(top), false) => top,
                (None, false) => area.y,
            };
            (x, y)
        }
        None => {
            let x = area.x + (area.width.saturating_sub(width)) / 2;
            let y = area.y + 3u16.min(area.height.saturating_sub(height));
            (x, y)
        }
    };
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
    use crate::app::BlockExportFormat;
    use ratatui::{backend::TestBackend, Terminal};

    fn draw(w: u16, anchor: Option<BlockAnchor>) -> Vec<String> {
        let state = DbExportPickerState::new(0, BlockExportFormat::DB_FORMATS);
        let mut t = Terminal::new(TestBackend::new(w, 20)).unwrap();
        t.draw(|f| render(f, f.area(), &state, anchor)).unwrap();
        let buf = t.backend().buffer().clone();
        (0..20)
            .map(|y| (0..w).map(|x| buf[(x, y)].symbol()).collect())
            .collect()
    }

    #[test]
    fn the_popup_is_wide_enough_for_its_whole_footer() {
        let anchor = BlockAnchor {
            screen_top: 12,
            height: 3,
        };
        let rows = draw(60, Some(anchor));
        let footer = rows.iter().find(|r| r.contains("j/k move")).unwrap();
        assert!(footer.contains("Enter copy  Esc/q close"), "{footer}");
        assert!(rows[5].contains("Export"), "above the block: {rows:#?}");
        assert!(rows.iter().any(|r| r.contains("INSERT statements")));
    }

    #[test]
    fn a_narrow_pane_drops_trailing_hints_whole() {
        let rows = draw(30, None);
        let footer = rows.iter().find(|r| r.contains("j/k move")).unwrap();
        assert!(footer.contains("Enter copy"), "{footer}");
        assert!(!footer.contains("Esc"), "partial hint dropped: {footer}");
    }
}
