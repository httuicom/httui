//! Rope edits of the surround commands, with mini.surround's placement
//! and cursor rules: an add inserts the right part after `]` and then
//! the left part at `[` (linewise: past the first line's indent and
//! after the last line's last non-blank), leaving the cursor after the
//! left part; a delete / replace rewrites the right part, then the left
//! one, leaving the cursor where the left part started (after the new
//! left part for a replace).

use ropey::Rope;

use super::search::Found;
use crate::vim::edit::line_text;
use crate::vim::op_range::Range;

/// `[` / `]` of what `g@` covers, or the visual `<` / `>`, as
/// `(line, col)` with col in chars.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Marks {
    pub first: (usize, usize),
    pub last: (usize, usize),
    pub linewise: bool,
}

impl Marks {
    /// An operator range: `]` is on its last char; an empty range ends
    /// one char before it starts, as vim's `decl()` puts it.
    pub fn of_range(rope: &Rope, range: Range) -> Self {
        if let (true, Some((first, last))) = (range.linewise, range.lines) {
            return Self {
                first: (first, 0),
                last: (last, 0),
                linewise: true,
            };
        }
        if range.end <= range.start {
            return Self::empty(rope, range.start, true);
        }
        Self {
            first: pos(rope, range.start),
            last: pos(rope, range.end - 1),
            linewise: false,
        }
    }

    /// What a motion covering nothing at `off` leaves in the marks:
    /// `]` one char back for an exclusive one, on `off` otherwise.
    pub fn empty(rope: &Rope, off: usize, exclusive: bool) -> Self {
        let first = pos(rope, off);
        let last = if exclusive { decl(rope, first) } else { first };
        Self {
            first,
            last,
            linewise: false,
        }
    }

    /// A visual selection between `anchor` and `cursor`, both inclusive.
    pub fn visual(rope: &Rope, anchor: usize, cursor: usize, linewise: bool) -> Self {
        Self {
            first: pos(rope, anchor.min(cursor)),
            last: pos(rope, anchor.max(cursor)),
            linewise,
        }
    }
}

/// Splices `[start, end)` → text, each in the rope as the earlier ones
/// left it, and the cursor offset after them (not yet clamped).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub splices: Vec<(usize, usize, String)>,
    pub cursor: usize,
}

/// The left part goes at `[`'s byte column of the line as the right
/// part left it, and the cursor at that column plus the part's bytes,
/// as mini.surround counts them.
pub fn add(rope: &Rope, marks: &Marks, left: &str, right: &str) -> Plan {
    let ((ll, lc), (rl, rc)) = insertion_points(rope, marks);
    let r_off = rope.line_to_char(rl) + rc;
    let mut after = rope.clone();
    after.insert(r_off, right);
    let byte: usize = line_text(rope, ll)
        .chars()
        .take(lc)
        .map(char::len_utf8)
        .sum();
    let l_off = after.line_to_char(ll) + chars_before(&line_text(&after, ll), byte);
    let mut done = after;
    done.insert(l_off, left);
    let cursor_col = chars_before(&line_text(&done, ll), byte + left.len());
    Plan {
        splices: vec![
            (r_off, r_off, right.to_string()),
            (l_off, l_off, left.to_string()),
        ],
        cursor: done.line_to_char(ll) + cursor_col,
    }
}

/// Chars of `line` that start before byte `byte`.
fn chars_before(line: &str, byte: usize) -> usize {
    line.char_indices().take_while(|(i, _)| *i < byte).count()
}

pub fn delete(rope: &Rope, found: &Found) -> Plan {
    Plan {
        splices: parts(rope, found, "", ""),
        cursor: found.left.0,
    }
}

pub fn replace(rope: &Rope, found: &Found, left: &str, right: &str) -> Plan {
    Plan {
        splices: parts(rope, found, left, right),
        cursor: found.left.0 + left.chars().count(),
    }
}

/// Right part first, so the left part's offsets still hold. A part
/// reaching the newline after the rope's last line is left alone, as
/// Neovim refuses that edit.
fn parts(rope: &Rope, found: &Found, left: &str, right: &str) -> Vec<(usize, usize, String)> {
    let total = rope.len_chars();
    [(found.right, right), (found.left, left)]
        .into_iter()
        .filter(|((_, end), _)| *end <= total)
        .map(|((start, end), text)| (start, end, text.to_string()))
        .collect()
}

/// `(line, col)` where the left and the right part go.
fn insertion_points(rope: &Rope, m: &Marks) -> ((usize, usize), (usize, usize)) {
    let first: Vec<char> = line_text(rope, m.first.0).chars().collect();
    let last: Vec<char> = line_text(rope, m.last.0).chars().collect();
    if m.linewise {
        let lead = first.iter().take_while(|&&c| blank(c)).count();
        let end = last.iter().rposition(|&c| !blank(c)).map_or(0, |i| i + 1);
        return ((m.first.0, lead), (m.last.0, end));
    }
    (
        (m.first.0, m.first.1.min(first.len())),
        (m.last.0, (m.last.1 + 1).min(last.len())),
    )
}

/// Lua's `%s`.
fn blank(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\x0b' | '\x0c' | '\r')
}

fn pos(rope: &Rope, off: usize) -> (usize, usize) {
    let off = off.min(rope.len_chars());
    let line = rope.char_to_line(off);
    (line, off - rope.line_to_char(line))
}

/// One char back, skipping the end of a non-empty previous line.
fn decl(rope: &Rope, (line, col): (usize, usize)) -> (usize, usize) {
    if col > 0 {
        return (line, col - 1);
    }
    if line == 0 {
        return (0, 0);
    }
    let len = line_text(rope, line - 1).chars().count();
    (line - 1, len.saturating_sub(1))
}

#[cfg(test)]
#[path = "plan_tests.rs"]
mod tests;
