//! What an edit command covers, resolved inside the cursor's prose run:
//! chars, whole lines, a motion's range, a text object, the visual
//! selection, or an earlier selection's extent replayed by `.`.

use ropey::Rope;

use super::{line_bounds, prose_cursor};
use crate::buffer::{Cursor, Document};
use crate::input::types::{EditTarget, Operator, Region};
use crate::vim::op_range::{self, Span as OpSpan};
use crate::vim::textobject;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Span {
    /// Chars `[start, end)`.
    Chars(usize, usize),
    /// Lines `[first, last]`.
    Lines(usize, usize),
}

impl Span {
    /// Char range: lines run from the first one's start to the last
    /// one's end, without its line break.
    pub fn chars(self, rope: &Rope) -> (usize, usize) {
        match self {
            Span::Chars(s, e) => (s, e),
            Span::Lines(first, last) => (line_bounds(rope, first).0, line_bounds(rope, last).1),
        }
    }

    pub fn lines(self, rope: &Rope) -> (usize, usize) {
        match self {
            Span::Lines(first, last) => (first, last),
            Span::Chars(s, e) => (rope.char_to_line(s), rope.char_to_line(e.max(s + 1) - 1)),
        }
    }
}

/// `target` from the cursor, with `visual` = the selection's anchor and
/// linewise flag. `None` when it leaves the segment or covers nothing.
pub(crate) fn resolve(
    doc: &mut Document,
    target: EditTarget,
    count: usize,
    visual: Option<(Cursor, bool)>,
) -> Option<(usize, Span)> {
    let count = count.max(1);
    if let EditTarget::Motion(m) = target {
        return motion_span(doc, m, count);
    }
    if let EditTarget::TextObject(t) = target {
        let (seg, s, e) = textobject::compute_range_n(t, doc, count)?;
        let (_, _, rope) = prose_cursor(doc)?;
        let span = if textobject::is_linewise(t) {
            Span::Lines(rope.char_to_line(s), rope.char_to_line(e - 1))
        } else {
            Span::Chars(s, e)
        };
        return Some((seg, span));
    }
    let (seg, off, rope) = prose_cursor(doc)?;
    let line = rope.char_to_line(off);
    let last = rope.len_lines() - 1;
    let span = match target {
        EditTarget::Chars => {
            let (_, end) = line_bounds(rope, line);
            (off < end).then(|| Span::Chars(off, (off + count).min(end)))?
        }
        // A count with no line below to reach fails, like `2dd`.
        EditTarget::Lines if count > 1 && line == last => return None,
        EditTarget::Lines => Span::Lines(line, (line + count - 1).min(last)),
        EditTarget::Visual => {
            let (anchor, linewise) = visual?;
            let a = anchor_offset(anchor, seg)?;
            let (lo, hi) = (a.min(off), a.max(off));
            if linewise {
                Span::Lines(rope.char_to_line(lo), rope.char_to_line(hi))
            } else {
                Span::Chars(lo, (hi + 1).min(rope.len_chars()))
            }
        }
        EditTarget::Region(r) => region_span(rope, off, r),
        EditTarget::Motion(_) | EditTarget::TextObject(_) => unreachable!("handled above"),
    };
    Some((seg, span))
}

/// A motion's range as the operators see it (`:h exclusive` and the
/// rest), read with yank's rules since these edits keep the text's
/// length.
fn motion_span(
    doc: &mut Document,
    m: crate::input::types::Motion,
    count: usize,
) -> Option<(usize, Span)> {
    let OpSpan::Text { seg, range, .. } =
        op_range::motion_span(Operator::Yank, m, count, doc, 0, None)
    else {
        return None;
    };
    let (_, _, rope) = prose_cursor(doc)?;
    let span = if range.linewise {
        Span::Lines(
            rope.char_to_line(range.start),
            rope.char_to_line(range.end.max(range.start + 1) - 1),
        )
    } else {
        Span::Chars(range.start, range.end)
    };
    Some((seg, span))
}

/// A visual anchor in the cursor's segment, swapped blocks included.
fn anchor_offset(anchor: Cursor, seg: usize) -> Option<usize> {
    match anchor {
        Cursor::InProse {
            segment_idx,
            offset,
        }
        | Cursor::InBlock {
            segment_idx,
            offset,
        } if segment_idx == seg => Some(offset),
        _ => None,
    }
}

