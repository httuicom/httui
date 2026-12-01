//! Column bookkeeping for vertical motions: which display column a run
//! of Up/Down aims for, and where that column falls on a target line.
//! Columns are display cells (the renderer's unit), so a caret keeps
//! its screen column across lines holding wide chars.

use ropey::Rope;

use crate::buffer::viewport2d::{char_col_at, display_col};
use crate::buffer::{Cursor, Document, Segment};

use super::helpers::block_at;

/// The column a vertical motion starting now aims for: the stored goal
/// while the cursor is where the last vertical motion left it, else
/// the cursor's own display column.
pub(super) fn current(doc: &Document) -> u16 {
    doc.goal_col().unwrap_or_else(|| cursor_display_col(doc))
}

/// `cursor` moved to display column `goal` on its own line, clamped to
/// the line's content. Result-panel rows have no column and pass
/// through.
pub(super) fn aim(doc: &Document, cursor: Cursor, goal: u16) -> Cursor {
    match cursor {
        Cursor::InProse {
            segment_idx,
            offset,
        } => match doc.segments().get(segment_idx) {
            Some(Segment::Prose(rope)) => Cursor::InProse {
                segment_idx,
                offset: offset_at(rope, offset, goal),
            },
            _ => cursor,
        },
        Cursor::InBlock {
            segment_idx,
            offset,
        } => match block_at(doc, segment_idx) {
            Some(b) => Cursor::InBlock {
                segment_idx,
                offset: offset_at(&b.raw, offset, goal),
            },
            None => cursor,
        },
        Cursor::InBlockResult { .. } => cursor,
    }
}

fn cursor_display_col(doc: &Document) -> u16 {
    match doc.cursor() {
        Cursor::InProse {
            segment_idx,
            offset,
        } => match doc.segments().get(segment_idx) {
            Some(Segment::Prose(rope)) => line_display_col(rope, offset),
            _ => 0,
        },
        Cursor::InBlock {
            segment_idx,
            offset,
        } => block_at(doc, segment_idx).map_or(0, |b| line_display_col(&b.raw, offset)),
        Cursor::InBlockResult { .. } => 0,
    }
}

fn line_display_col(rope: &Rope, offset: usize) -> u16 {
    let off = offset.min(rope.len_chars());
    let line = rope.char_to_line(off);
    display_col(rope.line(line).chars(), off - rope.line_to_char(line))
}

fn offset_at(rope: &Rope, offset: usize, goal: u16) -> usize {
    let line = rope.char_to_line(offset.min(rope.len_chars()));
    rope.line_to_char(line) + char_col_at(rope.line(line).chars(), goal)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prose(offset: usize) -> Cursor {
        Cursor::InProse {
            segment_idx: 0,
            offset,
        }
    }

    #[test]
    fn current_reads_the_cursor_column_without_a_goal() {
        let mut d = Document::from_plain("ab日c\nxy");
        d.set_cursor(prose(3));
        assert_eq!(current(&d), 4, "a b 日 = 1 + 1 + 2 cells");
    }

    #[test]
    fn current_prefers_a_live_goal() {
        let mut d = Document::from_plain("abc\nxy");
        d.set_cursor(prose(1));
        d.set_goal_col(9);
        assert_eq!(current(&d), 9);
    }

    #[test]
    fn aim_lands_on_the_goal_or_the_line_end() {
        let d = Document::from_plain("abcdef\nxy\n");
        assert_eq!(aim(&d, prose(0), 4), prose(4));
        assert_eq!(aim(&d, prose(7), 4), prose(9), "xy is two chars long");
    }

    #[test]
    fn aim_keeps_result_rows_and_foreign_segments() {
        let d = Document::from_plain("abc");
        let row = Cursor::InBlockResult {
            segment_idx: 0,
            row: 2,
        };
        assert_eq!(aim(&d, row, 5), row);
        let block = Cursor::InBlock {
            segment_idx: 0,
            offset: 0,
        };
        assert_eq!(aim(&d, block, 5), block, "segment 0 is prose");
        let stray = Cursor::InProse {
            segment_idx: 9,
            offset: 0,
        };
        assert_eq!(aim(&d, stray, 5), stray);
    }

    #[test]
    fn block_cursor_columns_read_the_raw_line() {
        let mut d = Document::from_markdown("```http alias=a\nGET https://x.test\n```\n").unwrap();
        let idx = d
            .segments()
            .iter()
            .position(|s| matches!(s, Segment::Block(_)))
            .unwrap();
        let line_start = block_at(&d, idx).unwrap().raw.line_to_char(1);
        d.set_cursor(Cursor::InBlock {
            segment_idx: idx,
            offset: line_start + 6,
        });
        assert_eq!(current(&d), 6);
        let header = Cursor::InBlock {
            segment_idx: idx,
            offset: 0,
        };
        assert_eq!(
            aim(&d, header, 3),
            Cursor::InBlock {
                segment_idx: idx,
                offset: 3
            }
        );
        let row = Cursor::InBlockResult {
            segment_idx: idx,
            row: 0,
        };
        d.set_cursor(row);
        assert_eq!(current(&d), 0, "a result row has no column");
    }

    #[test]
    fn columns_of_a_missing_segment_are_zero() {
        let mut d = Document::from_plain("abc");
        d.set_cursor(Cursor::InBlock {
            segment_idx: 0,
            offset: 2,
        });
        assert_eq!(current(&d), 0);
        d.set_cursor(Cursor::InProse {
            segment_idx: 4,
            offset: 2,
        });
        assert_eq!(current(&d), 0);
    }
}
