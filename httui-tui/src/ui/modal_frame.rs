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
use unicode_width::UnicodeWidthStr;

use crate::ui::modal_hints::Hints;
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
pub fn hint_line(hints: Hints) -> Line<'static> {
    hint_line_fit(hints, u16::MAX)
}

/// [`hint_line`] keeping only the leading hints that fit whole in
/// `width` columns, so a narrow popup drops its trailing hints instead
/// of cutting one mid-word.
pub fn hint_line_fit(hints: Hints, width: u16) -> Line<'static> {
    hint_line_owned_fit(hints.iter().map(|(k, l)| (k.to_string(), *l)), width)
}

/// [`hint_line_fit`] for keys known only at runtime, such as a
/// remappable chord.
pub fn hint_line_owned_fit(
    hints: impl IntoIterator<Item = (String, &'static str)>,
    width: u16,
) -> Line<'static> {
    let key = Style::default().fg(palette::secondary());
    let label = Style::default().fg(palette::muted());
    let mut spans = Vec::new();
    let mut used = 0usize;
    for (i, (k, l)) in hints.into_iter().enumerate() {
        let sep = if i == 0 { " " } else { "  " };
        let label_text = format!(" {l}");
        let w = sep.width() + k.width() + label_text.width();
        if used + w > usize::from(width) {
            break;
        }
        used += w;
        spans.push(Span::raw(sep));
        spans.push(Span::styled(k, key));
        spans.push(Span::styled(label_text, label));
    }
    Line::from(spans)
}

/// Columns a footer of `hints` takes when every hint is shown.
pub fn hints_width(hints: Hints) -> u16 {
    u16::try_from(hint_line(hints).width()).unwrap_or(u16::MAX)
}

/// A popup `width` columns wide, widened to show every hint of its
/// `hints` footer inside the borders, and never wider than `screen`
/// less a cell on each side.
pub fn popup_width(width: u16, hints: Hints, screen: Rect) -> u16 {
    width
        .max(hints_width(hints).saturating_add(2))
        .min(screen.width.saturating_sub(2))
}

/// Left edge of a popup `width` wide centered over `area`. A popup
/// wider than `area` shifts left to stay on `screen`, spilling over
/// the panes beside `area` rather than off the screen edge.
pub fn centered_x(area: Rect, screen: Rect, width: u16) -> u16 {
    let x = area.x + area.width.saturating_sub(width) / 2;
    x.min(screen.x + screen.width.saturating_sub(width))
}

/// A `width`×`height` popup centered over `area` and kept a cell clear
/// of its edges, then widened as far as `screen` allows to show its
/// whole `hints` footer.
pub fn centered_popup(screen: Rect, area: Rect, width: u16, height: u16, hints: Hints) -> Rect {
    let width = popup_width(width.min(area.width.saturating_sub(2)), hints, screen);
    let height = height.min(area.height.saturating_sub(2));
    Rect {
        x: centered_x(area, screen, width),
        y: area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    }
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

    fn text(line: &Line) -> String {
        line.spans.iter().map(|s| s.content.as_ref()).collect()
    }

    const HINTS: crate::ui::modal_hints::Hints =
        &[("j/k", "move"), ("Enter", "open"), ("Esc/q", "close")];

    #[test]
    fn a_footer_that_fits_shows_every_hint() {
        let full = " j/k move  Enter open  Esc/q close";
        assert_eq!(hints_width(HINTS) as usize, full.chars().count());
        assert_eq!(text(&hint_line(HINTS)), full);
        assert_eq!(text(&hint_line_fit(HINTS, hints_width(HINTS))), full);
    }

    #[test]
    fn a_narrow_footer_drops_trailing_hints_whole() {
        let width = hints_width(HINTS) - 1;
        assert_eq!(text(&hint_line_fit(HINTS, width)), " j/k move  Enter open");
        assert_eq!(text(&hint_line_fit(HINTS, 9)), " j/k move");
        assert_eq!(text(&hint_line_fit(HINTS, 8)), "", "no partial hint");
        let owned = hint_line_owned_fit([("alt+s".to_string(), "settings")], 20);
        assert_eq!(text(&owned), " alt+s settings");
        assert_eq!(owned.spans[1].style.fg, Some(palette::secondary()));
    }

    #[test]
    fn a_popup_widens_for_its_footer_within_the_screen() {
        let screen = Rect::new(0, 0, 80, 25);
        let footer = hints_width(HINTS) + 2;
        assert_eq!(popup_width(12, HINTS, screen), footer);
        assert_eq!(popup_width(60, HINTS, screen), 60, "wider than its footer");
        assert_eq!(popup_width(200, HINTS, screen), 78, "screen caps");
        let narrow = Rect::new(0, 0, 20, 10);
        assert_eq!(popup_width(12, HINTS, narrow), 18, "footer capped too");
    }

    #[test]
    fn a_popup_wider_than_its_area_shifts_to_stay_on_screen() {
        let screen = Rect::new(0, 0, 80, 25);
        let editor = Rect::new(30, 1, 50, 22);
        assert_eq!(centered_x(editor, screen, 30), 40, "centered over area");
        assert_eq!(centered_x(editor, screen, 50), 30);
        assert_eq!(centered_x(editor, screen, 66), 14, "spills left");
    }

    #[test]
    fn a_centered_popup_keeps_its_size_unless_the_footer_needs_more() {
        let screen = Rect::new(0, 0, 80, 25);
        let editor = Rect::new(30, 1, 50, 22);
        let roomy = centered_popup(screen, editor, 40, 10, HINTS);
        assert_eq!(roomy, Rect::new(35, 7, 40, 10));
        let clamped = centered_popup(screen, editor, 76, 30, HINTS);
        assert_eq!(clamped, Rect::new(31, 2, 48, 20), "editor clamps first");
        let wide: crate::ui::modal_hints::Hints = &[("a-long-key", "and a much longer label")];
        let widened = centered_popup(screen, Rect::new(60, 1, 20, 22), 20, 10, wide);
        assert_eq!(widened.width, hints_width(wide) + 2);
        assert_eq!(widened.x + widened.width, 80, "spills left: {widened:?}");
    }

    #[test]
    fn an_unfocused_selection_has_no_fill() {
        let s = selected_row_unfocused();
        assert_eq!(s.bg, None);
        assert!(s.add_modifier.contains(Modifier::BOLD));
    }
}
