//! `H` / `M` / `L` — lines by their row on screen. Rows come from the
//! document layout, where block cards add chrome rows; a row inside a
//! card maps to the raw line drawn there (or the nearest one).

use crate::buffer::layout::{document_height, layout_document, SegmentLayout};
use crate::buffer::{Document, Segment};
use crate::input::types::Motion;

use super::env;
use super::flat::Flat;

/// First non-blank of the line `motion` picks: `count` lines below the
/// top / above the bottom row (clear of the scroll margin when the
/// view is scrolled there), or the middle of the visible text.
pub(super) fn target(doc: &Document, f: &Flat, motion: Motion, count: usize) -> usize {
    let env = env::get();
    let layouts = layout_document(doc, 80);
    let rows = document_height(&layouts).max(1);
    let top = env.viewport_top.min(rows - 1);
    let bottom = match env.viewport_height {
        0 => rows - 1,
        h => top.saturating_add(h).min(rows) - 1,
    };
    let off = u16::try_from(count.saturating_sub(1)).unwrap_or(u16::MAX);
    let margin = crate::app::SCROLL_OFF;
    let row = match motion {
        Motion::ScreenTop => {
            let off = if top > 0 { off.max(margin) } else { off };
            top.saturating_add(off).min(bottom)
        }
        Motion::ScreenBottom => {
            let off = if bottom + 1 < rows {
                off.max(margin)
            } else {
                off
            };
            bottom.saturating_sub(off).max(top)
        }
        _ => top + (bottom - top + 2) / 2 - 1,
    };
    f.first_non_blank(line_at_row(doc, f, &layouts, row))
}

fn line_at_row(doc: &Document, f: &Flat, layouts: &[SegmentLayout], row: u16) -> usize {
    let Some(l) = layouts.iter().rev().find(|l| l.y_start <= row) else {
        return 0;
    };
    let r = usize::from(row - l.y_start);
    let offset = match &doc.segments()[l.segment_idx] {
        Segment::Prose(rope) => rope.line_to_char(r.min(rope.len_lines() - 1)),
        Segment::Block(b) => {
            // Border and header bar come first; the fence header row
            // follows only while the cursor is in the card.
            let fence_shown = doc.cursor().segment_idx() == l.segment_idx;
            let raw_line = if fence_shown {
                r.saturating_sub(2)
            } else {
                r.saturating_sub(1)
            };
            b.raw.line_to_char(raw_line.min(b.raw.len_lines() - 1))
        }
    };
    f.line_of(doc.source_offset_for(l.segment_idx, offset).min(f.len()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vim::motions::env::MotionEnv;

    fn pick(doc: &Document, motion: Motion, count: usize, top: u16, height: u16) -> usize {
        env::set(MotionEnv {
            search: None,
            viewport_top: top,
            viewport_height: height,
        });
        let f = Flat::new(doc);
        f.line_of(target(doc, &f, motion, count))
    }

    #[test]
    fn small_documents_use_every_line() {
        let d = Document::from_markdown("a\n  b\nc\nd\n").unwrap();
        assert_eq!(pick(&d, Motion::ScreenTop, 1, 0, 0), 0);
        assert_eq!(pick(&d, Motion::ScreenTop, 2, 0, 0), 1);
        assert_eq!(pick(&d, Motion::ScreenBottom, 1, 0, 0), 3);
        assert_eq!(pick(&d, Motion::ScreenBottom, 3, 0, 0), 1);
        assert_eq!(pick(&d, Motion::ScreenMiddle, 1, 0, 0), 1);
        assert_eq!(pick(&d, Motion::ScreenMiddle, 1, 0, 30), 1);
    }

    #[test]
    fn scrolled_views_keep_clear_of_the_margin() {
        let text: String = (0..30).map(|i| format!("l{i}\n")).collect();
        let d = Document::from_markdown(&text).unwrap();
        assert_eq!(pick(&d, Motion::ScreenTop, 1, 10, 10), 13);
        assert_eq!(pick(&d, Motion::ScreenBottom, 1, 10, 10), 16);
        assert_eq!(pick(&d, Motion::ScreenMiddle, 1, 10, 10), 14);
    }

    #[test]
    fn rows_in_a_block_card_map_to_its_lines() {
        let d = Document::from_markdown("a\n```http\nGET /x\n```\nz\n").unwrap();
        assert_eq!(pick(&d, Motion::ScreenBottom, 1, 0, 0), 4);
        let f = Flat::new(&d);
        let layouts = layout_document(&d, 80);
        assert_eq!(line_at_row(&d, &f, &layouts, 3), 2, "first body row");
        assert_eq!(line_at_row(&d, &f, &layouts, 1), 1, "top border: the fence");
    }
}
