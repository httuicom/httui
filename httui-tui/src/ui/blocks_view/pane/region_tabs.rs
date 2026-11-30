//! A region's header row: its title, then its sub-tab cells, then
//! right-aligned extras such as the last-run summary.

use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
    Frame,
};

/// One sub-tab: its label, an optional muted detail (a count, a
/// content hint) and whether it has nothing to show, which dims it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct TabCell {
    pub label: String,
    pub detail: Option<String>,
    pub empty: bool,
}

impl TabCell {
    pub(super) fn plain(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            detail: None,
            empty: false,
        }
    }

    /// `label n`, dimmed when `n` is zero.
    pub(super) fn counted(label: impl Into<String>, n: usize) -> Self {
        Self {
            label: label.into(),
            detail: (n > 0).then(|| n.to_string()),
            empty: n == 0,
        }
    }

    pub(super) fn dimmed(mut self, empty: bool) -> Self {
        self.empty = empty;
        self
    }
}

/// The active cell gets a subtle lifted bg in the focused region and an
/// underline elsewhere; inactive cells are plain text, muted when empty. The title is accent-bold when the region is
/// focused, muted otherwise; it is dropped when the first cell already
/// reads the same word (the DB "Result" region).
pub(super) fn render_region_tabs(
    frame: &mut Frame,
    area: Rect,
    title: &str,
    cells: &[TabCell],
    active: usize,
    focused: bool,
    right: Vec<Span<'static>>,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let title_style = if focused {
        Style::default()
            .fg(crate::ui::palette::accent())
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(crate::ui::palette::muted())
    };
    let muted = Style::default().fg(crate::ui::palette::muted());
    let skip_title = cells
        .first()
        .is_some_and(|c| c.label.eq_ignore_ascii_case(title));
    let mut spans: Vec<Span<'static>> = if skip_title {
        Vec::new()
    } else {
        vec![Span::styled(format!("{title}  "), title_style)]
    };
    for (i, cell) in cells.iter().enumerate() {
        let (label_style, detail_style) = if i == active && focused {
            let label = crate::ui::modal_frame::selected_row();
            (
                label,
                label
                    .fg(crate::ui::palette::muted())
                    .remove_modifier(Modifier::BOLD),
            )
        } else if i == active {
            // Outside the focused region the active cell only reads as
            // underlined text, so one lifted cell marks where focus is.
            let underline = Style::default()
                .fg(crate::ui::palette::secondary())
                .add_modifier(Modifier::UNDERLINED);
            (underline, muted.add_modifier(Modifier::UNDERLINED))
        } else if cell.empty {
            (muted, muted)
        } else {
            (Style::default().fg(crate::ui::palette::secondary()), muted)
        };
        spans.push(Span::styled(format!(" {}", cell.label), label_style));
        if let Some(detail) = &cell.detail {
            spans.push(Span::styled(format!(" {detail}"), detail_style));
        }
        spans.push(Span::styled(" ", label_style));
        spans.push(Span::raw(" "));
    }
    let used: usize = spans.iter().map(|s| s.content.chars().count()).sum();
    let extra: usize = right.iter().map(|s| s.content.chars().count()).sum();
    if !right.is_empty() && used + extra < area.width as usize {
        spans.push(Span::raw(" ".repeat(area.width as usize - used - extra)));
        spans.extend(right);
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::palette;
    use ratatui::{backend::TestBackend, buffer::Buffer, Terminal};

    fn draw(cells: &[TabCell], active: usize, right: Vec<Span<'static>>, width: u16) -> Buffer {
        let mut terminal = Terminal::new(TestBackend::new(width, 1)).unwrap();
        terminal
            .draw(|f| {
                render_region_tabs(
                    f,
                    Rect::new(0, 0, width, 1),
                    "Request",
                    cells,
                    active,
                    true,
                    right,
                )
            })
            .unwrap();
        terminal.backend().buffer().clone()
    }

    fn text(buf: &Buffer) -> String {
        (0..buf.area.width)
            .map(|x| buf[(x, 0)].symbol().to_string())
            .collect()
    }

    fn col_of(buf: &Buffer, needle: &str) -> u16 {
        text(buf).find(needle).unwrap() as u16
    }

    #[test]
    fn cells_show_counts_and_dim_when_empty() {
        let cells = [
            TabCell::counted("Params", 0),
            TabCell::counted("Headers", 2),
            TabCell {
                label: "Body".into(),
                detail: Some("json".into()),
                empty: false,
            },
        ];
        let buf = draw(&cells, 2, Vec::new(), 60);
        let line = text(&buf);
        assert!(
            line.starts_with("Request   Params   Headers 2   Body json "),
            "{line:?}"
        );
        assert_eq!(
            buf[(col_of(&buf, "Params"), 0)].fg,
            palette::muted(),
            "empty → muted"
        );
        assert_eq!(buf[(col_of(&buf, "Headers"), 0)].fg, palette::secondary());
        assert_eq!(
            buf[(col_of(&buf, "Body"), 0)].bg,
            palette::block_active_bg(),
            "active"
        );
    }

    #[test]
    fn right_extras_are_right_aligned_only_when_they_fit() {
        let cells = [TabCell::plain("Body")];
        let buf = draw(&cells, 0, vec![Span::raw("● 200 OK")], 40);
        assert!(text(&buf).trim_end().ends_with("● 200 OK"));
        let buf = draw(&cells, 0, vec![Span::raw("x".repeat(40))], 40);
        assert!(!text(&buf).contains('x'), "dropped when too wide");
    }

    #[test]
    fn the_title_is_dropped_when_the_first_cell_repeats_it() {
        let mut terminal = Terminal::new(TestBackend::new(30, 1)).unwrap();
        terminal
            .draw(|f| {
                render_region_tabs(
                    f,
                    Rect::new(0, 0, 30, 1),
                    "Result",
                    &[TabCell::plain("Result"), TabCell::plain("Stats")],
                    0,
                    false,
                    Vec::new(),
                )
            })
            .unwrap();
        let buf = terminal.backend().buffer().clone();
        assert!(
            text(&buf).starts_with(" Result   Stats"),
            "{:?}",
            text(&buf)
        );
    }
}
