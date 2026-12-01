//! Text-object range computation. Operates on a single prose segment;
//! returns char ranges that the operator engine then deletes / changes
//! / yanks.
//!
//! Three families:
//! - **Word** (`iw`/`aw`): a run of same-class chars. Vim treats word
//!   chars (alphanumeric + `_`), punctuation, and whitespace as three
//!   distinct classes — a "word" is any run of one class.
//! - **Quote** (`i"`/`a"`/`i'`/`a'`/`` i` ``/`` a` ``): the text between
//!   the nearest pair of matching delimiters on the current line.
//! - **Pair** (`i(`/`a(`/`i{`/`a{`/`i[`/`a[`/`i<`/`a<`): the text
//!   between balanced bracket pairs (nested, multi-line OK).

use ropey::Rope;

use crate::buffer::{Cursor, Document, Segment};
use crate::vim::parser::TextObject;

/// Compute the char range `(segment_idx, start, end)` for a text object.
/// `end` is exclusive. Returns `None` for non-prose cursor positions or
/// when no matching object is found around the cursor.
pub fn compute_range(textobj: TextObject, doc: &Document) -> Option<(usize, usize, usize)> {
    compute_range_n(textobj, doc, 1)
}

/// [`compute_range`] for `count` sentences or paragraphs (`d2ap`);
/// other objects take one (the operator repeats words itself).
pub fn compute_range_n(
    textobj: TextObject,
    doc: &Document,
    count: usize,
) -> Option<(usize, usize, usize)> {
    if let TextObject::SearchMatch { forward } = textobj {
        return crate::vim::textobject_ext::search_match(doc, forward);
    }
    let Cursor::InProse {
        segment_idx,
        offset,
    } = doc.cursor()
    else {
        return None;
    };
    let rope = match doc.segments().get(segment_idx)? {
        Segment::Prose(r) => r,
        _ => return None,
    };
    let total = rope.len_chars();
    if total == 0 {
        return None;
    }
    let cursor = offset.min(total.saturating_sub(1));
    let count = count.max(1);

    let (start, end) = match textobj {
        TextObject::Word { around } => word_range(rope, cursor, around, false)?,
        TextObject::BigWord { around } => word_range(rope, cursor, around, true)?,
        TextObject::Quote { delim, around } => quote_range(rope, cursor, delim, around)?,
        TextObject::Pair {
            open,
            close,
            around,
        } => pair_range(rope, cursor, open, close, around)?,
        other => crate::vim::textobject_ext::range(rope, cursor, other, count)?,
    };

    if end <= start {
        return None;
    }
    Some((segment_idx, start, end))
}

/// Operators take these objects whole lines.
pub fn is_linewise(textobj: TextObject) -> bool {
    matches!(textobj, TextObject::Paragraph { .. })
}

// ───────────── word ─────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CharClass {
    Word,
    Punct,
    Space,
    Newline,
}

fn class(c: char, big: bool) -> CharClass {
    if c == '\n' {
        CharClass::Newline
    } else if c.is_whitespace() {
        CharClass::Space
    } else if big || c.is_alphanumeric() || c == '_' {
        CharClass::Word
    } else {
        CharClass::Punct
    }
}

/// `iw` / `aw`, or `iW` / `aW` when `big` (WORDs: any non-blank run).
fn word_range(rope: &Rope, cursor: usize, around: bool, big: bool) -> Option<(usize, usize)> {
    let class = |c: char| class(c, big);
    let total = rope.len_chars();
    let cls = class(rope.char(cursor));
    if cls == CharClass::Newline {
        return None;
    }

    // Run boundaries (same class, line-bound).
    let mut start = cursor;
    while start > 0 {
        let prev = rope.char(start - 1);
        if class(prev) != cls {
            break;
        }
        start -= 1;
    }
    let mut end = cursor + 1;
    while end < total {
        if class(rope.char(end)) != cls {
            break;
        }
        end += 1;
    }

    if !around {
        return Some((start, end));
    }

    // `aw`: extend to trailing whitespace (preferred), else leading.
    if cls != CharClass::Space {
        let mut t = end;
        while t < total && class(rope.char(t)) == CharClass::Space {
            t += 1;
        }
        if t > end {
            return Some((start, t));
        }
        let mut l = start;
        while l > 0 && class(rope.char(l - 1)) == CharClass::Space {
            l -= 1;
        }
        return Some((l, end));
    }
    // `aw` on whitespace itself: extend onto the adjacent word too, a
    // keyword or a run of punctuation. Vim attaches the trailing word;
    // fall back to leading.
    let wordy = |c: CharClass| matches!(c, CharClass::Word | CharClass::Punct);
    if end < total && wordy(class(rope.char(end))) {
        let next = class(rope.char(end));
        let mut t = end;
        while t < total && class(rope.char(t)) == next {
            t += 1;
        }
        return Some((start, t));
    }
    if start > 0 && wordy(class(rope.char(start - 1))) {
        let prev = class(rope.char(start - 1));
        let mut l = start;
        while l > 0 && class(rope.char(l - 1)) == prev {
            l -= 1;
        }
        return Some((l, end));
    }
    Some((start, end))
}

