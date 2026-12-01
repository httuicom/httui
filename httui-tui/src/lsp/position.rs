//! Char offsets in a synced text ↔ LSP positions.
//!
//! The buffer addresses text in chars; LSP positions count UTF-16 code
//! units per line. Lines break on `\n` only, matching the server's
//! `Doc_position` (a `\r` is an ordinary character there).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Position {
    pub line: u32,
    pub character: u32,
}

impl Position {
    pub fn new(line: u32, character: u32) -> Self {
        Self { line, character }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Range {
    pub start: Position,
    pub end: Position,
}

impl Range {
    /// Inclusive of both ends, so a cursor resting right after the last
    /// character of a range (or on an empty range) still hits it.
    pub fn contains(&self, pos: Position) -> bool {
        self.start <= pos && pos <= self.end
    }
}

/// Line table over one text, for repeated conversions.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LineIndex {
    text: String,
    /// `(char offset, byte offset)` where each line starts.
    lines: Vec<(usize, usize)>,
    total_chars: usize,
}

impl LineIndex {
    pub fn new(text: &str) -> Self {
        let mut lines = vec![(0, 0)];
        let mut total_chars = 0;
        for (byte, ch) in text.char_indices() {
            total_chars += 1;
            if ch == '\n' {
                lines.push((total_chars, byte + 1));
            }
        }
        Self {
            text: text.to_string(),
            lines,
            total_chars,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// Position of char `offset`, clamped to the end of the text.
    pub fn position_of(&self, offset: usize) -> Position {
        let offset = offset.min(self.total_chars);
        let line = self.lines.partition_point(|&(start, _)| start <= offset) - 1;
        let (line_start, byte) = self.lines[line];
        let character = self.text[byte..]
            .chars()
            .take(offset - line_start)
            .map(char::len_utf16)
            .sum::<usize>();
        Position::new(to_u32(line), to_u32(character))
    }

    /// Char offset of `pos`. A line past the end maps to the end of the
    /// text, a character past the line's end to the line's end, and a
    /// character inside a surrogate pair to after that char.
    pub fn offset_of(&self, pos: Position) -> usize {
        let Some(&(line_start, byte)) = self.lines.get(pos.line as usize) else {
            return self.total_chars;
        };
        let wanted = pos.character as usize;
        let mut units = 0;
        let mut chars = 0;
        for ch in self.text[byte..].chars() {
            if ch == '\n' || units >= wanted {
                break;
            }
            units += ch.len_utf16();
            chars += 1;
        }
        line_start + chars
    }
}

fn to_u32(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ascii_round_trips_line_by_line() {
        let idx = LineIndex::new("ab\ncde\n\nf");
        let cases = [
            (0, Position::new(0, 0)),
            (2, Position::new(0, 2)),
            (3, Position::new(1, 0)),
            (6, Position::new(1, 3)),
            (7, Position::new(2, 0)),
            (8, Position::new(3, 0)),
            (9, Position::new(3, 1)),
        ];
        for (offset, pos) in cases {
            assert_eq!(idx.position_of(offset), pos, "offset {offset}");
            assert_eq!(idx.offset_of(pos), offset, "position {pos:?}");
        }
    }

    #[test]
    fn multi_byte_chars_count_one_unit_and_emoji_two() {
        // é: 1 char, 2 bytes, 1 unit. 🎉: 1 char, 4 bytes, 2 units.
        let idx = LineIndex::new("é🎉x\n🎉");
        assert_eq!(idx.position_of(1), Position::new(0, 1));
        assert_eq!(idx.position_of(2), Position::new(0, 3));
        assert_eq!(idx.position_of(3), Position::new(0, 4));
        assert_eq!(idx.position_of(4), Position::new(1, 0));
        assert_eq!(idx.position_of(5), Position::new(1, 2));
        assert_eq!(idx.offset_of(Position::new(0, 3)), 2);
        assert_eq!(idx.offset_of(Position::new(0, 4)), 3);
        assert_eq!(idx.offset_of(Position::new(1, 2)), 5);
    }

    #[test]
    fn a_position_inside_a_surrogate_pair_lands_after_the_char() {
        let idx = LineIndex::new("🎉x");
        assert_eq!(idx.offset_of(Position::new(0, 1)), 1);
    }

    #[test]
    fn out_of_range_positions_clamp() {
        let idx = LineIndex::new("ab\ncd");
        assert_eq!(idx.offset_of(Position::new(0, 99)), 2, "line end");
        assert_eq!(idx.offset_of(Position::new(9, 0)), 5, "text end");
        assert_eq!(idx.position_of(99), Position::new(1, 2));
    }

    #[test]
    fn end_of_text_after_a_final_newline_is_an_empty_line() {
        let idx = LineIndex::new("ab\n");
        assert_eq!(idx.position_of(3), Position::new(1, 0));
        assert_eq!(idx.offset_of(Position::new(1, 0)), 3);
    }

    #[test]
    fn carriage_return_is_an_ordinary_character() {
        let idx = LineIndex::new("a\r\nb");
        assert_eq!(idx.position_of(2), Position::new(0, 2));
        assert_eq!(idx.position_of(3), Position::new(1, 0));
    }

    #[test]
    fn empty_text_has_one_empty_line() {
        let idx = LineIndex::new("");
        assert_eq!(idx.position_of(0), Position::new(0, 0));
        assert_eq!(idx.offset_of(Position::new(0, 5)), 0);
        assert_eq!(idx.text(), "");
    }

    #[test]
    fn ranges_include_both_ends() {
        let r = Range {
            start: Position::new(1, 2),
            end: Position::new(1, 5),
        };
        assert!(r.contains(Position::new(1, 2)));
        assert!(r.contains(Position::new(1, 5)));
        assert!(!r.contains(Position::new(1, 6)));
        assert!(!r.contains(Position::new(0, 9)));
    }
}
