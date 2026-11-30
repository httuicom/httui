//! Per-segment document renderer: clip each segment to the viewport,
//! dispatch prose vs. block painting, and place the editor cursor.

use ratatui::{layout::Rect, Frame};

use crate::buffer::{
    layout::{layout_document, SegmentLayout},
    Cursor, Document, Segment,
};

use super::{blocks, cursor, overlay, prose};

/// What block cards read besides the document itself.
pub(crate) struct CardInputs<'a> {
    pub names: &'a blocks::ConnectionNames,
    pub result_tabs:
        &'a std::collections::HashMap<crate::buffer::block::BlockId, crate::app::ResultPanelTab>,
    /// This document's token and diagnostic styles, by segment.
    pub marks: &'a blocks::DocMarks,
    pub hints: &'a blocks::CardHints,
}

/// The segment the cursor is in when that is a block, result panel
/// included — the block `buffer::layout` reserves the fence rows for.
fn cursor_block(doc: &Document) -> Option<usize> {
    match doc.cursor() {
        Cursor::InBlock { segment_idx, .. } | Cursor::InBlockResult { segment_idx, .. } => {
            Some(segment_idx)
        }
        Cursor::InProse { .. } => None,
    }
}

/// Pan for one segment: the pane's `viewport_left` applies only to
/// the segment the cursor lives in. Every other segment renders
/// unpanned — panning a non-focused block card's formatted content
/// under its static chrome reads as corruption, and cursor-follow
/// only needs the cursor's own surface visible.
fn segment_pan(doc: &Document, segment_idx: usize, viewport_left: u16) -> u16 {
    match doc.cursor() {
        Cursor::InProse { segment_idx: s, .. } | Cursor::InBlock { segment_idx: s, .. }
            if s == segment_idx =>
        {
            viewport_left
        }
        _ => 0,
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_document_no_cursor(
    frame: &mut Frame,
    area: Rect,
    doc: &Document,
    viewport_top: u16,
    viewport_left: u16,
    search_pattern: Option<&str>,
    cards: &CardInputs<'_>,
    result_viewport_top: &mut std::collections::HashMap<usize, u16>,
) {
    // Same logic as `render_document`, but skip the cursor draw step.
    // Used while the prompt is open so the terminal caret isn't fighting
    // for position with the editor.
    let layouts = layout_document(doc, area.width);
    let viewport_bottom = viewport_top.saturating_add(area.height);
    for layout in &layouts {
        if layout.y_start.saturating_add(layout.height) <= viewport_top {
            continue;
        }
        if layout.y_start >= viewport_bottom {
            break;
        }
        render_segment_no_cursor(
            frame,
            area,
            doc,
            layout,
            viewport_top,
            viewport_left,
            search_pattern,
            cards,
            result_viewport_top,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn render_segment_no_cursor(
    frame: &mut Frame,
    editor_area: Rect,
    doc: &Document,
    layout: &SegmentLayout,
    viewport_top: u16,
    viewport_left: u16,
    search_pattern: Option<&str>,
    cards: &CardInputs<'_>,
    result_viewport_top: &mut std::collections::HashMap<usize, u16>,
) {
    let seg = match doc.segments().get(layout.segment_idx) {
        Some(s) => s,
        None => return,
    };
    let top_skip = viewport_top.saturating_sub(layout.y_start);
    let visible_height = layout.height.saturating_sub(top_skip).min(
        editor_area
            .height
            .saturating_sub(layout.y_start.saturating_sub(viewport_top)),
    );
    if visible_height == 0 {
        return;
    }
    let y_in_editor = layout.y_start.saturating_sub(viewport_top);
    let area = Rect {
        x: editor_area.x,
        y: editor_area.y + y_in_editor,
        width: editor_area.width,
        height: visible_height,
    };
    match seg {
        Segment::Prose(rope) => {
            // The pan follows the cursor's segment even on the
            // no-cursor path — the prompt hiding the caret must not
            // snap the panned text back to column zero.
            let left = segment_pan(doc, layout.segment_idx, viewport_left);
            prose::render_prose(frame, area, rope, top_skip as usize, left);
            if let Some(pattern) = search_pattern {
                overlay::overlay_search_highlights(
                    frame,
                    area,
                    rope,
                    top_skip as usize,
                    pattern,
                    left,
                );
            }
        }
        Segment::Block(b) => {
            // Modal-cursor / prompt mode → no selected row, but the
            // result table can still own a stored viewport_top from
            // a previous focus. Pass it through so the renderer keeps
            // the scroll position stable.
            let viewport_slot = result_viewport_top.get_mut(&layout.segment_idx);
            // The cursor's block keeps its fence rows: the layout sized
            // the card with them, and a prompt or modal over it must not
            // leave those rows blank. No focus border without a caret.
            let view = blocks::CardView {
                selected: cursor_block(doc) == Some(layout.segment_idx),
                focused: false,
                selected_row: None,
                result_tab: cards.result_tabs.get(&b.id).copied().unwrap_or_default(),
                body_left: segment_pan(doc, layout.segment_idx, viewport_left),
                marks: cards.marks.get(&layout.segment_idx),
                hints: cards.hints,
            };
            super::clip::render_clipped(frame, area, layout.height, top_skip, |f, r| {
                blocks::render_block_with_selection(f, r, b, &view, viewport_slot, cards.names);
            });
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_document(
    frame: &mut Frame,
    area: Rect,
    doc: &Document,
    viewport_top: u16,
    viewport_left: u16,
    search_pattern: Option<&str>,
    cards: &CardInputs<'_>,
    result_viewport_top: &mut std::collections::HashMap<usize, u16>,
) {
    let layouts = layout_document(doc, area.width);
    let cursor = doc.cursor();
    let viewport_bottom = viewport_top.saturating_add(area.height);

    for layout in &layouts {
        if layout.y_start.saturating_add(layout.height) <= viewport_top {
            continue;
        }
        if layout.y_start >= viewport_bottom {
            break;
        }
        render_segment(
            frame,
            area,
            doc,
            layout,
            cursor,
            viewport_top,
            viewport_left,
            search_pattern,
            cards,
            result_viewport_top,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn render_segment(
    frame: &mut Frame,
    editor_area: Rect,
    doc: &Document,
    layout: &SegmentLayout,
    cursor: Cursor,
    viewport_top: u16,
    viewport_left: u16,
    search_pattern: Option<&str>,
    cards: &CardInputs<'_>,
    result_viewport_top: &mut std::collections::HashMap<usize, u16>,
) {
    let seg = match doc.segments().get(layout.segment_idx) {
        Some(s) => s,
        None => return,
    };

    // Viewport clipping. `top_skip` is how many rows of this segment
    // are above the viewport top — they'll be drawn off-screen.
    let top_skip = viewport_top.saturating_sub(layout.y_start);
    let visible_height = layout.height.saturating_sub(top_skip).min(
        editor_area
            .height
            .saturating_sub(layout.y_start.saturating_sub(viewport_top)),
    );
    if visible_height == 0 {
        return;
    }
    let y_in_editor = layout.y_start.saturating_sub(viewport_top);
    let area = Rect {
        x: editor_area.x,
        y: editor_area.y + y_in_editor,
        width: editor_area.width,
        height: visible_height,
    };

    match seg {
        Segment::Prose(rope) => {
            let left = segment_pan(doc, layout.segment_idx, viewport_left);
            prose::render_prose(frame, area, rope, top_skip as usize, left);
            if let Some(pattern) = search_pattern {
                overlay::overlay_search_highlights(
                    frame,
                    area,
                    rope,
                    top_skip as usize,
                    pattern,
                    left,
                );
            }
            if let Cursor::InProse { segment_idx, .. } = cursor {
                if segment_idx == layout.segment_idx {
                    cursor::render_prose_cursor(frame, area, rope, cursor, top_skip as usize, left);
                }
            }
        }
        Segment::Block(b) => {
            // The block is "focused" whenever the cursor lives inside
            // it — drives the border highlight and tells the cursor
            // renderer where to park the terminal caret.
            let in_block = matches!(
                cursor,
                Cursor::InBlock { segment_idx, .. } if segment_idx == layout.segment_idx
            );
            let in_result = matches!(
                cursor,
                Cursor::InBlockResult { segment_idx, .. } if segment_idx == layout.segment_idx
            );
            let focused = in_block || in_result;
            let selected_row = match cursor {
                Cursor::InBlockResult { segment_idx, row } if segment_idx == layout.segment_idx => {
                    Some(row)
                }
                _ => None,
            };
            // Cards lay out against their full height; a card cut by
            // the viewport edge is rendered whole off-screen and only
            // its visible rows are copied (see `clip`).
            //
            // For DB result blocks: hand the renderer a mut slot in
            // `result_viewport_top` so the table's scroll persists
            // across frames (cursor floats inside the visible window
            // — same feel as the editor pane scroll).
            let viewport_slot: Option<&mut u16> = if in_result {
                Some(result_viewport_top.entry(layout.segment_idx).or_insert(0))
            } else {
                result_viewport_top.get_mut(&layout.segment_idx)
            };
            let body_left = segment_pan(doc, layout.segment_idx, viewport_left);
            let view = blocks::CardView {
                selected: focused,
                focused,
                selected_row,
                result_tab: cards.result_tabs.get(&b.id).copied().unwrap_or_default(),
                body_left,
                marks: cards.marks.get(&layout.segment_idx),
                hints: cards.hints,
            };
            super::clip::render_clipped(frame, area, layout.height, top_skip, |f, r| {
                blocks::render_block_with_selection(f, r, b, &view, viewport_slot, cards.names);
            });
            if let (true, Cursor::InBlock { offset, .. }) = (in_block, cursor) {
                place_block_caret(frame, area, top_skip, layout.height, b, offset, body_left);
            }
        }
    }
}

/// Park the terminal caret inside a block card. Rows are relative to
/// the card's top: border, header bar, fence header (row 2), body
/// (rows 3..), and the closer — right under the body for HTTP/DB cards
/// (their result panel follows), else one row above the footer bar.
/// A caret on a row scrolled out of the viewport is not drawn.
fn place_block_caret(
    frame: &mut Frame,
    area: Rect,
    top_skip: u16,
    full_height: u16,
    b: &crate::buffer::block::BlockNode,
    offset: usize,
    body_left: u16,
) {
    use crate::buffer::block::{raw_section_at, RawSection};
    if area.width <= 1 || full_height <= 4 {
        return;
    }
    let raw = &b.raw;
    let line_idx = raw.char_to_line(offset.min(raw.len_chars()));
    let col = offset.saturating_sub(raw.line_to_char(line_idx));
    let max_x = area.x.saturating_add(area.width.saturating_sub(2));
    let fence_x = || {
        Some(
            area.x
                .saturating_add(1)
                .saturating_add(col as u16)
                .min(max_x),
        )
    };
    let (x, rel_y) = match raw_section_at(raw, offset) {
        RawSection::Body { line, .. } => {
            let cursor_x = crate::buffer::viewport2d::display_col(raw.line(line_idx).chars(), col);
            let x = crate::buffer::viewport2d::project_x(
                cursor_x,
                body_left,
                area.x.saturating_add(1),
                area.width.saturating_sub(2),
            );
            let rel_y = 3u16
                .saturating_add(line as u16)
                .min(full_height.saturating_sub(3));
            (x, rel_y)
        }
        RawSection::Header => (fence_x(), 2),
        RawSection::Closer => {
            let rel_y = if b.is_http() || b.is_db() || b.is_shell() {
                let body_height = crate::buffer::block::body_line_count(raw).max(1) as u16;
                3 + body_height
            } else {
                full_height.saturating_sub(3)
            };
            (fence_x(), rel_y)
        }
    };
    if let (Some(x), Some(y)) = (x, super::clip::visible_row(area, top_skip, rel_y)) {
        frame.set_cursor_position((x, y));
    }
}

#[cfg(test)]
#[path = "document_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "document_lsp_tests.rs"]
mod lsp_tests;
