//! The look every modal and popup shares: one panel background, a
//! rounded border in the border color with the title in the accent,
//! the sidebar's selected-row highlight, and key hints styled like the
//! BLOCKS status bar.

use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
    text::Line,
    widgets::{Block, BorderType, Borders},
    Frame,
};

use crate::ui::palette;

/// Text on the modal panel.
pub fn panel_style() -> Style {
    Style::default()
        .bg(palette::popup_bg())
        .fg(palette::foreground())
}

/// Blank `area` onto the panel background. Each cell is reset first:
/// `set_style` patches, so a modifier left by the pane underneath (an
/// underlined tab) would otherwise survive on the blank cell.
pub fn fill_panel(frame: &mut Frame, area: Rect) {
    let style = panel_style();
    let buf = frame.buffer_mut();
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            if let Some(cell) = buf.cell_mut((x, y)) {
                cell.reset();
                cell.set_symbol(" ");
                cell.set_style(style);
            }
        }
    }
}

/// The frame of a modal titled `title`.
pub fn modal_block<'a>(title: impl Into<Line<'a>>) -> Block<'a> {
    Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(
            Style::default()
                .fg(palette::border())
                .bg(palette::popup_bg()),
        )
        .title(title)
        .title_style(
            Style::default()
                .fg(palette::accent())
                .add_modifier(Modifier::BOLD),
        )
        .style(panel_style())
}

/// The selected row of a focused list: the sidebar's highlight.
pub fn selected_row() -> Style {
    Style::default()
        .bg(palette::accent())
        .fg(palette::popup_bg())
        .add_modifier(Modifier::BOLD)
}

/// The selected row of a list that doesn't have focus.
pub fn selected_row_unfocused() -> Style {
    Style::default()
        .bg(palette::selection_bg())
        .fg(palette::foreground())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{backend::TestBackend, style::Color, Terminal};

    #[test]
    fn a_modal_is_a_rounded_panel_with_an_accent_title() {
        let mut t = Terminal::new(TestBackend::new(20, 4)).unwrap();
        t.draw(|f| {
            f.buffer_mut()[(5, 1)].set_symbol("x").set_style(
                Style::default()
                    .fg(Color::Red)
                    .add_modifier(Modifier::UNDERLINED),
            );
            fill_panel(f, f.area());
            f.render_widget(modal_block(" Title "), f.area());
        })
        .unwrap();
        let buf = t.backend().buffer().clone();
        assert_eq!(buf[(0, 0)].symbol(), "╭");
        assert_eq!(buf[(0, 0)].fg, palette::border());
        assert_eq!(buf[(1, 0)].symbol(), " ");
        assert_eq!(buf[(2, 0)].symbol(), "T");
        assert_eq!(buf[(2, 0)].fg, palette::accent());
        assert!(buf[(2, 0)].modifier.contains(Modifier::BOLD));
        let blank = &buf[(5, 1)];
        assert_eq!(blank.symbol(), " ");
        assert_eq!(blank.bg, palette::popup_bg());
        assert!(!blank.modifier.contains(Modifier::UNDERLINED), "reset");
    }
}
