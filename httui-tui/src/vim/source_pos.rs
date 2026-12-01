//! `(line, col)` positions over a document's source text — the frame
//! marks and vim's undo-cursor rule work in, independent of how the
//! text is split into prose / block segments.

use crate::buffer::{Cursor, Document};

/// `(line, col)`, both 0-based, col in chars.
pub type Pos = (usize, usize);

/// The cursor as a [`Pos`]; `None` on a block result row.
pub fn cursor_pos(doc: &Document) -> Option<Pos> {
    let (seg, off) = match doc.cursor() {
        Cursor::InProse {
            segment_idx,
            offset,
        }
        | Cursor::InBlock {
            segment_idx,
            offset,
        } => (segment_idx, offset),
        Cursor::InBlockResult { .. } => return None,
    };
    let global = doc.source_offset_for(seg, off);
    let mut pos = (0, 0);
    for c in doc.source_text().chars().take(global) {
        pos = if c == '\n' {
            (pos.0 + 1, 0)
        } else {
            (pos.0, pos.1 + 1)
        };
    }
    Some(pos)
}

/// Lines of `text` as vim sees them: the final newline ends the last
/// line instead of starting an empty one.
pub fn lines(text: &str) -> Vec<&str> {
    text.strip_suffix('\n')
        .unwrap_or(text)
        .split('\n')
        .collect()
}

pub fn first_non_blank(line: &str) -> usize {
    line.chars().take_while(|c| matches!(c, ' ' | '\t')).count()
}

/// The cursor at `pos`, pulled inside the document and onto a char of
/// its line (normal mode never rests past the last one).
pub fn cursor_at(doc: &Document, pos: Pos) -> Cursor {
    let text = doc.source_text();
    let lines = lines(&text);
    let line = pos.0.min(lines.len() - 1);
    let len = lines[line].chars().count();
    let col = pos.1.min(len.saturating_sub(1));
    let before: usize = lines[..line].iter().map(|l| l.chars().count() + 1).sum();
    doc.cursor_at_source_offset(before + col)
}

/// Where vim leaves the cursor after an undo or redo turned `before`
/// into `after`: on the first changed line — or on `saved` (the cursor
/// the change started from) when that sits in or next to the changed
/// run — keeping `saved`'s column on its own line, else the line's
/// first non-blank. `None` when nothing changed.
pub fn undo_cursor(before: &str, after: &str, saved: Pos) -> Option<Pos> {
    let b = lines(before);
    let a = lines(after);
    let top = b.iter().zip(&a).take_while(|(x, y)| x == y).count();
    if top == b.len() && top == a.len() {
        return None;
    }
    let room = b.len().min(a.len()) - top;
    let suffix = (0..room)
        .take_while(|&i| b[b.len() - 1 - i] == a[a.len() - 1 - i])
        .count();
    let newsize = a.len() - suffix - top;
    // Repeated lines let the changed run slide (`J` onto a blank line
    // before more blanks); vim knows the run the change saved, so
    // `saved` counts as in it when it is in either extreme.
    let short = b.len().min(a.len());
    let tail = (0..short)
        .take_while(|&i| b[b.len() - 1 - i] == a[a.len() - 1 - i])
        .count();
    let high = top.min(short - tail);
    let near = |top: usize, size: usize| saved.0 + 1 >= top && saved.0 <= top + size;
    let mut line = if near(top, newsize) || near(high, a.len() - tail - high) {
        saved.0
    } else {
        top
    };
    if saved.0 + 1 == line && line > 0 {
        line -= 1;
    }
    let line = line.min(a.len() - 1);
    let col = if saved.0 == line {
        saved.1
    } else {
        first_non_blank(a[line])
    };
    Some((line, col))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_pos_and_cursor_at_round_trip_across_segments() {
        let doc = Document::from_markdown("ab\n\n```http alias=a\nGET /x\n```\n\ntail\n").unwrap();
        let mut d = doc;
        for pos in [(0, 1), (3, 2), (6, 3)] {
            let c = cursor_at(&d, pos);
            d.set_cursor(c);
            assert_eq!(cursor_pos(&d), Some(pos), "{pos:?}");
        }
        assert_eq!(cursor_pos(&d).map(|p| p.0), Some(6));
        let clamped = cursor_at(&d, (99, 99));
        d.set_cursor(clamped);
        assert_eq!(cursor_pos(&d), Some((6, 3)));
    }

    #[test]
    fn result_rows_have_no_position() {
        let mut d = Document::from_markdown("x\n").unwrap();
        d.set_cursor(Cursor::InBlockResult {
            segment_idx: 0,
            row: 0,
        });
        assert_eq!(cursor_pos(&d), None);
    }

    #[test]
    fn undo_cursor_follows_vims_rule() {
        // Undoing `dd` of line 0 from column 0: back on line 0, col 0.
        assert_eq!(undo_cursor("b\nc\n", "  a\nb\nc\n", (0, 0)), Some((0, 0)));
        // Saved cursor in the changed run keeps its column.
        assert_eq!(undo_cursor("a\nxc\n", "a\nxbc\n", (1, 1)), Some((1, 1)));
        // Saved cursor elsewhere: first changed line, first non-blank.
        assert_eq!(
            undo_cursor("a\nb\nc\nd\n", "a\nb\nc\n  e\n", (0, 0)),
            Some((3, 2))
        );
        // One line below the saved line (`o`): back to the saved line.
        assert_eq!(undo_cursor("a\nZ\nb\n", "a\nb\n", (0, 0)), Some((0, 0)));
        assert_eq!(undo_cursor("same\n", "same\n", (0, 0)), None);
        // `J` onto a blank line before more blanks: the changed run can
        // slide down; the saved line still counts as in it.
        assert_eq!(undo_cursor("a\n\nb\n", "a\n\n\nb\n", (0, 1)), Some((0, 1)));
    }
}
