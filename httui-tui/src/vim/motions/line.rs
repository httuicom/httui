//! Line-addressed motions over the flat text: `{N}G`, `{N}%`, `+`,
//! `-`, `_`, `g_`, `|`, `<BS>` and `<Space>`. Lines are source lines,
//! so a block's fence and body lines count like any other.

use crate::buffer::viewport2d::char_col_at_virtual;

use super::flat::Flat;

/// `{n}G` / `:{n}` — first non-blank of source line `n` (1-based),
/// the last line when `n` runs past it.
pub(super) fn goto_line(f: &Flat, n: usize) -> usize {
    let line = n.saturating_sub(1).min(f.line_count() - 1);
    f.first_non_blank(line)
}

/// `{n}%` — the line `n` percent into the text, rounded up.
pub(super) fn percent(f: &Flat, n: usize) -> usize {
    let line = (n.min(100) * f.line_count()).div_ceil(100);
    goto_line(f, line.max(1))
}

/// First non-blank `delta` lines away (`+`, `-`, `_`). Moving fails on
/// the edge line it would leave, like vim's `cursor_down` / `_up`; a
/// count running past the edge stops on it.
pub(super) fn line_first_non_blank(f: &Flat, pos: usize, delta: isize) -> Option<usize> {
    let line = f.line_of(pos);
    let last = f.line_count() - 1;
    let target = if delta > 0 {
        if line == last {
            return None;
        }
        (line + delta as usize).min(last)
    } else if delta < 0 {
        if line == 0 {
            return None;
        }
        line.saturating_sub(delta.unsigned_abs())
    } else {
        line
    };
    Some(f.first_non_blank(target))
}

/// `g_` — last non-blank char `count - 1` lines down; column 0 on a
/// blank line.
pub(super) fn last_non_blank(f: &Flat, pos: usize, count: usize) -> usize {
    let line = (f.line_of(pos) + count - 1).min(f.line_count() - 1);
    let start = f.line_start(line);
    (start..f.line_end(line))
        .rev()
        .find(|&p| !matches!(f.chars[p], ' ' | '\t'))
        .unwrap_or(start)
}

/// `|` — screen column `count` (1-based, tabs expanded), at most the
/// line's last char.
pub(super) fn column(f: &Flat, pos: usize, count: usize) -> usize {
    let line = f.line_of(pos);
    let start = f.line_start(line);
    let chars = f.chars[start..f.line_end(line)].iter().copied();
    let target = u16::try_from(count - 1).unwrap_or(u16::MAX);
    (start + char_col_at_virtual(chars, target)).min(f.last_char(line))
}

/// `<BS>` — `count` chars back, wrapping onto the previous line's
/// last char (vim's default `whichwrap=b,s`).
pub(super) fn left_wrap(f: &Flat, mut pos: usize, count: usize) -> usize {
    for _ in 0..count {
        let line = f.line_of(pos);
        if pos > f.line_start(line) {
            pos -= 1;
        } else if line > 0 {
            pos = f.last_char(line - 1);
        } else {
            break;
        }
    }
    pos
}

/// `<Space>` — `count` chars forward, wrapping onto the next line's
/// first char. `op`: past the very last char lands on its NUL so an
/// operator still takes that char.
pub(super) fn right_wrap(f: &Flat, mut pos: usize, count: usize, op: bool) -> usize {
    for _ in 0..count {
        let line = f.line_of(pos);
        if pos < f.last_char(line) {
            pos += 1;
        } else if line + 1 < f.line_count() {
            pos = f.line_start(line + 1);
        } else {
            if op {
                pos = f.line_end(line);
            }
            break;
        }
    }
    pos
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "a\n  bc  \n\n\tx";

    #[test]
    fn goto_and_percent_pick_source_lines() {
        let f = Flat::from_text(TEXT);
        assert_eq!(goto_line(&f, 2), 4);
        assert_eq!(goto_line(&f, 0), 0);
        assert_eq!(goto_line(&f, 99), 11);
        assert_eq!(percent(&f, 50), 4);
        assert_eq!(percent(&f, 100), 11);
        assert_eq!(percent(&f, 1), 0);
    }

    #[test]
    fn plus_minus_underscore() {
        let f = Flat::from_text(TEXT);
        assert_eq!(line_first_non_blank(&f, 0, 1), Some(4));
        assert_eq!(line_first_non_blank(&f, 0, 9), Some(11));
        assert_eq!(line_first_non_blank(&f, 12, 1), None);
        assert_eq!(line_first_non_blank(&f, 4, -1), Some(0));
        assert_eq!(line_first_non_blank(&f, 4, -5), Some(0));
        assert_eq!(line_first_non_blank(&f, 0, -1), None);
        assert_eq!(line_first_non_blank(&f, 6, 0), Some(4));
    }

    #[test]
    fn last_non_blank_skips_trailing_blanks() {
        let f = Flat::from_text(TEXT);
        assert_eq!(last_non_blank(&f, 2, 1), 5);
        assert_eq!(last_non_blank(&f, 0, 2), 5);
        assert_eq!(last_non_blank(&f, 9, 1), 9, "empty line");
        assert_eq!(last_non_blank(&f, 0, 9), 11);
    }

    #[test]
    fn column_counts_screen_cells() {
        let f = Flat::from_text(TEXT);
        assert_eq!(column(&f, 4, 3), 4);
        assert_eq!(column(&f, 4, 1), 2);
        assert_eq!(column(&f, 4, 99), 7);
        assert_eq!(column(&f, 11, 5), 10, "inside the tab");
        assert_eq!(column(&f, 11, 9), 11);
    }

    #[test]
    fn backspace_and_space_wrap_lines() {
        let f = Flat::from_text(TEXT);
        assert_eq!(left_wrap(&f, 2, 1), 0);
        assert_eq!(left_wrap(&f, 10, 1), 9);
        assert_eq!(left_wrap(&f, 9, 1), 7);
        assert_eq!(left_wrap(&f, 0, 3), 0);
        assert_eq!(right_wrap(&f, 0, 1, false), 2);
        assert_eq!(right_wrap(&f, 7, 2, false), 10);
        assert_eq!(right_wrap(&f, 11, 3, false), 11);
        assert_eq!(right_wrap(&f, 11, 1, true), 12);
    }
}
