//! Generic y/n confirm modal: by the block it is about (shell run,
//! table row, DB mutation) inside the focused pane, else centered.
//! Each call site provides only the title + body string via
//! [`ConfirmPromptState`].
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::Style,
    text::{Line, Span},
    widgets::Paragraph,
    Frame,
};

use crate::app::ConfirmPromptState;

/// Fixed popup width — short title + one-line body is the common case.
const POPUP_WIDTH: u16 = 60;
/// Body + spacer + footer + 2 borders.
const POPUP_HEIGHT: u16 = 5;

/// `placed` is the focused pane's area and the block's anchor in it,
/// for a confirm about a block.
pub fn render(
    frame: &mut Frame,
    editor_area: Rect,
    state: &ConfirmPromptState,
    placed: Option<(Rect, Option<super::BlockAnchor>)>,
) {
    let (area, anchor) = placed.unwrap_or((editor_area, None));
    let popup = super::anchor::anchored_rect(area, POPUP_WIDTH, POPUP_HEIGHT, anchor);

    crate::ui::modal_frame::fill_panel(frame, popup);

    let outer = crate::ui::modal_frame::modal_block(format!(" {} ", state.title));
    let inner = outer.inner(popup);
    frame.render_widget(outer, popup);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // body line
            Constraint::Min(0),
            Constraint::Length(1), // footer
        ])
        .split(inner);

    let body_style = Style::default()
        .bg(crate::ui::palette::popup_bg())
        .fg(crate::ui::palette::foreground());
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            format!(" {} ", state.body),
            body_style,
        ))),
        chunks[0],
    );

    let footer =
        crate::ui::modal_frame::hint_line_fit(crate::ui::modal_hints::CONFIRM, chunks[2].width);
    frame.render_widget(Paragraph::new(footer), chunks[2]);
}
