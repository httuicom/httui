//! The text-editing element shared by every editable field: BLOCKS
//! view regions (URL, headers, body, query) and modal form fields.
//!
//! A field is a sub-[`Document`] the regular vim / standard engine
//! edits through the `App::document` / `document_mut` redirect, so
//! motions, operators, counts, visual mode, undo and paste all work
//! inside it without a second implementation.

use crate::buffer::{Cursor, Document};

/// Which engine sub-mode the field opened in: `Insert` lands at the end
/// of the text ready to type, `Normal` at the start for browsing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditSubMode {
    Normal,
    Insert,
}

pub struct TextInput {
    pub doc: Document,
    pub sub_mode: EditSubMode,
}

impl std::fmt::Debug for TextInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextInput")
            .field("sub_mode", &self.sub_mode)
            .field("len", &self.current_text().len())
            .finish()
    }
}

impl TextInput {
    pub fn new(initial: &str, sub_mode: EditSubMode) -> Self {
        let mut doc = Document::from_plain(initial);
        if matches!(sub_mode, EditSubMode::Insert) {
            doc.set_cursor(Cursor::InProse {
                segment_idx: 0,
                offset: initial.chars().count(),
            });
        }
        Self { doc, sub_mode }
    }

    pub fn current_text(&self) -> String {
        let s = self.doc.to_markdown();
        s.strip_suffix('\n').map(str::to_string).unwrap_or(s)
    }

    /// The text for a single-line field: line breaks (from a paste or
    /// a register holding several lines) are dropped.
    pub fn single_line_text(&self) -> String {
        self.current_text()
            .chars()
            .filter(|c| *c != '\n' && *c != '\r')
            .collect()
    }

    /// Char offset of the caret inside the field text.
    pub fn cursor_offset(&self) -> usize {
        match self.doc.cursor() {
            Cursor::InProse { offset, .. } | Cursor::InBlock { offset, .. } => offset,
            Cursor::InBlockResult { .. } => 0,
        }
    }

    /// `(row, char col)` of the caret inside the field text.
    pub fn cursor_row_col(&self) -> (usize, usize) {
        let mut row = 0usize;
        let mut col = 0usize;
        for ch in self.current_text().chars().take(self.cursor_offset()) {
            if ch == '\n' {
                row += 1;
                col = 0;
            } else {
                col += 1;
            }
        }
        (row, col)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insert_opens_at_the_end_normal_at_the_start() {
        let t = TextInput::new("abc", EditSubMode::Insert);
        assert_eq!(t.cursor_row_col(), (0, 3));
        let n = TextInput::new("abc", EditSubMode::Normal);
        assert_eq!(n.cursor_row_col(), (0, 0));
    }

    #[test]
    fn fences_stay_plain_text() {
        let t = TextInput::new("```http x```", EditSubMode::Normal);
        assert_eq!(t.current_text(), "```http x```");
        assert_eq!(t.doc.segment_count(), 1);
    }

    #[test]
    fn single_line_text_drops_line_breaks() {
        let t = TextInput::new("a\nb\r\nc", EditSubMode::Normal);
        assert_eq!(t.single_line_text(), "abc");
        assert_eq!(t.current_text(), "a\nb\r\nc");
    }

    #[test]
    fn cursor_row_col_counts_lines() {
        let mut t = TextInput::new("ab\ncd", EditSubMode::Normal);
        t.doc.set_cursor(Cursor::InProse {
            segment_idx: 0,
            offset: 4,
        });
        assert_eq!(t.cursor_row_col(), (1, 1));
        assert_eq!(t.cursor_offset(), 4);
    }
}
