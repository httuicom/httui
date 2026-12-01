//! `r{char}` and replace mode (`R`).

use super::{line_bounds, prose_cursor, Splice};
use crate::buffer::Document;

/// `r{c}`: `count` chars from the cursor become `c`; the cursor ends on
/// the last one. Fails when the line has fewer than `count` chars left.
/// `r<CR>` (`c == '\n'`) swaps them for one line break, the way
/// neovim's default `autoindent` breaks a line: the rest loses its
/// leading blanks and takes the indent of the part before the cursor
/// (none when nothing is left), cursor on the new line's last indent
/// char.
pub(crate) fn plan(doc: &Document, c: char, count: usize) -> Option<Splice> {
    let (segment_idx, offset, rope) = prose_cursor(doc)?;
    let (line_start, line_end) = line_bounds(rope, rope.char_to_line(offset));
    let count = count.max(1);
    if offset + count > line_end {
        return None;
    }
    if c != '\n' {
        return Some(Splice {
            segment_idx,
            start: offset,
            end: offset + count,
            text: c.to_string().repeat(count),
            cursor: offset + count - 1,
        });
    }
    let is_blank = |p: usize| matches!(rope.char(p), ' ' | '\t');
    let mut end = offset + count;
    while end < line_end && is_blank(end) {
        end += 1;
    }
    let indent: String = if end < line_end {
        rope.slice(line_start..offset)
            .chars()
            .take_while(|ch| matches!(ch, ' ' | '\t'))
            .collect()
    } else {
        String::new()
    };
    let width = indent.chars().count();
    Some(Splice {
        segment_idx,
        start: offset,
        end,
        cursor: offset + 1 + width.saturating_sub(1),
        text: format!("\n{indent}"),
    })
}

/// One key in replace mode: overwrite the char under the caret (or
/// extend the line at its end), caret after it. Returns the char that
/// was there, for `<BS>`.
pub(crate) fn overwrite(doc: &Document, c: char) -> Option<(Splice, Option<char>)> {
    let (segment_idx, offset, rope) = prose_cursor(doc)?;
    let (_, end) = line_bounds(rope, rope.char_to_line(offset));
    let old = (offset < end).then(|| rope.char(offset));
    let splice = Splice {
        segment_idx,
        start: offset,
        end: offset + usize::from(old.is_some()),
        text: c.to_string(),
        cursor: offset + 1,
    };
    Some((splice, old))
}

/// `<BS>` in replace mode: step back over the last overwritten char,
/// restoring `old` (or dropping the char when the line was extended).
pub(crate) fn restore(doc: &Document, old: Option<char>) -> Option<Splice> {
    let (segment_idx, offset, _) = prose_cursor(doc)?;
    let start = offset.checked_sub(1)?;
    Some(Splice {
        segment_idx,
        start,
        end: offset,
        text: old.map(String::from).unwrap_or_default(),
        cursor: start,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::Cursor;

    fn doc_at(text: &str, offset: usize) -> Document {
        let mut d = Document::from_plain(text);
        d.set_cursor(Cursor::InProse {
            segment_idx: 0,
            offset,
        });
        d
    }

    fn run(text: &str, offset: usize, c: char, count: usize) -> Option<(String, usize)> {
        let mut d = doc_at(text, offset);
        let s = plan(&d, c, count)?;
        s.apply(&mut d);
        Some((d.source_text(), s.cursor))
    }

    #[test]
    fn r_replaces_count_chars() {
        assert_eq!(run("abcd", 1, 'X', 1), Some(("aXcd".into(), 1)));
        assert_eq!(run("abcd", 1, 'X', 3), Some(("aXXX".into(), 3)));
        assert_eq!(run("abcd\nef", 2, 'X', 3), None, "past the line end");
        assert_eq!(run("", 0, 'X', 1), None);
    }

    #[test]
    fn r_enter_breaks_the_line() {
        assert_eq!(run("abcd", 1, '\n', 2), Some(("a\nd".into(), 2)));
        assert_eq!(run("  ab cd", 4, '\n', 1), Some(("  ab\n  cd".into(), 6)));
        assert_eq!(run("  ab", 0, '\n', 1), Some(("\nab".into(), 1)));
        assert_eq!(
            run(" x  ", 2, '\n', 1),
            Some((" x\n".into(), 3)),
            "nothing left: no indent"
        );
    }

    #[test]
    fn replace_mode_overwrites_then_restores() {
        let mut d = doc_at("ab\ncd", 1);
        let (s, old) = overwrite(&d, 'X').unwrap();
        assert_eq!(old, Some('b'));
        s.apply(&mut d);
        let (s2, old2) = overwrite(&d, 'Y').unwrap();
        assert_eq!(old2, None, "line extended");
        s2.apply(&mut d);
        assert_eq!(d.source_text(), "aXY\ncd");
        restore(&d, old2).unwrap().apply(&mut d);
        restore(&d, old).unwrap().apply(&mut d);
        assert_eq!(d.source_text(), "ab\ncd");
        assert!(restore(&doc_at("ab", 0), None).is_none());
    }
}
