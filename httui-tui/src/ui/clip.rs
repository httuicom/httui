//! Viewport clipping for widgets that lay themselves out against their
//! full height (block cards: border, header bar, body, result panel,
//! footer). Handing such a widget a shorter `Rect` makes it re-flow
//! into the rows that remain — a card scrolled half past the top edge
//! gets squeezed into a smaller box instead of sliding off-screen.

use ratatui::{backend::TestBackend, layout::Rect, Frame, Terminal};

/// Paint `draw` as if it had `full_height` rows, showing only the
/// window that starts `top_skip` rows down its canvas and fits `area`.
/// Fully visible widgets render straight into the frame; partially
/// visible ones render off-screen at full size and only the visible
/// rows are copied over.
pub(crate) fn render_clipped(
    frame: &mut Frame,
    area: Rect,
    full_height: u16,
    top_skip: u16,
    draw: impl FnOnce(&mut Frame, Rect),
) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    if top_skip == 0 && area.height >= full_height {
        draw(frame, area);
        return;
    }
    let canvas = Rect::new(0, 0, area.width, full_height.max(1));
    let Ok(mut offscreen) = Terminal::new(TestBackend::new(canvas.width, canvas.height)) else {
        return;
    };
    {
        let mut f = offscreen.get_frame();
        draw(&mut f, canvas);
    }
    let src = offscreen.current_buffer_mut();
    let dst = frame.buffer_mut();
    for row in 0..area.height {
        let src_y = top_skip.saturating_add(row);
        if src_y >= canvas.height {
            break;
        }
        for col in 0..area.width {
            dst[(area.x + col, area.y + row)] = src[(col, src_y)].clone();
        }
    }
}

/// Screen row for a row `rel_y` of a widget clipped by
/// [`render_clipped`], or `None` when that row is scrolled out of view.
pub(crate) fn visible_row(area: Rect, top_skip: u16, rel_y: u16) -> Option<u16> {
    let row = rel_y.checked_sub(top_skip)?;
    (row < area.height).then(|| area.y + row)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::widgets::{Block, Borders, Paragraph};

    /// A 5-row bordered card: top border, three numbered lines, bottom
    /// border.
    fn card(f: &mut Frame, r: Rect) {
        let p = Paragraph::new("one\ntwo\nthree").block(Block::default().borders(Borders::ALL));
        f.render_widget(p, r);
    }

    fn rows(area_h: u16, top_skip: u16) -> Vec<String> {
        let mut term = Terminal::new(TestBackend::new(9, area_h)).unwrap();
        term.draw(|f| render_clipped(f, Rect::new(0, 0, 9, area_h), 5, top_skip, card))
            .unwrap();
        let buf = term.backend().buffer().clone();
        (0..area_h)
            .map(|y| (0..9).map(|x| buf[(x, y)].symbol()).collect::<String>())
            .collect()
    }

    #[test]
    fn scrolled_past_the_top_keeps_the_lower_rows_unchanged() {
        let r = rows(3, 2);
        assert!(r[0].contains("two"), "{r:?}");
        assert!(r[1].contains("three"), "{r:?}");
        assert!(r[2].starts_with('└'), "bottom border stays in place: {r:?}");
    }

    #[test]
    fn cut_at_the_bottom_shows_the_top_rows_without_a_squeezed_border() {
        let r = rows(2, 0);
        assert!(r[0].starts_with('┌'), "{r:?}");
        assert!(r[1].contains("one"), "{r:?}");
        assert!(
            !r[1].starts_with('└'),
            "no re-laid-out bottom border: {r:?}"
        );
    }

    #[test]
    fn fully_visible_renders_directly() {
        let r = rows(5, 0);
        assert!(r[0].starts_with('┌') && r[4].starts_with('└'), "{r:?}");
    }

    #[test]
    fn visible_row_maps_and_hides() {
        let area = Rect::new(0, 10, 9, 3);
        assert_eq!(visible_row(area, 2, 1), None, "scrolled above");
        assert_eq!(visible_row(area, 2, 2), Some(10));
        assert_eq!(visible_row(area, 2, 4), Some(12));
        assert_eq!(visible_row(area, 2, 5), None, "below the window");
    }
}
