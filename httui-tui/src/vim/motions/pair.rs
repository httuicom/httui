//! `%` — jump from the first bracket at or after the cursor on its
//! line to the bracket that balances it, across lines and segments.

use super::flat::Flat;

const PAIRS: [(char, char); 3] = [('(', ')'), ('[', ']'), ('{', '}')];

/// `None` when the line has no bracket from the cursor on, or the
/// bracket is unbalanced.
pub(super) fn matching(f: &Flat, pos: usize) -> Option<usize> {
    let end = f.line_end(f.line_of(pos));
    let (start, open, close, forward) = (pos..end).find_map(|p| {
        let c = f.chars[p];
        PAIRS.iter().find_map(|&(o, cl)| {
            if c == o {
                Some((p, o, cl, true))
            } else if c == cl {
                Some((p, o, cl, false))
            } else {
                None
            }
        })
    })?;
    let mut depth = 0usize;
    let mut visit = |p: usize| {
        let c = f.chars[p];
        if c == open {
            depth = if forward {
                depth + 1
            } else {
                depth.checked_sub(1)?
            };
        } else if c == close {
            depth = if forward {
                depth.checked_sub(1)?
            } else {
                depth + 1
            };
        }
        Some(depth == 0)
    };
    if forward {
        (start..f.len()).find(|&p| visit(p) == Some(true))
    } else {
        (0..=start).rev().find(|&p| visit(p) == Some(true))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jumps_between_balanced_brackets() {
        let f = Flat::from_text("call(f(a), [1])\n{\n  x\n}");
        assert_eq!(matching(&f, 0), Some(14), "first bracket after the cursor");
        assert_eq!(matching(&f, 6), Some(8));
        assert_eq!(matching(&f, 8), Some(6));
        assert_eq!(matching(&f, 11), Some(13));
        assert_eq!(matching(&f, 14), Some(4));
        assert_eq!(matching(&f, 16), Some(22), "across lines");
        assert_eq!(matching(&f, 22), Some(16));
    }

    #[test]
    fn no_bracket_or_unbalanced_fails() {
        let f = Flat::from_text("plain\n(open");
        assert_eq!(matching(&f, 0), None);
        assert_eq!(matching(&f, 6), None);
        assert_eq!(matching(&Flat::from_text("a)"), 0), None);
    }
}
