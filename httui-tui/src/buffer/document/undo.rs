//! Undo / redo wiring on top of `vim::undo::UndoStack`, plus the dirty
//! flag. Snapshots capture `(segments, pads, cursor, next_block_id,
//! revision)`.
//!
//! The `dirty` field means "edited since the live revision was
//! stamped". Stamping (`settle_revision`) happens whenever the live
//! state must be named — before it goes onto either history stack and
//! on save — so restoring a snapshot restores its revision exactly, and
//! landing back on the saved revision reads clean.

use crate::buffer::block::BlockNode;
use crate::buffer::cursor::Cursor;
use crate::buffer::segment::Segment;
use crate::vim::undo::Snapshot;

use super::Document;

fn text_hash(text: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut h);
    h.finish()
}

impl Document {
    /// Capture the current state onto the undo past stack. Called by
    /// the dispatch layer immediately before any undoable command —
    /// `i`/`a`/`o`/`O`, operators that modify (`d`/`c`), paste.
    pub fn snapshot(&mut self) {
        self.settle_revision();
        self.undo.push(self.snapshot_of_self());
    }

    /// Where undoing the last snapshot puts the cursor back.
    pub fn set_undo_cursor(&mut self, cursor: Cursor) {
        self.undo.set_last_cursor(cursor);
    }

    /// Forget the snapshot taken for a command that ended up changing
    /// nothing, so `u` undoes the change before it.
    pub fn drop_last_snapshot(&mut self) {
        let _ = self.undo.pop_undo();
    }

    /// Restore the most recent past snapshot. Returns `false` when the
    /// stack is empty (nothing to undo).
    pub fn undo(&mut self) -> bool {
        let Some(snap) = self.undo.pop_undo() else {
            return false;
        };
        self.settle_revision();
        let current = self.snapshot_of_self();
        self.undo.push_redo(current);
        self.restore(snap);
        true
    }

    /// Pop a redo snapshot (set up by a prior `undo`) and apply it.
    /// Returns `false` if the redo stack is empty.
    pub fn redo(&mut self) -> bool {
        let Some(snap) = self.undo.pop_redo() else {
            return false;
        };
        self.settle_revision();
        let current = self.snapshot_of_self();
        self.undo.push_past(current);
        self.restore(snap);
        true
    }

    pub fn can_undo(&self) -> bool {
        self.undo.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.undo.can_redo()
    }

    /// Whether the content differs from the last load or save.
    pub fn is_dirty(&self) -> bool {
        self.dirty || !self.undo.at_saved_revision()
    }

    /// The current content was just written to disk.
    pub fn mark_clean(&mut self) {
        self.settle_revision();
        self.undo.mark_saved();
    }

    /// Record that this buffer matches the file text `disk`.
    pub fn note_disk_text(&mut self, disk: &str) {
        self.disk_hash = Some(text_hash(disk));
    }

    /// Whether the file now reads `disk` while this buffer was loaded
    /// from, or saved as, something else. `false` when the buffer
    /// never matched a file (built from a string), since there is no
    /// baseline to compare with.
    pub fn disk_changed(&self, disk: &str) -> bool {
        self.disk_hash.is_some_and(|h| h != text_hash(disk))
    }

    /// Carry `other`'s file baseline over to a buffer rebuilt from it.
    pub fn inherit_disk_text(&mut self, other: &Document) {
        self.disk_hash = other.disk_hash;
    }

    /// Force the dirty flag to `true`. Used by edits that swap the
    /// document wholesale (e.g. `:%s/foo/bar/g` re-parses the
    /// markdown and replaces the doc) — those don't go through the
    /// per-keystroke `insert_*` paths that normally set the flag.
    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    /// Position in the history, for [`Self::reblock_snapshots_since`].
    pub fn history_mark(&self) -> u64 {
        self.undo.push_mark()
    }

