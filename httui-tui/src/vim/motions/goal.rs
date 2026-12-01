//! Column bookkeeping for vertical motions: which virtual column a run
//! of Up/Down aims for, and where that column falls on a target line.
//! Columns are vim's virtual columns — wide chars take two cells, a
//! tab reaches the next tabstop — so a caret keeps its column across
//! lines holding either. `u16::MAX` is vim's `$` column: every line's
//! end.

use ropey::Rope;

use crate::buffer::viewport2d::{char_col_at_virtual, virtual_col};
use crate::buffer::{Cursor, Document, Segment};

use super::helpers::block_at;

/// How the cursor stands on a line, for vertical motions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Caret {
    /// Vim normal mode: on a char, never past the last one.
    Block,
    /// Vim visual mode: on a char, or on a line's end (selecting its
    /// line break).
    BlockOrEnd,
    /// Between chars (vim insert, the standard profile).
    Between,
}

/// The column a vertical motion starting now aims for: the stored goal
/// while the cursor is where the last vertical motion left it, else
/// the cursor's own column. A caret between chars sits at the start of
/// a tab, a block cursor on its last cell.
pub(super) fn current(doc: &Document, caret: Caret) -> u16 {
    doc.goal_col()
        .unwrap_or_else(|| cursor_col(doc, caret != Caret::Between))
}

/// `cursor` moved to column `goal` on its own line, clamped to the
/// line's content: onto its last char for a block cursor, up to its
/// end otherwise. Result-panel rows have no column and pass through.
pub(super) fn aim(doc: &Document, cursor: Cursor, goal: u16, caret: Caret) -> Cursor {
    match cursor {
        Cursor::InProse {
            segment_idx,
            offset,
        } => match doc.segments().get(segment_idx) {
            Some(Segment::Prose(rope)) => Cursor::InProse {
                segment_idx,
                offset: offset_at(rope, offset, goal, caret),
            },
            _ => cursor,
        },
        Cursor::InBlock {
            segment_idx,
            offset,
        } => match block_at(doc, segment_idx) {
            Some(b) => Cursor::InBlock {
                segment_idx,
                offset: offset_at(&b.raw, offset, goal, caret),
            },
            None => cursor,
        },
        Cursor::InBlockResult { .. } => cursor,
    }
}

fn cursor_col(doc: &Document, tab_end: bool) -> u16 {
    match doc.cursor() {
        Cursor::InProse {
            segment_idx,
            offset,
        } => match doc.segments().get(segment_idx) {
            Some(Segment::Prose(rope)) => line_col(rope, offset, tab_end),
            _ => 0,
        },
        Cursor::InBlock {
            segment_idx,
            offset,
        } => block_at(doc, segment_idx).map_or(0, |b| line_col(&b.raw, offset, tab_end)),
        Cursor::InBlockResult { .. } => 0,
    }
}

fn line_col(rope: &Rope, offset: usize, tab_end: bool) -> u16 {
    let off = offset.min(rope.len_chars());
    let line = rope.char_to_line(off);
    virtual_col(
        rope.line(line).chars(),
        off - rope.line_to_char(line),
        tab_end,
    )
}

fn offset_at(rope: &Rope, offset: usize, goal: u16, caret: Caret) -> usize {
    let line = rope.char_to_line(offset.min(rope.len_chars()));
    let chars = rope.line(line).chars();
    let len = rope.line(line).chars().take_while(|c| *c != '\n').count();
    let col = char_col_at_virtual(chars, goal);
    let col = if caret == Caret::Block {
        col.min(len.saturating_sub(1))
    } else {
        col
    };
    rope.line_to_char(line) + col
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
        assert_eq!(current(&d, Caret::Block), 4, "a b 日 = 1 + 1 + 2 cells");
    }

    #[test]
    fn a_block_cursor_on_a_tab_stands_on_its_last_cell() {
        let mut d = Document::from_plain("\tx");
        assert_eq!(current(&d, Caret::Block), 7);
        assert_eq!(current(&d, Caret::Between), 0);
        assert_eq!(current(&d, Caret::BlockOrEnd), 7, "visual: a block too");
        d.set_cursor(prose(1));
        assert_eq!(current(&d, Caret::Block), 8);
    }

    #[test]
    fn current_prefers_a_live_goal() {
        let mut d = Document::from_plain("abc\nxy");
        d.set_cursor(prose(1));
        d.set_goal_col(9);
        assert_eq!(current(&d, Caret::Block), 9);
    }

    #[test]
    fn aim_lands_on_the_goal_or_the_line_end() {
        let d = Document::from_plain("abcdef\nxy\n\n");
        assert_eq!(aim(&d, prose(0), 4, Caret::Block), prose(4));
        assert_eq!(
            aim(&d, prose(7), 4, Caret::Block),
            prose(8),
            "block cursor: last char"
        );
        assert_eq!(
            aim(&d, prose(7), 4, Caret::Between),
            prose(9),
            "caret: past it"
        );
        assert_eq!(aim(&d, prose(7), 4, Caret::BlockOrEnd), prose(9), "visual");
        assert_eq!(aim(&d, prose(7), u16::MAX, Caret::Block), prose(8));
        assert_eq!(aim(&d, prose(10), 3, Caret::Block), prose(10), "empty line");
    }

    #[test]
    fn aim_counts_tabs_to_the_next_stop() {
        let d = Document::from_plain("abcdefghij\n\tab");
        assert_eq!(
            aim(&d, prose(11), 5, Caret::Block),
            prose(11),
            "inside the tab"
        );
        assert_eq!(aim(&d, prose(11), 9, Caret::Block), prose(13));
    }

    #[test]
    fn aim_keeps_result_rows_and_foreign_segments() {
        let d = Document::from_plain("abc");
        let row = Cursor::InBlockResult {
            segment_idx: 0,
            row: 2,
        };
        assert_eq!(aim(&d, row, 5, Caret::Block), row);
        let block = Cursor::InBlock {
            segment_idx: 0,
            offset: 0,
        };
        assert_eq!(aim(&d, block, 5, Caret::Block), block, "segment 0 is prose");
        let stray = Cursor::InProse {
            segment_idx: 9,
            offset: 0,
        };
        assert_eq!(aim(&d, stray, 5, Caret::Block), stray);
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
        assert_eq!(current(&d, Caret::Block), 6);
        let header = Cursor::InBlock {
            segment_idx: idx,
            offset: 0,
        };
        assert_eq!(
            aim(&d, header, 3, Caret::Block),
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
        assert_eq!(current(&d, Caret::Block), 0, "a result row has no column");
    }

    #[test]
    fn columns_of_a_missing_segment_are_zero() {
        let mut d = Document::from_plain("abc");
        d.set_cursor(Cursor::InBlock {
            segment_idx: 0,
            offset: 2,
        });
        assert_eq!(current(&d, Caret::Block), 0);
        d.set_cursor(Cursor::InProse {
            segment_idx: 4,
            offset: 2,
        });
        assert_eq!(current(&d, Caret::Block), 0);
    }
}