// ───────────── quote ─────────────

/// Vim's quote object on the cursor's line (a backslash escapes a
/// quote): off a quote, the nearest quotes before and after the cursor
/// pair up, or the first two ahead when none is before it; on a quote,
/// counting from the line start tells opening from closing. `a"` takes
/// the white space after the closing quote, or before the opening one
/// when none follows.
fn quote_range(rope: &Rope, cursor: usize, delim: char, around: bool) -> Option<(usize, usize)> {
    let total = rope.len_chars();
    if total == 0 {
        return None;
    }
    let cursor = cursor.min(total - 1);
    let line = rope.char_to_line(cursor);
    let start = rope.line_to_char(line);
    let mut end = start;
    while end < total && rope.char(end) != '\n' {
        end += 1;
    }
    let quotes: Vec<usize> = (start..end)
        .filter(|&i| rope.char(i) == delim && (i == start || rope.char(i - 1) != '\\'))
        .collect();
    let before = quotes.iter().filter(|&&q| q < cursor).count();
    let pair = if quotes.contains(&cursor) {
        if before % 2 == 0 {
            (cursor, *quotes.get(before + 1)?)
        } else {
            (quotes[before - 1], cursor)
        }
    } else if before > 0 {
        (quotes[before - 1], *quotes.get(before)?)
    } else {
        (*quotes.first()?, *quotes.get(1)?)
    };
    let (left, right) = pair;
    if !around {
        return Some((left + 1, right));
    }
    let blank = |i: usize| matches!(rope.char(i), ' ' | '\t');
    let mut hi = right + 1;
    while hi < end && blank(hi) {
        hi += 1;
    }
    let mut lo = left;
    if hi == right + 1 {
        while lo > start && blank(lo - 1) {
            lo -= 1;
        }
    }
    Some((lo, hi))
}

// ───────────── pair ─────────────

