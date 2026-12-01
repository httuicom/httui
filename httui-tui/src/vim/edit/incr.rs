//! `Ctrl-A` / `Ctrl-X` — vim's `do_addsub` with neovim's default
//! `nrformats=bin,hex`: decimal (a `-` right before it is the sign) and
//! `0x` hex numbers; the first one at or after the cursor on its line.

use super::{line_bounds, prose_cursor, Splice};
use crate::buffer::Document;

/// Add `delta` to the number under or after the cursor. Hex keeps its
/// digit count and letter case; a decimal with a leading zero keeps its
/// width. The cursor ends on the number's last char.
pub(crate) fn plan(doc: &Document, delta: i64) -> Option<Splice> {
    let (segment_idx, offset, rope) = prose_cursor(doc)?;
    let (line_start, line_end) = line_bounds(rope, rope.char_to_line(offset));
    let line: Vec<char> = rope.slice(line_start..line_end).chars().collect();
    let col = offset - line_start;
    let (start, end, text) = match hex_at(&line, col) {
        Some(start) => add_hex(&line, start, delta),
        None => add_decimal(&line, col, delta)?,
    };
    Some(Splice {
        segment_idx,
        start: line_start + start,
        end: line_start + end,
        cursor: line_start + start + text.chars().count() - 1,
        text,
    })
}

/// Start of the `0x` number the cursor is on (on its `0`, `x` or
/// digits), if any.
fn hex_at(line: &[char], col: usize) -> Option<usize> {
    let mut c = col.min(line.len().saturating_sub(1));
    while c > 0 && line[c].is_ascii_hexdigit() {
        c -= 1;
    }
    let on_x = |c: usize| {
        c > 0
            && matches!(line.get(c), Some('x' | 'X'))
            && line[c - 1] == '0'
            && line.get(c + 1).is_some_and(char::is_ascii_hexdigit)
    };
    if on_x(c) {
        return Some(c - 1);
    }
    on_x(c + 1).then_some(c).filter(|&s| s <= col)
}

fn add_hex(line: &[char], start: usize, delta: i64) -> (usize, usize, String) {
    let digits_start = start + 2;
    let mut end = digits_start;
    while end < line.len() && line[end].is_ascii_hexdigit() {
        end += 1;
    }
    let digits: String = line[digits_start..end].iter().collect();
    let value = u64::from_str_radix(&digits, 16).unwrap_or(0);
    let next = value.wrapping_add_signed(delta);
    let upper = digits.chars().any(|c| c.is_ascii_uppercase());
    let mut out = if upper {
        format!("{next:X}")
    } else {
        format!("{next:x}")
    };
    if out.len() < digits.len() {
        out = format!("{}{out}", "0".repeat(digits.len() - out.len()));
    }
    let prefix: String = line[start..digits_start].iter().collect();
    (start, end, prefix + &out)
}

fn add_decimal(line: &[char], col: usize, delta: i64) -> Option<(usize, usize, String)> {
    let mut start = col.min(line.len());
    while start < line.len() && !line[start].is_ascii_digit() {
        start += 1;
    }
    if start == line.len() {
        return None;
    }
    while start > 0 && line[start - 1].is_ascii_digit() {
        start -= 1;
    }
    let hex_prefix = line[start] == '0'
        && matches!(line.get(start + 1), Some('x' | 'X'))
        && line.get(start + 2).is_some_and(char::is_ascii_hexdigit);
    if hex_prefix {
        return Some(add_hex(line, start, delta));
    }
    let mut end = start;
    while end < line.len() && line[end].is_ascii_digit() {
        end += 1;
    }
    let digits: String = line[start..end].iter().collect();
    let negative = start > 0 && line[start - 1] == '-';
    let magnitude: i64 = digits.parse().unwrap_or(i64::MAX);
    let value = if negative { -magnitude } else { magnitude };
    let next = value.saturating_add(delta);
    let mut body = next.unsigned_abs().to_string();
    if digits.starts_with('0') && body.len() < digits.len() {
        body = format!("{}{body}", "0".repeat(digits.len() - body.len()));
    }
    let sign = if next < 0 { "-" } else { "" };
    let start = if negative { start - 1 } else { start };
    Some((start, end, format!("{sign}{body}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::Cursor;

    fn add(text: &str, offset: usize, delta: i64) -> Option<(String, usize)> {
        let mut d = Document::from_plain(text);
        d.set_cursor(Cursor::InProse {
            segment_idx: 0,
            offset,
        });
        let s = plan(&d, delta)?;
        s.apply(&mut d);
        Some((d.source_text(), s.cursor))
    }

    #[test]
    fn decimal_numbers_at_or_after_the_cursor() {
        assert_eq!(add("x 41 y", 0, 1), Some(("x 42 y".into(), 3)));
        assert_eq!(add("x 41 y", 3, 5), Some(("x 46 y".into(), 3)));
        assert_eq!(add("x 9 y", 0, 1), Some(("x 10 y".into(), 3)));
        assert_eq!(
            add("count=7 and -3", 0, -1),
            Some(("count=6 and -3".into(), 6))
        );
        assert_eq!(
            add("count=7 and -3", 8, 1),
            Some(("count=7 and -2".into(), 13))
        );
        assert_eq!(add("a -1", 0, 3), Some(("a 2".into(), 2)));
        assert_eq!(add("a 0", 0, -2), Some(("a -2".into(), 3)));
        assert_eq!(add("v007", 0, 1), Some(("v008".into(), 3)));
        assert_eq!(add("no digits", 0, 1), None);
        assert_eq!(add("12 x", 3, 1), None, "only after the cursor");
    }

    #[test]
    fn hex_numbers_keep_width_and_case() {
        assert_eq!(add("0x0f end", 0, 1), Some(("0x10 end".into(), 3)));
        assert_eq!(add("0x0f end", 3, 1), Some(("0x10 end".into(), 3)));
        assert_eq!(add("0xFF", 1, 1), Some(("0x100".into(), 4)));
        assert_eq!(add("0x0A", 0, -1), Some(("0x09".into(), 3)));
        assert_eq!(add("a 0x1f", 0, 1), Some(("a 0x20".into(), 5)));
    }
}
