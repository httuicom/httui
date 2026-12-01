//! `J` / `gJ` — vim's `do_join`.

use ropey::Rope;

use super::{line_bounds, line_text, prose_cursor, Splice};
use crate::buffer::Document;

/// Join `count` lines (at least two) from the cursor's line. `J`
/// (`spaces`) drops the next lines' indent and puts one space between
/// parts — none after a line ending in a blank, before a `)`, or
/// around an empty part. A count past the last line joins what is
/// left; on the last line there is nothing to join.
pub(crate) fn plan(doc: &Document, count: usize, spaces: bool) -> Option<Splice> {
    let (segment_idx, offset, rope) = prose_cursor(doc)?;
    let line = rope.char_to_line(offset);
    plan_lines(rope, segment_idx, line, count, spaces)
}

/// [`plan`] from `line` of `rope`, for visual `J` too.
pub(crate) fn plan_lines(
    rope: &Rope,
    segment_idx: usize,
    line: usize,
    count: usize,
    spaces: bool,
) -> Option<Splice> {
    let last = rope.len_lines() - 1;
    if line >= last {
        return None;
    }
    let end_line = (line + count.max(2) - 1).min(last);
    let mut text = line_text(rope, line);
    let mut join_col = 0;
    for l in line + 1..=end_line {
        let next = line_text(rope, l);
        let next = if spaces {
            next.trim_start_matches([' ', '\t']).to_string()
        } else {
            next
        };
        join_col = text.chars().count();
        let space = spaces
            && !next.is_empty()
            && !next.starts_with(')')
            && !text.is_empty()
            && !text.ends_with([' ', '\t']);
        if space {
            text.push(' ');
        }
        text.push_str(&next);
    }
    let (start, _) = line_bounds(rope, line);
    let (_, end) = line_bounds(rope, end_line);
    let last_char = text.chars().count().saturating_sub(1);
    Some(Splice {
        segment_idx,
        start,
        end,
        cursor: start + join_col.min(last_char),
        text,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::Cursor;

    fn join(text: &str, offset: usize, count: usize, spaces: bool) -> Option<(String, usize)> {
        let mut d = Document::from_plain(text);
        d.set_cursor(Cursor::InProse {
            segment_idx: 0,
            offset,
        });
        let s = plan(&d, count, spaces)?;
        s.apply(&mut d);
        Some((d.source_text(), s.cursor))
    }

    #[test]
    fn j_joins_with_one_space_and_drops_indent() {
        assert_eq!(
            join("ab\n  cd\nef", 0, 1, true),
            Some(("ab cd\nef".into(), 2))
        );
        assert_eq!(
            join("ab\n  cd\nef", 0, 3, true),
            Some(("ab cd ef".into(), 5))
        );
        assert_eq!(join("ab\ncd", 0, 9, true), Some(("ab cd".into(), 2)));
    }

    #[test]
    fn j_skips_the_space_where_vim_does() {
        assert_eq!(join("ab \ncd", 0, 2, true), Some(("ab cd".into(), 3)));
        assert_eq!(join("ab\n)", 0, 2, true), Some(("ab)".into(), 2)));
        assert_eq!(join("\ncd", 0, 2, true), Some(("cd".into(), 0)));
        assert_eq!(join("ab\n   ", 0, 2, true), Some(("ab".into(), 1)));
    }

    #[test]
    fn gj_keeps_indent_and_adds_nothing() {
        assert_eq!(join("ab\n  cd", 0, 2, false), Some(("ab  cd".into(), 2)));
    }

    #[test]
    fn nothing_to_join_on_the_last_line() {
        assert_eq!(join("ab\ncd", 3, 2, true), None);
        let d = Document::from_markdown("```http\nGET /\n```\n").unwrap();
        assert!(plan(&d, 2, true).is_none(), "cursor not in prose");
    }
}
