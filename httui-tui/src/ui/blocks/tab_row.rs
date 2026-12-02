//! A card's tab row — ` Body    Headers 5    Cookies` — shared by the
//! DOC result panel and the BLOCKS regions, so both lay tabs out the
//! same way; each caller brings its own styles.

use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
    Frame,
};

/// One tab: its label, an optional detail (a count, a content hint)
/// and whether it has nothing to show, which dims it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TabCell {
    pub label: String,
    pub detail: Option<String>,
    pub empty: bool,
}

impl TabCell {
    pub(crate) fn plain(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            detail: None,
            empty: false,
        }
    }

    /// `label n`, dimmed when `n` is zero.
    pub(crate) fn counted(label: impl Into<String>, n: usize) -> Self {
        Self {
            label: label.into(),
            detail: (n > 0).then(|| n.to_string()),
            empty: n == 0,
        }
    }

    pub(crate) fn dimmed(mut self, empty: bool) -> Self {
        self.empty = empty;
        self
    }
}

/// How a tab row paints its cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TabStyles {
    pub active: Style,
    pub inactive: Style,
    /// An inactive cell with nothing to show.
    pub empty: Style,
    /// A cell's detail. On the active cell it keeps the active cell's
    /// modifiers (its underline), so the label and its count read as
    /// one tab.
    pub detail: Style,
}

/// Gaps between tabs, widest first: a row too narrow for one tries
/// the next before any tab is cut by the row edge.
const GAPS: [&str; 3] = ["    ", "  ", " "];

/// The row's spans: one leading space, then the cells `gap` apart.
/// `active` past the end marks none.
pub(crate) fn tab_row(
    cells: &[TabCell],
    active: usize,
    styles: TabStyles,
    gap: &'static str,
) -> Vec<Span<'static>> {
    let mut spans = vec![Span::raw(" ")];
    for (i, cell) in cells.iter().enumerate() {
        if i > 0 {
            spans.push(Span::raw(gap));
        }
        let label = if i == active {
            styles.active
        } else if cell.empty {
            styles.empty
        } else {
            styles.inactive
        };
        spans.push(Span::styled(cell.label.clone(), label));
        if let Some(detail) = &cell.detail {
            let style = if i == active {
                label.patch(styles.detail).remove_modifier(Modifier::BOLD)
            } else {
                styles.detail
            };
            spans.push(Span::styled(format!(" {detail}"), style));
        }
    }
    spans
}

