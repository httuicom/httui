//! Snapshot-based undo / redo. The whole document state goes onto the
//! past stack before each undoable command; `u` pops it, `<C-r>` puts
//! the future back.
//!
//! Cost: each snapshot clones `Vec<Segment>`. Ropes share data via
//! Ropey's CoW tree, and blocks are small structs — duplicates of an
//! unmodified document are cheap. The capacity (`DEFAULT_CAPACITY`)
//! caps the past at 100 commands so memory is bounded even for long
//! editing sessions.
//!
//! Every state carries a revision, and the stack remembers which one
//! is on disk, so undo/redo landing on the saved content reads clean.

use std::collections::VecDeque;

use crate::buffer::{Cursor, Segment};

const DEFAULT_CAPACITY: usize = 100;

#[derive(Debug, Clone)]
pub struct Snapshot {
    pub segments: Vec<Segment>,
    /// Padding flags parallel to `segments` (see `Document::pads`).
    pub pads: Vec<bool>,
    pub cursor: Cursor,
    pub next_block_id: u64,
    /// Content identity: two states with the same revision hold the
    /// same text, so landing on the saved revision means "clean".
    pub revision: u64,
}

#[derive(Debug)]
pub struct UndoStack {
    past: VecDeque<Snapshot>,
    future: Vec<Snapshot>,
    capacity: usize,
    /// Total `push` calls, never decremented, so a mark taken before an
    /// action still finds that action's snapshots after capacity drops.
    pushes: u64,
    /// Revision of the live content.
    revision: u64,
    /// Revision whose content matches the file on disk.
    saved_revision: u64,
    /// Last revision handed out. Revisions are never reused, so a stale
    /// one can't alias newer content.
    last_minted: u64,
}

impl UndoStack {
    pub fn new() -> Self {
        Self {
            past: VecDeque::new(),
            future: Vec::new(),
            capacity: DEFAULT_CAPACITY,
            pushes: 0,
            revision: 0,
            saved_revision: 0,
            last_minted: 0,
        }
    }

    /// Record a snapshot of the current state. Drops the oldest entry
    /// when we hit the capacity ceiling. Pushing invalidates the redo
    /// stack — branching history would surprise users.
    pub fn push(&mut self, snap: Snapshot) {
        if self.past.len() == self.capacity {
            self.past.pop_front();
        }
        self.past.push_back(snap);
        self.future.clear();
        self.pushes += 1;
    }

    /// Re-aim the newest snapshot's cursor: vim's undo returns to where
    /// the change started (an operator's range start), not to where the
    /// caret was when the command was typed.
    pub fn set_last_cursor(&mut self, cursor: Cursor) {
        if let Some(snap) = self.past.back_mut() {
            snap.cursor = cursor;
        }
    }

    /// Opaque position in the push sequence, for [`Self::pushed_since_mut`].
    pub fn push_mark(&self) -> u64 {
        self.pushes
    }

    /// The past snapshots pushed after `mark` that are still on the
    /// stack, oldest first.
    pub fn pushed_since_mut(&mut self, mark: u64) -> impl Iterator<Item = &mut Snapshot> {
        let pushed = usize::try_from(self.pushes.saturating_sub(mark)).unwrap_or(usize::MAX);
        let skip = self.past.len().saturating_sub(pushed);
        self.past.iter_mut().skip(skip)
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Give the live content a fresh revision (it was edited).
    pub fn mint_revision(&mut self) {
        self.last_minted += 1;
        self.revision = self.last_minted;
    }

    /// The live content became a snapshot's content again.
    pub fn set_revision(&mut self, revision: u64) {
        self.revision = revision;
    }

    /// The live content now matches the file on disk.
    pub fn mark_saved(&mut self) {
        self.saved_revision = self.revision;
    }

    pub fn at_saved_revision(&self) -> bool {
        self.revision == self.saved_revision
    }

    /// Pop the most recent past snapshot and return it. Caller is
    /// responsible for handing the *current* state back via `push_redo`
    /// so the user can `<C-r>`.
    pub fn pop_undo(&mut self) -> Option<Snapshot> {
        self.past.pop_back()
    }

    pub fn push_redo(&mut self, snap: Snapshot) {
        self.future.push(snap);
    }

    pub fn pop_redo(&mut self) -> Option<Snapshot> {
        self.future.pop()
    }

    /// Caller side of the ledger: when a redo step replays, the now-old
    /// state goes back onto the past stack. Doesn't touch `future` —
    /// that's still a valid forward branch.
    pub fn push_past(&mut self, snap: Snapshot) {
        if self.past.len() == self.capacity {
            self.past.pop_front();
        }
        self.past.push_back(snap);
    }

    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }
}

impl Default for UndoStack {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ropey::Rope;

    fn snap(text: &str) -> Snapshot {
        Snapshot {
            segments: vec![Segment::Prose(Rope::from_str(text))],
            pads: vec![false],
            cursor: Cursor::InProse {
                segment_idx: 0,
                offset: 0,
            },
            next_block_id: 0,
            revision: 0,
        }
    }

    #[test]
    fn push_then_undo_returns_snapshot() {
        let mut s = UndoStack::new();
        s.push(snap("a"));
        let popped = s.pop_undo().unwrap();
        assert_eq!(popped.segments[0].as_prose().unwrap().to_string(), "a");
    }

    #[test]
    fn push_clears_future() {
        let mut s = UndoStack::new();
        s.push(snap("a"));
        s.push_redo(snap("b"));
        assert!(s.can_redo());
        s.push(snap("c"));
        assert!(!s.can_redo());
    }

    #[test]
    fn capacity_drops_oldest() {
        let mut s = UndoStack::new();
        s.capacity = 3;
        s.push(snap("a"));
        s.push(snap("b"));
        s.push(snap("c"));
        s.push(snap("d"));
        assert_eq!(s.past.len(), 3);
        // oldest is gone
        assert_eq!(
            s.pop_undo().unwrap().segments[0]
                .as_prose()
                .unwrap()
                .to_string(),
            "d"
        );
    }

    #[test]
    fn pushed_since_yields_only_the_newer_snapshots() {
        let mut s = UndoStack::new();
        s.push(snap("a"));
        let mark = s.push_mark();
        assert_eq!(s.pushed_since_mut(mark).count(), 0);
        s.push(snap("b"));
        s.push(snap("c"));
        let texts: Vec<String> = s
            .pushed_since_mut(mark)
            .map(|x| x.segments[0].as_prose().unwrap().to_string())
            .collect();
        assert_eq!(texts, vec!["b", "c"]);
    }

    #[test]
    fn pushed_since_survives_capacity_drops() {
        let mut s = UndoStack::new();
        s.capacity = 2;
        let mark = s.push_mark();
        s.push(snap("a"));
        s.push(snap("b"));
        s.push(snap("c"));
        assert_eq!(s.pushed_since_mut(mark).count(), 2);
        // A redo replay isn't a new push.
        let mark = s.push_mark();
        s.push_past(snap("d"));
        assert_eq!(s.pushed_since_mut(mark).count(), 0);
    }

    #[test]
    fn revisions_track_the_saved_one() {
        let mut s = UndoStack::default();
        assert!(s.at_saved_revision(), "fresh history matches disk");
        s.mint_revision();
        let edited = s.revision();
        assert_ne!(edited, 0);
        assert!(!s.at_saved_revision());
        s.set_revision(0);
        assert!(s.at_saved_revision());
        s.set_revision(edited);
        s.mark_saved();
        assert!(s.at_saved_revision());
        s.mint_revision();
        assert_ne!(s.revision(), edited, "revisions are never reused");
    }
}
