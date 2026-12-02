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

/// Rows a region spends on its tab row and the rule under it.
const REGION_CHROME_ROWS: u16 = 2;

/// The stacked output's tab row, rule and one line of content.
const MIN_OUTPUT_ROWS: u16 = REGION_CHROME_ROWS + 1;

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

    /// Height of the stacked input region (its tab row and rule
    /// included) for `input_rows` lines of text in an area
    /// `area_height` tall. Hand-edited out-of-range config values are
    /// clamped.
    fn stacked_input_height(&self, area_height: u16, input_rows: u16) -> u16 {
        let min_rows = self.input_min_rows.clamp(1, 50);
        let max_percent = self.input_max_percent.clamp(10, 90);
        let floor = REGION_CHROME_ROWS + 1;
        let cap = ((u32::from(area_height) * u32::from(max_percent) / 100) as u16).max(floor);
        input_rows
            .saturating_add(SPARE_ROWS)
            .max(min_rows)
            .saturating_add(REGION_CHROME_ROWS)
            .clamp(floor, cap)
    }
}

impl Default for RegionLayout {
    fn default() -> Self {
        Self::from_config(&BlocksConfig::default())
    }
}

/// Split a block's body area into (input, output), painting the column
/// separator when they sit side by side — crossed where it meets the
/// rule under both regions' tab rows.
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
        let sep = Style::default().fg(crate::ui::palette::muted());
        let rule_y = chunks[1].y.saturating_add(1);
        let buf = frame.buffer_mut();
        for y in chunks[1].y..chunks[1].y.saturating_add(chunks[1].height) {
            if let Some(cell) = buf.cell_mut((chunks[1].x, y)) {
                cell.set_symbol(if y == rule_y { "┼" } else { "│" });
                cell.set_style(sep);
            }
        }
        return (chunks[0], chunks[2]);
    }
    let full = layout.stacked_input_height(area.height, input_rows);
    // Too short for both at size: halve it, so each region keeps at
    // least its tab row and the focused one stays in sight.
    let input_h = if area.height < full + MIN_OUTPUT_ROWS {
        area.height.div_ceil(2)
    } else {
        full
    };
    let input = Rect {
        height: input_h,
        ..area
    };
    let output = Rect {
        y: area.y + input_h,
        height: area.height - input_h,
        ..area
    };
    (input, output)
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
        let row = |y: u16| -> String {
            (0..area.width)
                .map(|x| buf[(x, y)].symbol().to_string())
                .collect()
        };
        (out.0, out.1, format!("{}\n{}", row(0), row(1)))
    }

    #[test]
    fn a_wide_pane_puts_input_and_output_side_by_side() {
        let (input, output, row) = split(RegionLayout::default(), Rect::new(0, 0, 150, 40), 2);
        assert_eq!((input.height, output.height), (40, 40));
        assert_eq!(input.y, output.y);
        assert!(output.x > input.x + input.width, "separator column between");
        assert_eq!(input.width, 63, "42% of 150");
        let (tabs, rule) = row.split_once('\n').unwrap();
        assert!(tabs.contains('│'), "separator painted: {tabs:?}");
        assert!(rule.contains('┼'), "crossed at the rule row: {rule:?}");
    }

    #[test]
    fn a_narrow_pane_stacks_with_the_input_sized_to_its_text() {
        let (input, output, _) = split(RegionLayout::default(), Rect::new(0, 0, 100, 40), 1);
        assert_eq!(input.width, 100);
        assert_eq!(input.height, 7, "tab row + rule + min 5 lines");
        assert_eq!(output.y, 7);
        assert_eq!(output.height, 33);
    }

    #[test]
    fn a_short_pane_halves_the_stack_so_both_tab_rows_show() {
        for (h, input_h) in [(2, 1), (5, 3), (6, 3)] {
            let (input, output, _) = split(RegionLayout::default(), Rect::new(0, 0, 100, h), 1);
            assert_eq!(input.height, input_h, "h={h}");
            assert_eq!(output.y, input_h, "h={h}");
            assert_eq!(input.height + output.height, h, "h={h}");
        }
    }

    #[test]
    fn zero_width_threshold_always_stacks() {
        let (input, _, _) = split(layout(0, 5, 50), Rect::new(0, 0, 300, 40), 1);
        assert_eq!(input.width, 300);
    }

    #[test]
    fn the_stacked_input_grows_with_its_text_up_to_the_cap() {
        let l = RegionLayout::default();
        assert_eq!(l.stacked_input_height(40, 1), 7, "minimum");
        assert_eq!(
            l.stacked_input_height(40, 8),
            13,
            "8 lines + 3 spare + tab row + rule"
        );
        assert_eq!(
            l.stacked_input_height(40, 9),
            14,
            "one more line, one more row"
        );
        assert_eq!(l.stacked_input_height(40, 100), 20, "capped at 50% of 40");
    }

    #[test]
    fn out_of_range_config_values_are_clamped() {
        assert_eq!(layout(140, 0, 50).stacked_input_height(40, 0), 5);
        assert_eq!(layout(140, 500, 50).stacked_input_height(400, 0), 52);
        assert_eq!(
            layout(140, 5, 0).stacked_input_height(40, 100),
            4,
            "10% floor"
        );
        assert_eq!(
            layout(140, 5, 0).stacked_input_height(20, 100),
            3,
            "never under the region chrome + one line"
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
