//! How a block's input (request / query) and output (response / result)
//! share a BLOCKS pane: side by side when the pane is wide enough,
//! stacked otherwise with the input sized to its text.

use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::Style,
    Frame,
};

use crate::config::BlocksConfig;

/// The stacked input keeps this many empty rows under its text: the
/// editor holds the caret `H_SCROLL_OFF` rows away from the region
/// edge, so with fewer a new line would scroll the text before the
/// region grows to fit it.
const SPARE_ROWS: u16 = crate::buffer::viewport2d::H_SCROLL_OFF;

/// Share of the width the input column takes when side by side.
const SIDE_INPUT_PERCENT: u16 = 42;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RegionLayout {
    pub side_by_side_min_width: u16,
    pub input_min_rows: u16,
    pub input_max_percent: u16,
}

impl RegionLayout {
    pub fn from_config(cfg: &BlocksConfig) -> Self {
        Self {
            side_by_side_min_width: cfg.side_by_side_min_width,
            input_min_rows: cfg.input_min_rows,
            input_max_percent: cfg.input_max_percent,
        }
    }

    fn side_by_side(&self, width: u16) -> bool {
        self.side_by_side_min_width > 0 && width >= self.side_by_side_min_width
    }

    /// Height of the stacked input region (its tab row included) for
    /// `input_rows` lines of text in an area `area_height` tall.
    /// Hand-edited out-of-range config values are clamped.
    fn stacked_input_height(&self, area_height: u16, input_rows: u16) -> u16 {
        let min_rows = self.input_min_rows.clamp(1, 50);
        let max_percent = self.input_max_percent.clamp(10, 90);
        let cap = ((u32::from(area_height) * u32::from(max_percent) / 100) as u16).max(3);
        input_rows
            .saturating_add(SPARE_ROWS)
            .max(min_rows)
            .saturating_add(1)
            .clamp(3, cap)
    }
}

impl Default for RegionLayout {
    fn default() -> Self {
        Self::from_config(&BlocksConfig::default())
    }
}

/// Split a block's body area into (input, output), painting the column
/// separator when they sit side by side.
pub(super) fn split_regions(
    frame: &mut Frame,
    area: Rect,
    layout: RegionLayout,
    input_rows: u16,
) -> (Rect, Rect) {
    if layout.side_by_side(area.width) {
        let chunks = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Percentage(SIDE_INPUT_PERCENT),
                Constraint::Length(1),
                Constraint::Min(10),
            ])
            .split(area);
        let sep = Style::default().fg(crate::ui::palette::border());
        let buf = frame.buffer_mut();
        for y in chunks[1].y..chunks[1].y.saturating_add(chunks[1].height) {
            if let Some(cell) = buf.cell_mut((chunks[1].x, y)) {
                cell.set_symbol("│");
                cell.set_style(sep);
            }
        }
        return (chunks[0], chunks[2]);
    }
    let input_h = layout.stacked_input_height(area.height, input_rows);
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(input_h), Constraint::Min(3)])
        .split(area);
    (chunks[0], chunks[1])
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{backend::TestBackend, Terminal};

    fn layout(min_w: u16, min_rows: u16, max_pct: u16) -> RegionLayout {
        RegionLayout {
            side_by_side_min_width: min_w,
            input_min_rows: min_rows,
            input_max_percent: max_pct,
        }
    }

    fn split(l: RegionLayout, area: Rect, rows: u16) -> (Rect, Rect, String) {
        let mut terminal = Terminal::new(TestBackend::new(area.width, area.height)).unwrap();
        let mut out = (Rect::default(), Rect::default());
        terminal
            .draw(|f| out = split_regions(f, area, l, rows))
            .unwrap();
        let buf = terminal.backend().buffer().clone();
        let first_row: String = (0..area.width)
            .map(|x| buf[(x, 0)].symbol().to_string())
            .collect();
        (out.0, out.1, first_row)
    }

    #[test]
    fn a_wide_pane_puts_input_and_output_side_by_side() {
        let (input, output, row) = split(RegionLayout::default(), Rect::new(0, 0, 150, 40), 2);
        assert_eq!((input.height, output.height), (40, 40));
        assert_eq!(input.y, output.y);
        assert!(output.x > input.x + input.width, "separator column between");
        assert_eq!(input.width, 63, "42% of 150");
        assert!(row.contains('│'), "separator painted: {row:?}");
    }

    #[test]
    fn a_narrow_pane_stacks_with_the_input_sized_to_its_text() {
        let (input, output, _) = split(RegionLayout::default(), Rect::new(0, 0, 100, 40), 1);
        assert_eq!(input.width, 100);
        assert_eq!(input.height, 6, "tab row + min 5 lines");
        assert_eq!(output.y, 6);
        assert_eq!(output.height, 34);
    }

    #[test]
    fn zero_width_threshold_always_stacks() {
        let (input, _, _) = split(layout(0, 5, 50), Rect::new(0, 0, 300, 40), 1);
        assert_eq!(input.width, 300);
    }

    #[test]
    fn the_stacked_input_grows_with_its_text_up_to_the_cap() {
        let l = RegionLayout::default();
        assert_eq!(l.stacked_input_height(40, 1), 6, "minimum");
        assert_eq!(
            l.stacked_input_height(40, 8),
            12,
            "8 lines + 3 spare + tab row"
        );
        assert_eq!(
            l.stacked_input_height(40, 9),
            13,
            "one more line, one more row"
        );
        assert_eq!(l.stacked_input_height(40, 100), 20, "capped at 50% of 40");
    }

    #[test]
    fn out_of_range_config_values_are_clamped() {
        assert_eq!(layout(140, 0, 50).stacked_input_height(40, 0), 4);
        assert_eq!(layout(140, 500, 50).stacked_input_height(400, 0), 51);
        assert_eq!(
            layout(140, 5, 0).stacked_input_height(40, 100),
            4,
            "10% floor"
        );
        assert_eq!(
            layout(140, 5, 100).stacked_input_height(40, 100),
            36,
            "90% ceiling"
        );
        assert_eq!(
            layout(140, 5, 50).stacked_input_height(4, 100),
            3,
            "never under 3"
        );
    }
}
