//! Edits outside the d / c / y engine — join, replace, case, shift,
//! increment — as pure planners over the cursor's prose rope (a block
//! is promoted to prose by the swap before they run). Each returns a
//! [`Splice`], which the applier runs as one undo step.

pub(crate) mod case;
pub(crate) mod incr;
pub(crate) mod join;
pub(crate) mod range;
pub(crate) mod replace;
pub(crate) mod shift;
mod state;

use ropey::Rope;

use crate::buffer::{Cursor, Document, Segment};

pub use state::EditState;

/// Replace chars `[start, end)` of prose segment `segment_idx` with
/// `text`, then park the cursor at `cursor` (an offset after the edit).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Splice {
    pub segment_idx: usize,
    pub start: usize,
    pub end: usize,
    pub text: String,
    pub cursor: usize,
}

impl Splice {
    pub fn apply(&self, doc: &mut Document) {
        if self.end > self.start {
            doc.delete_range_in_segment(self.segment_idx, self.start, self.end);
        }
        if !self.text.is_empty() {
            doc.insert_text_in_segment(self.segment_idx, self.start, &self.text);
        }
        doc.set_cursor(Cursor::InProse {
            segment_idx: self.segment_idx,
            offset: self.cursor,
        });
        doc.mark_dirty();
    }
}

/// The cursor's prose segment, offset and rope.
pub(crate) fn prose_cursor(doc: &Document) -> Option<(usize, usize, &Rope)> {
    let Cursor::InProse {
        segment_idx,
        offset,
    } = doc.cursor()
    else {
        return None;
    };
    match doc.segments().get(segment_idx)? {
        Segment::Prose(rope) => Some((segment_idx, offset.min(rope.len_chars()), rope)),
        Segment::Block(_) => None,
    }
}

/// `(start, end)` of `line`'s text, `end` on its `\n` (or the rope end).
pub(crate) fn line_bounds(rope: &Rope, line: usize) -> (usize, usize) {
    let start = rope.line_to_char(line);
    let end = if line + 1 < rope.len_lines() {
        rope.line_to_char(line + 1) - 1
    } else {
        rope.len_chars()
    };
    (start, end)
}

/// `line`'s text without its `\n`.
pub(crate) fn line_text(rope: &Rope, line: usize) -> String {
    let (start, end) = line_bounds(rope, line);
    rope.slice(start..end).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splice_replaces_and_moves_the_cursor() {
        let mut d = Document::from_plain("hello world");
        Splice {
            segment_idx: 0,
            start: 0,
            end: 5,
            text: "HEY".into(),
            cursor: 2,
        }
        .apply(&mut d);
        assert_eq!(d.source_text(), "HEY world");
        assert_eq!(prose_cursor(&d).map(|c| c.1), Some(2));
        Splice {
            segment_idx: 0,
            start: 3,
            end: 3,
            text: String::new(),
            cursor: 0,
        }
        .apply(&mut d);
        assert_eq!(d.source_text(), "HEY world");
        assert!(d.is_dirty());
    }

    #[test]
    fn lines_and_cursor_lookup() {
        let rope = Rope::from_str("ab\ncd");
        assert_eq!(line_bounds(&rope, 0), (0, 2));
        assert_eq!(line_bounds(&rope, 1), (3, 5));
        assert_eq!(line_text(&rope, 1), "cd");
        let mut d = Document::from_markdown("```http\nGET /\n```\n").unwrap();
        let block = d.segments().iter().position(Segment::is_block).unwrap();
        d.set_cursor(Cursor::InBlock {
            segment_idx: block,
            offset: 0,
        });
        assert!(prose_cursor(&d).is_none());
        d.set_cursor(Cursor::InProse {
            segment_idx: block,
            offset: 0,
        });
        assert!(
            prose_cursor(&d).is_none(),
            "prose cursor on a block segment"
        );
    }
}