fn region_span(rope: &Rope, off: usize, r: Region) -> Span {
    let line = rope.char_to_line(off);
    let last_line = (line + r.lines.max(1) - 1).min(rope.len_lines() - 1);
    if r.linewise {
        return Span::Lines(line, last_line);
    }
    if last_line == line {
        let (_, end) = line_bounds(rope, line);
        return Span::Chars(off, (off + r.cols.max(1)).min(end.max(off + 1)));
    }
    let (start, end) = line_bounds(rope, last_line);
    Span::Chars(off, (start + r.cols + 1).min(end.max(start + 1)))
}

/// The extent of a visual selection, for `.` to replay from the cursor.
pub(crate) fn region_of(rope: &Rope, anchor: usize, cursor: usize, linewise: bool) -> Region {
    let (lo, hi) = (anchor.min(cursor), anchor.max(cursor));
    let (l0, l1) = (rope.char_to_line(lo), rope.char_to_line(hi));
    let cols = if l0 == l1 {
        hi - lo + 1
    } else {
        hi - rope.line_to_char(l1)
    };
    Region {
        lines: l1 - l0 + 1,
        cols,
        linewise,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::types::{Motion, TextObject};

    fn doc_at(text: &str, offset: usize) -> Document {
        let mut d = Document::from_plain(text);
        d.set_cursor(Cursor::InProse {
            segment_idx: 0,
            offset,
        });
        d
    }

    fn span(text: &str, offset: usize, t: EditTarget, count: usize) -> Option<Span> {
        let mut d = doc_at(text, offset);
        resolve(
            &mut d,
            t,
            count,
            Some((
                Cursor::InProse {
                    segment_idx: 0,
                    offset: 0,
                },
                false,
            )),
        )
        .map(|(_, s)| s)
    }

    #[test]
    fn chars_and_lines() {
        assert_eq!(
            span("abc\nd", 1, EditTarget::Chars, 5),
            Some(Span::Chars(1, 3))
        );
        assert_eq!(span("abc\n", 4, EditTarget::Chars, 1), None);
        assert_eq!(
            span("a\nb\nc", 2, EditTarget::Lines, 9),
            Some(Span::Lines(1, 2))
        );
    }

    #[test]
    fn motions_and_objects() {
        let w = EditTarget::Motion(Motion::WordForward);
        assert_eq!(span("ab cd", 0, w, 1), Some(Span::Chars(0, 3)));
        let e = EditTarget::Motion(Motion::WordEnd);
        assert_eq!(span("ab cd", 0, e, 1), Some(Span::Chars(0, 2)));
        let j = EditTarget::Motion(Motion::Down);
        assert_eq!(span("a\nb", 0, j, 1), Some(Span::Lines(0, 1)));
        assert_eq!(span("ab", 0, EditTarget::Motion(Motion::Left), 1), None);
        let iw = EditTarget::TextObject(TextObject::Word { around: false });
        assert_eq!(span("ab cd", 4, iw, 1), Some(Span::Chars(3, 5)));
        let ip = EditTarget::TextObject(TextObject::Paragraph { around: false });
        assert_eq!(span("a\nb\n\nc", 0, ip, 1), Some(Span::Lines(0, 1)));
    }

    #[test]
    fn visual_and_regions() {
        assert_eq!(
            span("abcd", 2, EditTarget::Visual, 1),
            Some(Span::Chars(0, 3))
        );
        let mut d = doc_at("abcd", 2);
        assert_eq!(resolve(&mut d, EditTarget::Visual, 1, None), None);
        let line = Region {
            lines: 2,
            cols: 0,
            linewise: true,
        };
        assert_eq!(
            span("a\nb\nc", 2, EditTarget::Region(line), 1),
            Some(Span::Lines(1, 2))
        );
        let chars = Region {
            lines: 1,
            cols: 2,
            linewise: false,
        };
        assert_eq!(
            span("abcd", 1, EditTarget::Region(chars), 1),
            Some(Span::Chars(1, 3))
        );
        let multi = Region {
            lines: 2,
            cols: 1,
            linewise: false,
        };
        assert_eq!(
            span("abc\ndef", 1, EditTarget::Region(multi), 1),
            Some(Span::Chars(1, 6))
        );
    }

    #[test]
    fn region_of_a_selection() {
        let rope = Rope::from_str("abc\ndef");
        assert_eq!(
            region_of(&rope, 2, 0, false),
            Region {
                lines: 1,
                cols: 3,
                linewise: false
            }
        );
        assert_eq!(
            region_of(&rope, 1, 5, false),
            Region {
                lines: 2,
                cols: 1,
                linewise: false
            }
        );
        assert_eq!(Span::Lines(0, 1).chars(&rope), (0, 7));
        assert_eq!(Span::Chars(1, 5).lines(&rope), (0, 1));
    }
}
