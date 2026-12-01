//! The document as one char sequence — prose runs and block raw text
//! laid out like [`Document::source_text`] — so text motions cross
//! segment seams the way vim crosses lines.
//!
//! Positions are char indices. Every `\n` is a position too: it is
//! vim's end-of-line NUL, which `w` / `e` / `(` walk over and which an
//! empty line consists of. The source's final newline is dropped, so
//! `len()` is the NUL of the last line.

use crate::buffer::{Cursor, Document};

pub(crate) struct Flat {
    pub chars: Vec<char>,
    line_starts: Vec<usize>,
}

impl Flat {
    pub fn new(doc: &Document) -> Flat {
        let mut text = doc.source_text();
        if text.ends_with('\n') {
            text.pop();
        }
        Flat::from_text(&text)
    }

    pub fn from_text(text: &str) -> Flat {
        let chars: Vec<char> = text.chars().collect();
        let mut line_starts = vec![0];
        line_starts.extend(
            chars
                .iter()
                .enumerate()
                .filter(|(_, c)| **c == '\n')
                .map(|(i, _)| i + 1),
        );
        Flat { chars, line_starts }
    }

    /// Flat position of the document cursor; `None` on a result row,
    /// which has no text position.
    pub fn pos_of(doc: &Document) -> Option<usize> {
        match doc.cursor() {
            Cursor::InProse {
                segment_idx,
                offset,
            }
            | Cursor::InBlock {
                segment_idx,
                offset,
            } => Some(doc.source_offset_for(segment_idx, offset)),
            Cursor::InBlockResult { .. } => None,
        }
    }

    pub fn cursor(doc: &Document, pos: usize) -> Cursor {
        doc.cursor_at_source_offset(pos)
    }

    pub fn len(&self) -> usize {
        self.chars.len()
    }

    /// The char at `pos`, `'\n'` standing for every end of line.
    pub fn at(&self, pos: usize) -> char {
        self.chars.get(pos).copied().unwrap_or('\n')
    }

    pub fn is_nul(&self, pos: usize) -> bool {
        self.at(pos) == '\n'
    }

    pub fn line_count(&self) -> usize {
        self.line_starts.len()
    }

    /// 0-based line holding `pos`.
    pub fn line_of(&self, pos: usize) -> usize {
        match self.line_starts.binary_search(&pos) {
            Ok(i) => i,
            Err(i) => i - 1,
        }
    }

    pub fn line_start(&self, line: usize) -> usize {
        self.line_starts[line.min(self.line_starts.len() - 1)]
    }

    /// Position of the NUL ending `line`.
    pub fn line_end(&self, line: usize) -> usize {
        match self.line_starts.get(line + 1) {
            Some(next) => next - 1,
            None => self.chars.len(),
        }
    }

    pub fn col(&self, pos: usize) -> usize {
        pos - self.line_start(self.line_of(pos))
    }

    pub fn line_is_empty(&self, line: usize) -> bool {
        self.line_start(line) == self.line_end(line)
    }

    /// The last char of `line`; its start when the line is empty.
    pub fn last_char(&self, line: usize) -> usize {
        let (start, end) = (self.line_start(line), self.line_end(line));
        if end > start {
            end - 1
        } else {
            start
        }
    }

    pub fn first_non_blank(&self, line: usize) -> usize {
        let end = self.line_end(line);
        (self.line_start(line)..end)
            .find(|&p| !matches!(self.chars[p], ' ' | '\t'))
            .unwrap_or_else(|| self.last_char(line))
    }

    /// Where a normal-mode cursor may stand: never on the NUL of a
    /// non-empty line.
    pub fn clamp(&self, pos: usize) -> usize {
        let line = self.line_of(pos.min(self.chars.len()));
        pos.min(self.last_char(line))
    }

    /// vim's `inc()`: one position forward. `Some((pos, 2))` when it
    /// lands on an end-of-line NUL, `Some((pos, 1))` when it crosses to
    /// the next line, `None` past the last NUL.
    pub fn inc(&self, pos: usize) -> Option<(usize, u8)> {
        if pos >= self.chars.len() {
            return None;
        }
        let next = pos + 1;
        let crossing = if self.chars[pos] == '\n' {
            1
        } else if self.is_nul(next) {
            2
        } else {
            0
        };
        Some((next, crossing))
    }