/// Paint the tab row on `area`, with `right` flush right when it fits.
pub(crate) fn render_tab_row(
    frame: &mut Frame,
    area: Rect,
    cells: &[TabCell],
    active: usize,
    styles: TabStyles,
    right: Vec<Span<'static>>,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let width = |s: &[Span<'_>]| s.iter().map(|s| s.content.chars().count()).sum::<usize>();
    let rows = GAPS.map(|gap| tab_row(cells, active, styles, gap));
    let fits = |r: &&Vec<Span<'static>>| width(r) <= area.width as usize;
    let mut spans = rows.iter().find(fits).unwrap_or(&rows[2]).clone();
    let (used, extra) = (width(&spans), width(&right));
    if !right.is_empty() && used + extra < area.width as usize {
        spans.push(Span::raw(" ".repeat(area.width as usize - used - extra)));
        spans.extend(right);
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::style::Color;
    use ratatui::{backend::TestBackend, buffer::Buffer, Terminal};

    fn styles() -> TabStyles {
        TabStyles {
            active: Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD | Modifier::UNDERLINED),
            inactive: Style::default().fg(Color::Gray),
            empty: Style::default().fg(Color::DarkGray),
            detail: Style::default().fg(Color::DarkGray),
        }
    }

    fn draw(cells: &[TabCell], active: usize, right: Vec<Span<'static>>, width: u16) -> Buffer {
        let mut terminal = Terminal::new(TestBackend::new(width, 1)).unwrap();
        terminal
            .draw(|f| render_tab_row(f, Rect::new(0, 0, width, 1), cells, active, styles(), right))
            .unwrap();
        terminal.backend().buffer().clone()
    }

    fn text(buf: &Buffer) -> String {
        (0..buf.area.width)
            .map(|x| buf[(x, 0)].symbol().to_string())
            .collect()
    }

    #[test]
    fn cells_sit_one_gap_apart_with_their_counts_and_dim_when_empty() {
        let cells = [
            TabCell::counted("Params", 0),
            TabCell::counted("Headers", 2),
            TabCell::plain("Body"),
        ];
        let buf = draw(&cells, 2, Vec::new(), 40);
        let line = text(&buf);
        assert!(
            line.starts_with(" Params    Headers 2    Body "),
            "{line:?}"
        );
        let at = |s: &str| line.find(s).unwrap() as u16;
        assert_eq!(buf[(at("Params"), 0)].fg, Color::DarkGray, "empty");
        assert_eq!(buf[(at("Headers"), 0)].fg, Color::Gray);
        assert_eq!(buf[(at("2"), 0)].fg, Color::DarkGray, "detail");
        assert_eq!(buf[(at("Body"), 0)].fg, Color::Cyan, "active");
        assert!(buf[(at("Body"), 0)].modifier.contains(Modifier::UNDERLINED));
        assert!(!buf[(at("Body") + 4, 0)]
            .modifier
            .contains(Modifier::UNDERLINED));
    }

    #[test]
    fn the_active_count_is_underlined_with_its_label() {
        let cells = [TabCell::counted("Headers", 5)];
        let buf = draw(&cells, 0, Vec::new(), 20);
        let five = buf[(9, 0)].clone();
        assert_eq!(five.symbol(), "5");
        assert_eq!(five.fg, Color::DarkGray);
        assert!(five.modifier.contains(Modifier::UNDERLINED));
        assert!(!five.modifier.contains(Modifier::BOLD));
    }

    #[test]
    fn an_out_of_range_active_marks_no_cell() {
        let spans = tab_row(&[TabCell::plain("A")], usize::MAX, styles(), GAPS[0]);
        assert_eq!(spans[1].style, styles().inactive);
    }

    #[test]
    fn right_extras_are_right_aligned_only_when_they_fit() {
        let cells = [TabCell::plain("Body")];
        let buf = draw(&cells, 0, vec![Span::raw("▶ HTTP")], 30);
        assert!(text(&buf).trim_end().ends_with("▶ HTTP"));
        let buf = draw(&cells, 0, vec![Span::raw("x".repeat(30))], 30);
        assert!(!text(&buf).contains('x'), "dropped when too wide");
        let mut terminal = Terminal::new(TestBackend::new(4, 1)).unwrap();
        terminal
            .draw(|f| render_tab_row(f, Rect::new(0, 0, 0, 0), &cells, 0, styles(), Vec::new()))
            .unwrap();
    }

    #[test]
    fn a_narrow_row_tightens_its_gaps_before_cutting_a_tab() {
        let cells = [
            TabCell::plain("Body"),
            TabCell::counted("Headers", 5),
            TabCell::plain("Raw"),
        ];
        assert_eq!(
            text(&draw(&cells, 0, Vec::new(), 30)),
            " Body    Headers 5    Raw     "
        );
        assert_eq!(
            text(&draw(&cells, 0, Vec::new(), 21)),
            " Body  Headers 5  Raw"
        );
        assert_eq!(
            text(&draw(&cells, 0, Vec::new(), 20)),
            " Body Headers 5 Raw "
        );
        assert_eq!(text(&draw(&cells, 0, Vec::new(), 10)), " Body Head");
    }

    #[test]
    fn dimmed_overrides_emptiness() {
        assert!(TabCell::plain("Raw").dimmed(true).empty);
        assert!(!TabCell::counted("Headers", 0).dimmed(false).empty);
    }
}
