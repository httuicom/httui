//! The hover popup: the language server's markdown in the modal chrome,
//! one row under the caret (above it when there's no room), inside the
//! focused pane.

use ratatui::{
    layout::Rect,
    style::Style,
    text::{Line, Span},
    widgets::Paragraph,
    Frame,
};

use crate::app::App;
use crate::buffer::block::{raw_section_at, RawSection};
use crate::buffer::layout::layout_document;
use crate::buffer::viewport2d::{display_col, project_x};
use crate::buffer::{Cursor, Segment};
use crate::lsp::HoverPopup;
use crate::ui::anchor::{anchored_rect, place_near_caret, BlockAnchor, CaretPlacement};
use crate::ui::{modal_frame, palette};

const MAX_WIDTH: u16 = 64;
const MIN_WIDTH: u16 = 20;
/// Body rows before the rest is cut with `…`.
const MAX_BODY_ROWS: u16 = 14;

/// Paint `popup` inside `area` near `caret`, or by the block `anchor`
/// when the caret cell is unknown.
pub(super) fn render(
    frame: &mut Frame,
    area: Rect,
    popup: &HoverPopup,
    caret: Option<(u16, u16)>,
    anchor: Option<BlockAnchor>,
) {
    let max_width = MAX_WIDTH.min(area.width.saturating_sub(2));
    if max_width < MIN_WIDTH || area.height < 3 {
        return;
    }
    let mut lines = crate::ui::hover_markdown::render(&popup.markdown, max_width - 2);
    let content = lines.iter().map(Line::width).max().unwrap_or(0) as u16;
    let width = content.saturating_add(2).clamp(MIN_WIDTH, max_width);
    let rows = MAX_BODY_ROWS.min(area.height - 2);
    if lines.len() > usize::from(rows) {
        lines.truncate(usize::from(rows) - 1);
        lines.push(Line::from(Span::styled(
            "…",
            Style::default().fg(palette::muted()),
        )));
    }
    let height = (lines.len().max(1) as u16).saturating_add(2);
    let rect = match caret {
        Some(_) => place_near_caret(area, width, height, caret, CaretPlacement::FlipAbove),
        None => anchored_rect(area, width, height, anchor),
    };
    modal_frame::fill_panel(frame, rect);
    let outer = modal_frame::modal_block(" hover ");
    let inner = outer.inner(rect);
    frame.render_widget(outer, rect);
    frame.render_widget(
        Paragraph::new(lines).style(modal_frame::panel_style()),
        inner,
    );
}

/// Screen cell of the DOC caret of the focused pane, painted in `area`.
/// `None` when the caret is scrolled out of view or on a result row.
pub(super) fn doc_caret_cell(app: &App, area: Rect) -> Option<(u16, u16)> {
    let pane = app.active_pane()?;
    let doc = pane.document.as_ref()?;
    let layouts = layout_document(doc, area.width);
    let row = crate::app::cursor_y(doc, &layouts).checked_sub(pane.viewport_top)?;
    if row >= area.height {
        return None;
    }
    let left = pane.viewport_left;
    let x = match doc.cursor() {
        Cursor::InProse {
            segment_idx,
            offset,
        } => {
            let Some(Segment::Prose(rope)) = doc.segments().get(segment_idx) else {
                return None;
            };
            let off = offset.min(rope.len_chars());
            let line = rope.char_to_line(off);
            let col = display_col(rope.line(line).chars(), off - rope.line_to_char(line));
            project_x(col, left, area.x, area.width)?
        }
        Cursor::InBlock {
            segment_idx,
            offset,
        } => {
            let Some(Segment::Block(b)) = doc.segments().get(segment_idx) else {
                return None;
            };
            let raw = &b.raw;
            let off = offset.min(raw.len_chars());
            let line = raw.char_to_line(off);
            let col = off - raw.line_to_char(line);
            // Body text sits inside the card's side borders; fence rows
            // don't pan.
            match raw_section_at(raw, off) {
                RawSection::Body { .. } => project_x(
                    display_col(raw.line(line).chars(), col),
                    left,
                    area.x + 1,
                    area.width.saturating_sub(2),
                )?,
                RawSection::Header | RawSection::Closer => {
                    (area.x + 1 + col as u16).min(area.x + area.width.saturating_sub(2))
                }
            }
        }
        Cursor::InBlockResult { .. } => return None,
    };
    Some((x, area.y + row))
}

#[cfg(test)]
#[path = "hover_popup_tests.rs"]
mod tests;