    /// vim's `dec()`: one position back, `1` when it crossed onto the
    /// previous line's NUL.
    pub fn dec(&self, pos: usize) -> Option<(usize, u8)> {
        let prev = pos.checked_sub(1)?;
        Some((prev, u8::from(self.chars[prev] == '\n')))
    }

    /// vim's `incl()`: like [`Flat::inc`] but steps over the NUL of a
    /// non-empty line.
    pub fn incl(&self, pos: usize) -> Option<usize> {
        let (p, r) = self.inc(pos)?;
        if r >= 1 && self.col(p) > 0 {
            return self.inc(p).map(|(q, _)| q);
        }
        Some(p)
    }

    /// [`Flat::incl`] that, failing at the end of the text, still leaves
    /// the position on the last NUL, as vim's `incl()` does.
    pub fn incl_or_end(&self, pos: usize) -> usize {
        self.incl(pos).unwrap_or(self.chars.len().max(pos))
    }

    /// vim's `decl()`: like [`Flat::dec`] but steps over the NUL of a
    /// non-empty line.
    pub fn decl(&self, pos: usize) -> Option<usize> {
        let (p, r) = self.dec(pos)?;
        if r == 1 && self.col(p) > 0 {
            return self.dec(p).map(|(q, _)| q);
        }
        Some(p)
    }

    /// `pos` sits on an empty line.
    pub fn on_empty_line(&self, pos: usize) -> bool {
        self.line_is_empty(self.line_of(pos))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_and_columns() {
        let f = Flat::from_text("ab\n\ncd");
        assert_eq!(f.line_count(), 3);
        assert_eq!((f.line_of(0), f.line_of(2), f.line_of(3)), (0, 0, 1));
        assert_eq!((f.line_start(2), f.line_end(2), f.len()), (4, 6, 6));
        assert!(f.line_is_empty(1) && f.on_empty_line(3));
        assert_eq!((f.last_char(0), f.last_char(1)), (1, 3));
        assert_eq!(f.col(5), 1);
        assert_eq!((f.clamp(2), f.clamp(6), f.clamp(3)), (1, 5, 3));
        assert_eq!(f.at(99), '\n');
    }

    #[test]
    fn first_non_blank_skips_indent() {
        let f = Flat::from_text("  x\n   \n");
        assert_eq!(f.first_non_blank(0), 2);
        assert_eq!(f.first_non_blank(1), 6, "blank line: its last char");
        assert_eq!(f.first_non_blank(2), 8);
    }

    #[test]
    fn inc_and_dec_report_line_crossings() {
        let f = Flat::from_text("ab\ncd");
        assert_eq!(f.inc(0), Some((1, 0)));
        assert_eq!(f.inc(1), Some((2, 2)), "onto the NUL");
        assert_eq!(f.inc(2), Some((3, 1)), "to the next line");
        assert_eq!(f.inc(5), None);
        assert_eq!(f.dec(3), Some((2, 1)));
        assert_eq!(f.dec(1), Some((0, 0)));
        assert_eq!(f.dec(0), None);
    }

    #[test]
    fn incl_and_decl_skip_the_nul_of_text_lines() {
        let f = Flat::from_text("ab\n\ncd");
        assert_eq!(f.incl(1), Some(3), "empty line is kept");
        assert_eq!(f.incl(3), Some(4));
        assert_eq!(f.decl(4), Some(3));
        assert_eq!(f.decl(3), Some(1));
        assert_eq!(f.decl(0), None);
        assert_eq!(f.incl(6), None);
    }

    #[test]
    fn document_positions_round_trip() {
        let mut d = Document::from_markdown("intro\n\n```http\nGET /x\n```\ntail\n").unwrap();
        let f = Flat::new(&d);
        assert!(!f.chars.ends_with(&['\n']));
        let get = f.line_start(3);
        let c = Flat::cursor(&d, get);
        assert!(matches!(c, Cursor::InBlock { .. }));
        d.set_cursor(c);
        assert_eq!(Flat::pos_of(&d), Some(get));
        d.set_cursor(Cursor::InBlockResult {
            segment_idx: 0,
            row: 0,
        });
        assert_eq!(Flat::pos_of(&d), None);
    }
}
