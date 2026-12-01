//! `}` / `{` — vim's `findpar`: the next / previous empty line after
//! some text (whitespace-only lines are text there) — and the `ip` /
//! `ap` line ranges (where they are blank).

use super::flat::Flat;

/// `}`: `None` when a count runs out of lines before its last step.
/// Hitting the end of the text lands on the last line's NUL — one past
/// its last char, which an exclusive operator range then includes,
/// like vim's inclusive adjustment there.
pub(super) fn forward(f: &Flat, pos: usize, count: usize) -> Option<usize> {
    let last = f.line_count() - 1;
    let line = walk(f, f.line_of(pos), count, last, |l| l + 1)?;
    if line == last {
        return Some(f.line_end(last));
    }
    Some(f.line_start(line))
}

/// `{`.
pub(super) fn backward(f: &Flat, pos: usize, count: usize) -> Option<usize> {
    let line = walk(f, f.line_of(pos), count, 0, |l| l - 1)?;
    Some(f.line_start(line))
}

fn walk(
    f: &Flat,
    mut curr: usize,
    count: usize,
    edge: usize,
    step: impl Fn(usize) -> usize,
) -> Option<usize> {
    for left in (0..count).rev() {
        let mut did_skip = false;
        let mut first = true;
        loop {
            if !f.line_is_empty(curr) {
                did_skip = true;
            }
            if !first && did_skip && f.line_is_empty(curr) {
                break;
            }
            if curr == edge {
                if left > 0 {
                    return None;
                }
                break;
            }
            curr = step(curr);
            first = false;
        }
    }
    Some(curr)
}

/// Lines `[start, end]` of `ip` / `ap` around `line` — vim's
/// `current_par`. `None` when `count` runs past the end of the text.
pub(crate) fn object_lines(
    f: &Flat,
    line: usize,
    count: usize,
    around: bool,
) -> Option<(usize, usize)> {
    let last = f.line_count() as isize - 1;
    let white = |l: isize| line_white(f, l as usize);
    let mut start = line as isize;
    let white_in_front = white(start);
    while start > 0 && white(start - 1) == white_in_front {
        start -= 1;
    }
    let mut end = start;
    while end <= last && white(end) {
        end += 1;
    }
    end -= 1;
    let mut left = count as isize;
    if !around && white_in_front {
        left -= 1;
    }
    while left > 0 {
        left -= 1;
        if end == last {
            return None;
        }
        let do_white = !around && white(end + 1);
        if around || !do_white {
            end += 1;
            while end < last && !white(end + 1) {
                end += 1;
            }
        }
        if left == 0 && white_in_front && around {
            break;
        }
        if around || do_white {
            while end < last && white(end + 1) {
                end += 1;
            }
        }
    }
    if !white_in_front && !white(end) && around {
        while start > 0 && white(start - 1) {
            start -= 1;
        }
    }
    Some((start as usize, end as usize))
}

fn line_white(f: &Flat, line: usize) -> bool {
    (f.line_start(line)..f.line_end(line)).all(|p| matches!(f.chars[p], ' ' | '\t'))
}

#[cfg(test)]
mod tests {
    use super::*;

    // Lines: 0 a, 1 b, 2 "", 3 c, 4 "", 5 "", 6 d
    const TEXT: &str = "a\nb\n\nc\n\n\nd";

    #[test]
    fn close_brace_walks_to_blank_lines_then_the_end() {
        let f = Flat::from_text(TEXT);
        assert_eq!(forward(&f, 0, 1), Some(4));
        assert_eq!(forward(&f, 4, 1), Some(7));
        assert_eq!(forward(&f, 7, 1), Some(10));
        assert_eq!(forward(&f, 0, 3), Some(10), "end: the last NUL");
        assert_eq!(forward(&f, 0, 4), None);
    }

    #[test]
    fn open_brace_walks_back() {
        let f = Flat::from_text(TEXT);
        assert_eq!(backward(&f, 9, 1), Some(8));
        assert_eq!(backward(&f, 8, 1), Some(4));
        assert_eq!(backward(&f, 4, 1), Some(0));
        assert_eq!(backward(&f, 9, 9), None);
    }

    #[test]
    fn paragraph_objects() {
        let f = Flat::from_text(TEXT);
        assert_eq!(object_lines(&f, 0, 1, false), Some((0, 1)));
        assert_eq!(object_lines(&f, 1, 1, true), Some((0, 2)));
        assert_eq!(object_lines(&f, 4, 1, false), Some((4, 5)));
        assert_eq!(object_lines(&f, 4, 1, true), Some((4, 6)));
        assert_eq!(object_lines(&f, 6, 1, true), Some((4, 6)), "no blank after");
        assert_eq!(object_lines(&f, 0, 2, false), Some((0, 2)));
        assert_eq!(object_lines(&f, 0, 2, true), Some((0, 5)));
        assert_eq!(object_lines(&f, 6, 2, false), None);
        let ws = Flat::from_text("a\n  \nb");
        assert_eq!(
            object_lines(&ws, 1, 1, false),
            Some((1, 1)),
            "whitespace is blank"
        );
    }
}
