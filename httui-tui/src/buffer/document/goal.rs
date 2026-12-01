//! Sticky column for vertical motions. Up/Down keep aiming at the
//! display column the first of a run started from, so crossing a short
//! line doesn't drag the caret to its end for good.
//!
//! The goal is keyed to the cursor it was stored with: any cursor
//! change that isn't a vertical motion (click, horizontal move, edit
//! that moves the caret) makes it stale without every such path having
//! to clear it. Actions that leave the caret in place but still
//! re-anchor it (an edit at the caret) clear it explicitly.

use super::Document;

impl Document {
    /// The display column the next vertical motion aims for, when the
    /// cursor still sits where the last vertical motion left it.
    pub fn goal_col(&self) -> Option<u16> {
        self.goal
            .filter(|(at, _)| *at == self.cursor)
            .map(|(_, col)| col)
    }

    /// Remember `col` as the goal for the cursor as it is now.
    pub fn set_goal_col(&mut self, col: u16) {
        self.goal = Some((self.cursor, col));
    }

    pub fn clear_goal_col(&mut self) {
        self.goal = None;
    }
}

#[cfg(test)]
mod tests {
    use crate::buffer::{Cursor, Document};

    fn at(offset: usize) -> Cursor {
        Cursor::InProse {
            segment_idx: 0,
            offset,
        }
    }

    #[test]
    fn a_fresh_document_has_no_goal() {
        assert_eq!(Document::from_plain("abc").goal_col(), None);
        assert_eq!(Document::from_markdown("abc\n").unwrap().goal_col(), None);
    }

    #[test]
    fn the_goal_holds_while_the_cursor_stays_put() {
        let mut d = Document::from_plain("abc\ndef");
        d.set_cursor(at(1));
        d.set_goal_col(7);
        assert_eq!(d.goal_col(), Some(7));
    }

    #[test]
    fn moving_the_cursor_elsewhere_makes_the_goal_stale() {
        let mut d = Document::from_plain("abc\ndef");
        d.set_goal_col(7);
        d.set_cursor(at(2));
        assert_eq!(d.goal_col(), None);
        d.set_cursor(at(0));
        assert_eq!(d.goal_col(), Some(7), "same cursor, same goal");
    }

    #[test]
    fn clearing_drops_the_goal() {
        let mut d = Document::from_plain("abc");
        d.set_goal_col(3);
        d.clear_goal_col();
        assert_eq!(d.goal_col(), None);
    }
}
