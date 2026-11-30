//! The look every modal and popup shares: one panel background, a
//! rounded border in the border color with the title in the accent,
//! the sidebar's selected-row highlight, and key hints styled like the
//! BLOCKS status bar.

use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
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

/// A footer of key hints, painted like the BLOCKS status-bar hints:
/// the key in the secondary color, its label muted.
pub fn hint_line(hints: crate::ui::modal_hints::Hints) -> Line<'static> {
    hint_line_owned(hints.iter().map(|(k, l)| (k.to_string(), *l)))
}

/// [`hint_line`] for keys known only at runtime, such as a remappable
/// chord.
pub fn hint_line_owned(hints: impl IntoIterator<Item = (String, &'static str)>) -> Line<'static> {
    let key = Style::default().fg(palette::secondary());
    let label = Style::default().fg(palette::muted());
    let mut spans = Vec::new();
    for (i, (k, l)) in hints.into_iter().enumerate() {
        spans.push(Span::raw(if i == 0 { " " } else { "  " }));
        spans.push(Span::styled(k, key));
        spans.push(Span::styled(format!(" {l}"), label));
    }
    Line::from(spans)
}

/// The one highlight for the active item where focus is: a list's
/// selected row (modals, sidebar), a block's active sub-tab and the
/// active result tab. Lifted background, accent bold text.
pub fn selected_row() -> Style {
    active_style(palette::accent(), palette::block_active_bg())
}

fn active_style(text: ratatui::style::Color, bg: ratatui::style::Color) -> Style {
    let style = Style::default().fg(text).add_modifier(Modifier::BOLD);
    match bg {
        // A `Reset` background (terminal-native) would leave no visible
        // highlight, so the terminal's own reverse video marks it.
        ratatui::style::Color::Reset => style.add_modifier(Modifier::REVERSED),
        bg => style.bg(bg),
    }
}

/// The selected row of a list that doesn't have focus: emphasized
/// text, no fill, so only the focused list shows a highlight.
pub fn selected_row_unfocused() -> Style {
    Style::default()
        .fg(palette::foreground())
        .add_modifier(Modifier::BOLD)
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

    #[test]
    fn the_active_item_is_lifted_accent_bold_text() {
        let s = selected_row();
        assert_eq!(s.bg, Some(palette::block_active_bg()));
        assert_eq!(s.fg, Some(palette::accent()));
        assert!(s.add_modifier.contains(Modifier::BOLD));
        assert!(!s.add_modifier.contains(Modifier::REVERSED));
    }

    #[test]
    fn a_transparent_active_background_falls_back_to_reverse_video() {
        let s = active_style(Color::Cyan, Color::Reset);
        assert_eq!(s.bg, None);
        assert!(s.add_modifier.contains(Modifier::REVERSED));
        assert!(s.add_modifier.contains(Modifier::BOLD));
    }

    #[test]
    fn an_unfocused_selection_has_no_fill() {
        let s = selected_row_unfocused();
        assert_eq!(s.bg, None);
        assert!(s.add_modifier.contains(Modifier::BOLD));
    }
}