    /// In every snapshot pushed since `mark`, turn the prose run at
    /// `segment_idx` back into `template` with that prose as its raw
    /// text (a cursor inside it becomes `InBlock`). The in-block swap
    /// edits a block as prose; history must hold the block form so
    /// undo/redo restore it wherever the cursor is.
    pub fn reblock_snapshots_since(&mut self, mark: u64, segment_idx: usize, template: &BlockNode) {
        for snap in self.undo.pushed_since_mut(mark) {
            reblock(&mut snap.segments, &mut snap.cursor, segment_idx, template);
        }
    }

    fn settle_revision(&mut self) {
        if self.dirty {
            self.undo.mint_revision();
            self.dirty = false;
        }
    }

    pub(super) fn snapshot_of_self(&self) -> Snapshot {
        Snapshot {
            segments: self.segments.clone(),
            pads: self.pads.clone(),
            cursor: self.cursor,
            next_block_id: self.next_block_id,
            revision: self.undo.revision(),
        }
    }

    pub(super) fn restore(&mut self, snap: Snapshot) {
        self.segments = snap.segments;
        self.pads = snap.pads;
        self.cursor = snap.cursor;
        self.next_block_id = snap.next_block_id;
        self.undo.set_revision(snap.revision);
        self.dirty = false;
    }
}

