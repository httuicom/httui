//! `>` / `<` — shift lines by the app's indent unit, in spaces.

use ropey::Rope;

use super::{line_bounds, line_text, Splice};
use crate::buffer::autopairs::INDENT_UNIT;
use crate::buffer::viewport2d::TABSTOP;

/// Shift lines `[first, last]` right (`right`) or left by `levels`
/// indent units. Empty lines are not indented (vim leaves them alone);
/// shifting left removes at most the indent a line has. Indent is
/// rebuilt with spaces. The cursor lands on the first line's first
/// non-blank.
pub(crate) fn plan(
    rope: &Rope,
    segment_idx: usize,
    (first, last): (usize, usize),
    right: bool,
    levels: usize,
) -> Splice {
    let width = INDENT_UNIT.len() * levels.max(1);
    let lines: Vec<String> = (first..=last)
        .map(|l| {
            let text = line_text(rope, l);
            let body = text.trim_start_matches([' ', '\t']);
            if text.is_empty() {
                return text;
            }
            let indent = indent_width(&text[..text.len() - body.len()]);
            let new = if right {
                indent + width
            } else {
                indent.saturating_sub(width)
            };
            format!("{}{body}", " ".repeat(new))
        })
        .collect();
    let (start, _) = line_bounds(rope, first);
    let (_, end) = line_bounds(rope, last);
    let first_indent = lines[0].len() - lines[0].trim_start().len();
    let cursor = start + first_indent.min(lines[0].chars().count().saturating_sub(1));
    Splice {
        segment_idx,
        start,
        end,
        text: lines.join("\n"),
        cursor,
    }
}

fn indent_width(indent: &str) -> usize {
    indent.chars().fold(0, |col, c| {
        if c == '\t' {
            col + usize::from(TABSTOP) - col % usize::from(TABSTOP)
        } else {
            col + 1
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shift(text: &str, lines: (usize, usize), right: bool, levels: usize) -> (String, usize) {
        let rope = Rope::from_str(text);
        let s = plan(&rope, 0, lines, right, levels);
        let mut out = rope.clone();
        out.remove(s.start..s.end);
        out.insert(s.start, &s.text);
        (out.to_string(), s.cursor)
    }

    #[test]
    fn shifts_right_by_the_indent_unit() {
        assert_eq!(
            shift("a\n b\n\nc", (0, 2), true, 1),
            ("  a\n   b\n\nc".into(), 2)
        );
        assert_eq!(shift("a", (0, 0), true, 3), ("      a".into(), 6));
    }

    #[test]
    fn shifts_left_at_most_the_existing_indent() {
        assert_eq!(
            shift("   a\n b\nc", (0, 2), false, 1),
            (" a\nb\nc".into(), 1)
        );
        assert_eq!(shift("\tx", (0, 0), false, 1), ("      x".into(), 6));
        assert_eq!(shift("  ", (0, 0), false, 1), ("".into(), 0));
    }
}