fn pair_range(
    rope: &Rope,
    cursor: usize,
    open: char,
    close: char,
    around: bool,
) -> Option<(usize, usize)> {
    let total = rope.len_chars();
    if total == 0 {
        return None;
    }
    let here = rope.char(cursor);

    let opener = if here == open {
        cursor
    } else if here == close {
        // Walk left for matching open.
        let mut depth = 1;
        let mut i = cursor;
        loop {
            if i == 0 {
                return None;
            }
            i -= 1;
            let c = rope.char(i);
            if c == close {
                depth += 1;
            } else if c == open {
                depth -= 1;
                if depth == 0 {
                    break i;
                }
            }
        }
    } else {
        // Walk left counting unmatched closes; first open with depth=0 wins.
        let mut depth = 0;
        let mut found = None;
        let mut i = cursor;
        loop {
            if i == 0 {
                break;
            }
            i -= 1;
            let c = rope.char(i);
            if c == close {
                depth += 1;
            } else if c == open {
                if depth == 0 {
                    found = Some(i);
                    break;
                }
                depth -= 1;
            }
        }
        found?
    };

    // Walk right from opener+1 for matching close.
    let mut depth = 1;
    let mut j = opener + 1;
    let closer = loop {
        if j >= total {
            return None;
        }
        let c = rope.char(j);
        if c == open {
            depth += 1;
        } else if c == close {
            depth -= 1;
            if depth == 0 {
                break j;
            }
        }
        j += 1;
    };

    if around {
        Some((opener, closer + 1))
    } else {
        Some((opener + 1, closer))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::Document;

    fn doc_with_cursor(md: &str, cursor: usize) -> Document {
        let mut d = Document::from_markdown(md).unwrap();
        d.set_cursor(Cursor::InProse {
            segment_idx: 0,
            offset: cursor,
        });
        d
    }

    fn slice(d: &Document, start: usize, end: usize) -> String {
        d.text_in_segment_range(0, start, end)
    }

    // ── word ──

    #[test]
    fn iw_inside_word() {
        let d = doc_with_cursor("hello world\n", 2);
        let (_, s, e) = compute_range(TextObject::Word { around: false }, &d).expect("iw range");
        assert_eq!(slice(&d, s, e), "hello");
    }

    #[test]
    fn iw_on_punctuation_run() {
        let d = doc_with_cursor("a---b\n", 2);
        let (_, s, e) = compute_range(TextObject::Word { around: false }, &d).expect("iw range");
        assert_eq!(slice(&d, s, e), "---");
    }

    #[test]
    fn aw_extends_to_trailing_space() {
        let d = doc_with_cursor("hello world\n", 0);
        let (_, s, e) = compute_range(TextObject::Word { around: true }, &d).unwrap();
        assert_eq!(slice(&d, s, e), "hello ");
    }

    #[test]
    fn aw_falls_back_to_leading_space() {
        // Last word on the line: no trailing space, take leading.
        let d = doc_with_cursor("a hello", 2);
        let (_, s, e) = compute_range(TextObject::Word { around: true }, &d).unwrap();
        assert_eq!(slice(&d, s, e), " hello");
    }

    // ── quote ──

    #[test]
    fn iquote_returns_inner_text() {
        let d = doc_with_cursor("say \"hello\" loud", 6); // on 'e' of hello
        let (_, s, e) = compute_range(
            TextObject::Quote {
                delim: '"',
                around: false,
            },
            &d,
        )
        .unwrap();
        assert_eq!(slice(&d, s, e), "hello");
    }

    #[test]
    fn aquote_includes_delimiters() {
        let d = doc_with_cursor("say \"hello\" loud", 6);
        let (_, s, e) = compute_range(
            TextObject::Quote {
                delim: '"',
                around: true,
            },
            &d,
        )
        .unwrap();
        assert_eq!(slice(&d, s, e), "\"hello\" ", "takes the trailing blank");
    }

    #[test]
    fn quotes_pair_from_the_line_start_and_seek_forward() {
        let q = |text: &str, cursor: usize, around: bool| {
            let d = doc_with_cursor(text, cursor);
            let obj = TextObject::Quote { delim: '"', around };
            compute_range(obj, &d).map(|(_, s, e)| slice(&d, s, e))
        };
        assert_eq!(q("say \"hi\" x", 0, true).as_deref(), Some("\"hi\" "));
        assert_eq!(q("a == \"s t\")", 7, true).as_deref(), Some(" \"s t\""));
        assert_eq!(
            q("\"a\" x \"b\"", 2, false).as_deref(),
            Some("a"),
            "on a closing quote"
        );
        assert_eq!(
            q("\"a\" x \"b\"", 4, false).as_deref(),
            Some(" x "),
            "between pairs"
        );
        assert_eq!(
            q("x \\\"y\" \"z\"", 0, false).as_deref(),
            Some(" "),
            "escaped quote skipped"
        );
        assert_eq!(q("\"open", 0, false), None);
        assert_eq!(q("a \"b", 3, false), None);
    }

    #[test]
    fn iquote_with_no_match_returns_none() {
        let d = doc_with_cursor("no quotes here", 5);
        let r = compute_range(
            TextObject::Quote {
                delim: '"',
                around: false,
            },
            &d,
        );
        assert!(r.is_none());
    }

    // ── pair ──

    #[test]
    fn iparen_inside_simple_pair() {
        let d = doc_with_cursor("call(arg)", 5); // on 'a'
        let (_, s, e) = compute_range(
            TextObject::Pair {
                open: '(',
                close: ')',
                around: false,
            },
            &d,
        )
        .unwrap();
        assert_eq!(slice(&d, s, e), "arg");
    }

    #[test]
    fn aparen_includes_brackets() {
        let d = doc_with_cursor("call(arg)", 5);
        let (_, s, e) = compute_range(
            TextObject::Pair {
                open: '(',
                close: ')',
                around: true,
            },
            &d,
        )
        .unwrap();
        assert_eq!(slice(&d, s, e), "(arg)");
    }

    #[test]
    fn iparen_handles_nesting() {
        let d = doc_with_cursor("f(a, g(b, c))", 7); // on 'b'
        let (_, s, e) = compute_range(
            TextObject::Pair {
                open: '(',
                close: ')',
                around: false,
            },
            &d,
        )
        .unwrap();
        assert_eq!(slice(&d, s, e), "b, c");
    }

    #[test]
    fn ibracket_in_markdown_link() {
        let d = doc_with_cursor("see [docs](url)", 6); // on 'o' of docs
        let (_, s, e) = compute_range(
            TextObject::Pair {
                open: '[',
                close: ']',
                around: false,
            },
            &d,
        )
        .unwrap();
        assert_eq!(slice(&d, s, e), "docs");
    }

    #[test]
    fn ibrace_picks_outermost_when_cursor_on_brace() {
        // Cursor on `{`: that's the opener; matching close is the last `}`.
        let d = doc_with_cursor("{a {b} c}", 0);
        let (_, s, e) = compute_range(
            TextObject::Pair {
                open: '{',
                close: '}',
                around: false,
            },
            &d,
        )
        .unwrap();
        assert_eq!(slice(&d, s, e), "a {b} c");
    }

    #[test]
    fn pair_returns_none_when_unmatched() {
        let d = doc_with_cursor("no pair here", 4);
        let r = compute_range(
            TextObject::Pair {
                open: '(',
                close: ')',
                around: false,
            },
            &d,
        );
        assert!(r.is_none());
    }
}