fn reblock(
    segments: &mut [Segment],
    cursor: &mut Cursor,
    segment_idx: usize,
    template: &BlockNode,
) {
    let Some(slot) = segments.get_mut(segment_idx) else {
        return;
    };
    let Segment::Prose(rope) = slot else {
        return;
    };
    let mut block = template.clone();
    block.raw = rope.clone();
    block.reparse_from_raw();
    let len = block.raw.len_chars();
    *slot = Segment::Block(block);
    if let Cursor::InProse {
        segment_idx: at,
        offset,
    } = *cursor
    {
        if at == segment_idx {
            *cursor = Cursor::InBlock {
                segment_idx,
                offset: offset.min(len),
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use ropey::Rope;

    use super::*;

    const NOTE: &str = "intro\n\n```http alias=a\nGET https://x.example\n```\n\ntail\n";

    fn doc() -> Document {
        Document::from_markdown(NOTE).unwrap()
    }

    fn block_idx(d: &Document) -> usize {
        d.segments().iter().position(Segment::is_block).unwrap()
    }

    fn type_in_prose(d: &mut Document, text: &str) {
        d.set_cursor(Cursor::InProse {
            segment_idx: 0,
            offset: 0,
        });
        for c in text.chars() {
            d.insert_char_at_cursor(c);
        }
    }

    #[test]
    fn fresh_document_is_clean() {
        assert!(!doc().is_dirty());
        assert!(!Document::from_plain("x").is_dirty());
    }

    #[test]
    fn undo_back_to_the_loaded_content_is_clean_and_redo_is_dirty() {
        let mut d = doc();
        d.snapshot();
        type_in_prose(&mut d, ":");
        assert!(d.is_dirty());
        assert!(d.undo());
        assert!(!d.is_dirty());
        assert!(d.redo());
        assert!(d.is_dirty());
        assert!(d.undo());
        assert!(!d.is_dirty());
    }

    #[test]
    fn coalesced_edits_after_a_snapshot_get_their_own_revision() {
        let mut d = doc();
        let loaded = d.to_markdown();
        d.snapshot();
        type_in_prose(&mut d, "a");
        d.mark_clean();
        // Typing continues in the same undo group: no new snapshot.
        type_in_prose(&mut d, "b");
        assert!(d.is_dirty());
        assert!(d.undo());
        assert_eq!(d.to_markdown(), loaded);
        assert!(d.is_dirty(), "disk holds `a`, the buffer holds neither");
        assert!(d.redo());
        assert!(d.is_dirty(), "disk holds `a`, the buffer holds `ba`");
    }

    #[test]
    fn save_marks_the_current_revision_as_saved() {
        let mut d = doc();
        d.snapshot();
        type_in_prose(&mut d, "a");
        d.mark_clean();
        assert!(!d.is_dirty());
        d.snapshot();
        type_in_prose(&mut d, "b");
        assert!(d.undo());
        assert!(!d.is_dirty(), "back on the saved revision");
        assert!(d.undo());
        assert!(d.is_dirty(), "the pre-save revision differs from disk");
        // Saving an older revision moves the marker there.
        d.mark_clean();
        assert!(d.redo());
        assert!(d.is_dirty());
        assert!(d.undo());
        assert!(!d.is_dirty());
    }

    #[test]
    fn mark_dirty_without_an_edit_still_reads_dirty() {
        let mut d = doc();
        d.mark_dirty();
        assert!(d.is_dirty());
        d.mark_clean();
        assert!(!d.is_dirty());
    }

    #[test]
    fn disk_changed_compares_against_the_last_matched_text() {
        let mut d = doc();
        // Built from a string: no baseline, so never "changed".
        assert!(!d.disk_changed("anything"));
        d.note_disk_text(NOTE);
        assert!(!d.disk_changed(NOTE));
        assert!(d.disk_changed("rewritten"));
        let mut rebuilt = doc();
        rebuilt.inherit_disk_text(&d);
        assert!(rebuilt.disk_changed("rewritten"));
        assert!(!rebuilt.disk_changed(NOTE));
    }

    #[test]
    fn undo_and_redo_on_empty_stacks_report_false() {
        let mut d = doc();
        assert!(!d.can_undo());
        assert!(!d.undo());
        assert!(!d.can_redo());
        assert!(!d.redo());
        d.snapshot();
        assert!(d.can_undo());
        assert!(d.undo());
        assert!(d.can_redo());
    }

    #[test]
    fn reblock_restores_the_block_form_in_newer_snapshots() {
        let mut d = doc();
        let idx = block_idx(&d);
        let template = d.block_at(idx).unwrap().clone();
        let older = d.history_mark();
        d.snapshot();
        let mark = d.history_mark();
        // Mimic the in-block swap: the block becomes a prose run.
        let raw = template.raw.to_string();
        d.replace_segment(idx, Segment::Prose(Rope::from_str(&raw)));
        d.set_cursor(Cursor::InProse {
            segment_idx: idx,
            offset: 3,
        });
        d.snapshot();
        d.reblock_snapshots_since(mark, idx, &template);
        d.replace_segment(idx, Segment::Block(template.clone()));

        assert!(d.undo());
        assert!(
            d.block_at(idx).is_some(),
            "swapped snapshot holds the block"
        );
        assert_eq!(d.block_at(idx).unwrap().raw.to_string(), raw);
        assert_eq!(d.block_at(idx).unwrap().id, template.id);
        assert_eq!(
            d.cursor(),
            Cursor::InBlock {
                segment_idx: idx,
                offset: 3
            }
        );
        // Marks before the older snapshot cover it too; reblocking an
        // already-block segment is a no-op.
        d.reblock_snapshots_since(older, idx, &template);
        assert!(d.undo());
        assert!(d.block_at(idx).is_some());
    }

    #[test]
    fn reblock_leaves_other_segments_and_cursors_alone() {
        let template = doc().block_at(block_idx(&doc())).unwrap().clone();
        let mut segments = vec![Segment::Prose(Rope::from_str("abc"))];
        let mut cursor = Cursor::InProse {
            segment_idx: 0,
            offset: 99,
        };
        reblock(&mut segments, &mut cursor, 5, &template);
        assert!(segments[0].as_prose().is_some(), "out of range: untouched");

        let mut segments = vec![
            Segment::Prose(Rope::from_str("abc")),
            Segment::Prose(Rope::from_str("```http\nGET /\n```")),
        ];
        reblock(&mut segments, &mut cursor, 1, &template);
        assert!(segments[1].is_block());
        assert!(
            matches!(cursor, Cursor::InProse { segment_idx: 0, .. }),
            "a cursor in another segment stays put"
        );

        let mut cursor = Cursor::InProse {
            segment_idx: 0,
            offset: 99,
        };
        reblock(&mut segments, &mut cursor, 0, &template);
        assert_eq!(
            cursor,
            Cursor::InBlock {
                segment_idx: 0,
                offset: 3
            },
            "offset clamps to the raw length"
        );
    }
}
