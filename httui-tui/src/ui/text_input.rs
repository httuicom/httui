//! Drawing for a form field's open [`TextInput`] — the one-line view
//! every modal form uses: the text panned horizontally so the caret
//! stays visible, masked for secrets, with the visual selection
//! highlighted.

use ratatui::{
    layout::Rect,
    style::Style,
    text::{Line, Span},
    widgets::Paragraph,
    Frame,
};

use super::VisualOverlay;
use crate::app::TextInput;
use crate::buffer::viewport2d::{display_col, follow_x, project_x, window_slice};
use crate::buffer::Cursor;

/// Paint `input` on the single row `area`; returns the caret cell
/// (`None` when it falls outside the row).
pub(crate) fn render_field(
    frame: &mut Frame,
    area: Rect,
    input: &TextInput,
    masked: bool,
    style: Style,
    overlay: Option<VisualOverlay>,
) -> Option<(u16, u16)> {
    if area.width == 0 || area.height == 0 {
        return None;
    }
    let text: String = input
        .current_text()
        .chars()
        .map(|c| match c {
            _ if masked => '•',
            '\n' | '\r' => ' ',
            c => c,
        })
        .collect();
    let offset = match input.doc.cursor() {
        Cursor::InProse { offset, .. } | Cursor::InBlock { offset, .. } => offset,
        Cursor::InBlockResult { .. } => 0,
    }
    .min(text.chars().count());
    let cursor_x = display_col(text.chars(), offset);
    // Text that fits (caret cell included) never pans; longer text
    // keeps the caret visible with the usual side margin.
    let text_w = display_col(text.chars(), usize::MAX);
    let pan = if text_w < area.width {
        0
    } else {
        follow_x(0, area.width, cursor_x)
    };
    let row = Rect { height: 1, ..area };
    let buf = frame.buffer_mut();
    for x in row.x..row.x.saturating_add(row.width) {
        buf[(x, row.y)].set_symbol(" ").set_style(style);
    }
    let visible = window_slice(&text, pan, row.width).to_string();
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(visible, style))),
        row,
    );
    if let Some(overlay) = overlay {
        super::overlay_visual_selection(frame, row, &input.doc, 0, pan, overlay);
    }
    project_x(cursor_x, pan, row.x, row.width).map(|x| (x, row.y))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::EditSubMode;
    use ratatui::{backend::TestBackend, Terminal};

    fn draw(input: &TextInput, width: u16, masked: bool) -> (String, Option<(u16, u16)>) {
        let mut term = Terminal::new(TestBackend::new(width, 1)).unwrap();
        let mut caret = None;
        term.draw(|f| {
            caret = render_field(
                f,
                Rect::new(0, 0, width, 1),
                input,
                masked,
                Style::default(),
                None,
            );
        })
        .unwrap();
        let buf = term.backend().buffer().clone();
        let row = (0..width)
            .map(|x| buf[(x, 0)].symbol().to_string())
            .collect();
        (row, caret)
    }

    #[test]
    fn short_text_renders_from_column_zero_with_the_caret_after_it() {
        let input = TextInput::new("abc", EditSubMode::Insert);
        let (row, caret) = draw(&input, 10, false);
        assert_eq!(row.trim_end(), "abc");
        assert_eq!(caret, Some((3, 0)));
    }

    #[test]
    fn long_text_pans_to_keep_the_caret_visible() {
        let value = "0123456789abcdefghij";
        let input = TextInput::new(value, EditSubMode::Insert);
        let (row, caret) = draw(&input, 8, false);
        assert!(row.contains('j'), "tail visible: {row:?}");
        assert!(!row.contains('0'), "head panned away: {row:?}");
        let (x, _) = caret.expect("caret inside the field");
        assert!(x < 8);
        let head = TextInput::new(value, EditSubMode::Normal);
        let (row, caret) = draw(&head, 8, false);
        assert!(row.starts_with("0123"), "{row:?}");
        assert_eq!(caret, Some((0, 0)));
    }

    #[test]
    fn masked_fields_show_one_dot_per_char() {
        let input = TextInput::new("hunter2", EditSubMode::Insert);
        let (row, _) = draw(&input, 10, true);
        assert_eq!(row.trim_end(), "•••••••");
    }

    #[test]
    fn previous_row_content_is_cleared() {
        let mut term = Terminal::new(TestBackend::new(6, 1)).unwrap();
        let input = TextInput::new("ab", EditSubMode::Insert);
        term.draw(|f| {
            f.render_widget(Paragraph::new("zzzzzz"), f.area());
            render_field(f, f.area(), &input, false, Style::default(), None);
        })
        .unwrap();
        let buf = term.backend().buffer().clone();
        let row: String = (0..6).map(|x| buf[(x, 0)].symbol().to_string()).collect();
        assert_eq!(row, "ab    ");
    }
}
