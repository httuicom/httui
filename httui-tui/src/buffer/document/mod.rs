use httui_core::blocks::parse_blocks;
use ropey::Rope;

use crate::buffer::block::{BlockId, BlockNode, ExecutionState};
use crate::buffer::cursor::Cursor;
use crate::buffer::segment::Segment;
use crate::error::TuiResult;
use crate::vim::marks::Marks;
use crate::vim::undo::UndoStack;

mod edit;
mod goal;
mod helpers;
mod markdown;
mod undo;

use helpers::{clamp_cursor, is_empty_prose, pad_with_prose};

/// In-memory representation of a markdown note, as a flat sequence of
/// typed segments (prose / block). Produced by
/// [`Document::from_markdown`] and rendered back via
/// [`Document::to_markdown`].
#[derive(Debug)]
pub struct Document {
    pub(super) segments: Vec<Segment>,
    /// Parallel to `segments`: `true` marks a synthetic padding run
    /// (see `pad_with_prose`). Padding covers no source line, so it
    /// serializes to nothing while empty; any other empty prose run is
    /// a real blank line.
    pub(super) pads: Vec<bool>,
    /// Whether the source ended with a newline; re-emitted on save.
    pub(super) trailing_newline: bool,
    pub(super) cursor: Cursor,
    pub(super) next_block_id: u64,
    pub(super) dirty: bool,
    /// Hash of the file text this buffer last matched (load, save, or
    /// a reconcile that found them equal); see [`Document::disk_changed`].
    pub(super) disk_hash: Option<u64>,
    pub(super) undo: UndoStack,
    /// Display column vertical motions aim for, paired with the cursor
    /// the last one left. See [`Document::goal_col`].
    pub(super) goal: Option<(Cursor, u16)>,
    /// Vim marks of this buffer.
    pub(super) marks: Marks,
}

impl Document {
    /// Parse a markdown string into a segmented document. Prose runs
    /// outside executable fences are kept verbatim in a [`Rope`]; known
    /// block types (http / db-* / e2e, and anything else registered in
    /// the core parser) become [`Segment::Block`].
    pub fn from_markdown(src: &str) -> TuiResult<Self> {
        let lines: Vec<&str> = src.lines().collect();
        let blocks = markdown::closed_blocks(src, lines.len());
        let mut next_id = 0u64;
        let segments = markdown::split_lines(&lines, &blocks, &mut next_id);
        let pads = vec![false; segments.len()];

        // Inject empty prose padding so the cursor never gets stranded
        // on a block: prepend before a leading block, append after a
        // trailing block, and slip an empty prose between adjacent
        // blocks. `to_markdown` skips padding while it stays empty.
        let (mut segments, mut pads) = pad_with_prose(segments, pads);

        let cursor = match segments.first() {
            Some(Segment::Prose(_)) => Cursor::InProse {
                segment_idx: 0,
                offset: 0,
            },
            Some(Segment::Block(_)) => Cursor::InBlock {
                segment_idx: 0,
                offset: 0,
            },
            None => {
                segments.push(Segment::Prose(Rope::new()));
                pads.push(true);
                Cursor::InProse {
                    segment_idx: 0,
                    offset: 0,
                }
            }
        };

        Ok(Self {
            segments,
            pads,
            trailing_newline: src.ends_with('\n'),
            cursor,
            next_block_id: next_id,
            dirty: false,
            disk_hash: None,
            undo: UndoStack::new(),
            goal: None,
            marks: Marks::default(),
        })
    }

    /// A document holding `text` as a single prose run — no fence
    /// parsing, so a field value that happens to contain ``` stays
    /// text. Cursor at the start.
    pub fn from_plain(text: &str) -> Self {
        Self {
            segments: vec![Segment::Prose(Rope::from_str(text))],
            pads: vec![false],
            trailing_newline: false,
            cursor: Cursor::InProse {
                segment_idx: 0,
                offset: 0,
            },
            next_block_id: 0,
            dirty: false,
            disk_hash: None,
            undo: UndoStack::new(),
            goal: None,
            marks: Marks::default(),
        }
    }

    pub fn segments(&self) -> &[Segment] {
        &self.segments
    }

    pub fn segment_count(&self) -> usize {
        self.segments.len()
    }

    pub fn block_ids(&self) -> impl Iterator<Item = BlockId> + '_ {
        self.segments.iter().filter_map(|s| match s {
            Segment::Block(b) => Some(b.id),
            _ => None,
        })
    }

    pub fn find_block_by_alias(&self, alias: &str) -> Option<&BlockNode> {
        self.segments.iter().find_map(|s| match s {
            Segment::Block(b) if b.alias.as_deref() == Some(alias) => Some(b),
            _ => None,
        })
    }

    pub fn find_block_by_id(&self, id: BlockId) -> Option<&BlockNode> {
        self.segments.iter().find_map(|s| match s {
            Segment::Block(b) if b.id == id => Some(b),
            _ => None,
        })
    }

    /// Replace the segment at `segment_idx` with `new`. No-op if the
    /// index is out of range. Used by the in-block↔prose swap so the
    /// motion/operator engine can run on the SQL body as if it were
    /// regular prose.
    pub fn replace_segment(&mut self, segment_idx: usize, new: Segment) {
        if let Some(slot) = self.segments.get_mut(segment_idx) {
            *slot = new;
        }
    }

    /// Re-parse the prose segment at `segment_idx` and splice any
    /// blocks the user just finished typing back into the document.
    /// Returns `true` when the splice changed anything.
    ///
    /// Block IDs are minted off `self.next_block_id` so subsequent
    /// re-parses don't collide. Cursor lands on the first Prose
    /// segment at or after `segment_idx` post-splice.
    pub fn reparse_prose_at(&mut self, segment_idx: usize) -> bool {
        let text = match self.segments.get(segment_idx) {
            Some(Segment::Prose(rope)) => rope.to_string(),
            _ => return false,
        };
        if parse_blocks(&text).is_empty() {
            return false;
        }
        let new_segs = markdown::split_prose(&text, &mut self.next_block_id);
        if !new_segs.iter().any(Segment::is_block) {
            return false;
        }

        let added = new_segs.len();
        self.pads.resize(self.segments.len(), false);
        self.segments.splice(segment_idx..=segment_idx, new_segs);
        self.pads
            .splice(segment_idx..=segment_idx, vec![false; added]);
        self.repad();

        // Cursor: jump to the first Prose at or after `segment_idx`.
        // Falls back to the last segment if nothing matches (defensive —
        // `pad_with_prose` guarantees a trailing Prose).
        let landing = self
            .segments
            .iter()
            .enumerate()
            .skip(segment_idx)
            .find_map(|(i, seg)| matches!(seg, Segment::Prose(_)).then_some(i))
            .unwrap_or_else(|| self.segments.len().saturating_sub(1));
        self.cursor = match self.segments.get(landing) {
            Some(Segment::Prose(_)) => Cursor::InProse {
                segment_idx: landing,
                offset: 0,
            },
            Some(Segment::Block(_)) => Cursor::InBlock {
                segment_idx: landing,
                offset: 0,
            },
            None => Cursor::InProse {
                segment_idx: 0,
                offset: 0,
            },
        };
        self.dirty = true;
        true
    }

    /// Yank the block at `segment_idx` as canonical fence markdown,
    /// terminated with `\n`. Returns `None` when the segment isn't a
    /// block. Doesn't mutate the document — used by the linewise
    /// `yy`-on-block path so the user can paste the block somewhere
    /// else and have re-parse rebuild it.
    pub fn yank_block_at(&self, segment_idx: usize) -> Option<String> {
        let Segment::Block(b) = self.segments.get(segment_idx)? else {
            return None;
        };
        let mut text = b.to_fence_markdown();
        if !text.ends_with('\n') {
            text.push('\n');
        }
        Some(text)
    }

    /// Yank + remove the block segment. Adjacent prose runs are merged
    /// so we don't strand empty Prose pads next to each other. Cursor
    /// lands at the start of the merged-or-adjacent prose. Returns the
    /// yanked fence markdown so the caller can drop it into the
    /// unnamed register.
    pub fn delete_block_at(&mut self, segment_idx: usize) -> Option<String> {
        let yanked = self.yank_block_at(segment_idx)?;
        self.pads.resize(self.segments.len(), false);
        self.segments.remove(segment_idx);
        self.pads.remove(segment_idx);

        let prev_is_prose = segment_idx > 0
            && matches!(self.segments.get(segment_idx - 1), Some(Segment::Prose(_)));
        let next_is_prose = matches!(self.segments.get(segment_idx), Some(Segment::Prose(_)));
        let landing_idx = if prev_is_prose && next_is_prose {
            // Fold the trailing prose into the leading one. Each side
            // contributes its lines (empty padding has none), so the
            // merge keeps the blank lines both sides had.
            let leading_lines = !self.is_padding(segment_idx - 1);
            let trailing_lines = !self.is_padding(segment_idx);
            let trailing = match self.segments.remove(segment_idx) {
                Segment::Prose(r) => r,
                _ => Rope::new(),
            };
            self.pads.remove(segment_idx);
            if let Some(Segment::Prose(leading)) = self.segments.get_mut(segment_idx - 1) {
                if leading_lines && trailing_lines {
                    leading.append(Rope::from_str("\n"));
                }
                leading.append(trailing);
            }
            self.pads[segment_idx - 1] = !leading_lines && !trailing_lines;
            segment_idx - 1
        } else if prev_is_prose {
            segment_idx - 1
        } else if next_is_prose {
            segment_idx
        } else {
            // Ended up with a block neighbor on at least one side —
            // re-pad will splice an empty prose; cursor lands on
            // whichever pad is closest to the deletion point.
            segment_idx.min(self.segments.len().saturating_sub(1))
        };

        self.repad();
        // Re-pad may have shifted indices; clamp.
        let landing_idx = landing_idx.min(self.segments.len().saturating_sub(1));
        self.cursor = match self.segments.get(landing_idx) {
            Some(Segment::Prose(_)) => Cursor::InProse {
                segment_idx: landing_idx,
                offset: 0,
            },
            _ => Cursor::InProse {
                segment_idx: 0,
                offset: 0,
            },
        };
        self.dirty = true;
        Some(yanked)
    }

    /// Immutable handle to the block at `segment_idx`. Returns `None`
    /// when the segment is prose or out of range.
    pub fn block_at(&self, segment_idx: usize) -> Option<&BlockNode> {
        match self.segments.get(segment_idx)? {
            Segment::Block(b) => Some(b),
            _ => None,
        }
    }

    /// Mutable handle to the block at `segment_idx`. Used by the run
    /// dispatcher to flip [`ExecutionState`] and stash `cached_result`.
    pub fn block_at_mut(&mut self, segment_idx: usize) -> Option<&mut BlockNode> {
        match self.segments.get_mut(segment_idx)? {
            Segment::Block(b) => Some(b),
            _ => None,
        }
    }

    pub fn cursor(&self) -> Cursor {
        self.cursor
    }

    pub fn marks(&self) -> &Marks {
        &self.marks
    }

    pub fn marks_mut(&mut self) -> &mut Marks {
        &mut self.marks
    }

    pub fn set_cursor(&mut self, c: Cursor) {
        self.cursor = c;
    }

    /// Move the cursor to `c`, pulled back inside the document when it
    /// points past the end or at a segment of another kind.
    pub fn set_cursor_clamped(&mut self, c: Cursor) {
        self.cursor = clamp_cursor(&self.segments, c);
    }

    /// A prose run whose every line was deleted covers no source line
    /// any more: it becomes padding, unless it is the whole document
    /// (an empty buffer still has one line).
    pub fn drop_emptied_prose(&mut self, segment_idx: usize) {
        if self.segments.len() > 1 && self.segments.get(segment_idx).is_some_and(is_empty_prose) {
            self.pads.resize(self.segments.len(), false);
            self.pads[segment_idx] = true;
        }
    }

    /// The cursor at the start of the first line after segment
    /// `segment_idx` (padding covers no line), if there is one.
    pub fn first_line_after(&self, segment_idx: usize) -> Option<Cursor> {
        let i = (segment_idx + 1..self.segments.len()).find(|&i| !self.is_padding(i))?;
        Some(match self.segments[i] {
            Segment::Prose(_) => Cursor::InProse {
                segment_idx: i,
                offset: 0,
            },
            Segment::Block(_) => Cursor::InBlock {
                segment_idx: i,
                offset: 0,
            },
        })
    }

    /// Empty synthetic padding: covers no source line.
    fn is_padding(&self, segment_idx: usize) -> bool {
        self.pads.get(segment_idx).copied().unwrap_or(false)
            && self.segments.get(segment_idx).is_some_and(is_empty_prose)
    }

    /// Re-run `pad_with_prose` over the whole segment list.
    fn repad(&mut self) {
        let segments = std::mem::take(&mut self.segments);
        let pads = std::mem::take(&mut self.pads);
        (self.segments, self.pads) = pad_with_prose(segments, pads);
    }

    /// Reparse the document from a fresh markdown string, preserving
    /// the cursor (clamped) plus any cached block state we can recover.
    /// Run state follows a block whose raw text survived unchanged,
    /// matched in document order — aliases repeat or are missing, so
    /// they can't identify a block. Edited blocks start fresh.
    ///
    /// Used by cross-segment operators (visual yank/delete spanning
    /// prose + blocks) that round-trip the doc through markdown.
    /// The undo stack and `next_block_id` counter are preserved on
    /// this side; the new `Document` is folded in.
    pub fn replace_with_text(&mut self, text: &str, new_cursor: Cursor) -> TuiResult<()> {
        type RunState = (ExecutionState, Option<serde_json::Value>, usize);
        let mut cached: Vec<Option<(String, RunState)>> = self
            .segments
            .iter()
            .filter_map(|seg| match seg {
                Segment::Block(b) => Some(Some((
                    b.raw.to_string(),
                    (b.state.clone(), b.cached_result.clone(), b.result_idx),
                ))),
                _ => None,
            })
            .collect();
        let fresh = Document::from_markdown(text)?;
        let mut new_segments = fresh.segments;
        for seg in new_segments.iter_mut() {
            if let Segment::Block(b) = seg {
                let raw = b.raw.to_string();
                let hit = cached
                    .iter_mut()
                    .find(|slot| slot.as_ref().is_some_and(|(r, _)| *r == raw))
                    .and_then(Option::take);
                if let Some((_, (state, result, result_idx))) = hit {
                    b.state = state;
                    b.cached_result = result;
                    b.result_idx = result_idx;
                }
                // Mint fresh IDs from our own counter so we don't
                // collide with previously-minted ones still alive
                // in undo snapshots.
                b.id = BlockId(self.next_block_id);
                self.next_block_id += 1;
            }
        }
        self.segments = new_segments;
        self.pads = fresh.pads;
        self.trailing_newline = fresh.trailing_newline;
        self.cursor = clamp_cursor(&self.segments, new_cursor);
        self.dirty = true;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::block::body_line_col_to_raw_offset;

    // Fixtures. Each sample is a self-contained markdown doc exercising
    // a distinct topology (block count, surrounding prose, edge placement).

    const EMPTY: &str = "";

    const ONLY_PROSE: &str = "# Title\n\nA paragraph with *emphasis* and a [link](https://x.com).\n\n- item 1\n- item 2\n";

    const ONLY_HTTP: &str = "```http alias=login\n{\"method\":\"POST\",\"url\":\"https://api.test.com/login\",\"params\":[],\"headers\":[],\"body\":\"\"}\n```\n";

    const ONLY_DB: &str = "```db-postgres alias=users connection=prod limit=10 timeout=5000 display=split\nSELECT * FROM users\n```\n";

    const ONLY_E2E: &str = "```e2e alias=flow\n{\"base_url\":\"https://api.test.com\",\"steps\":[{\"name\":\"Health\",\"method\":\"GET\",\"url\":\"/health\"}]}\n```\n";

    const PROSE_BLOCK_PROSE: &str = "# Header\n\nIntro text.\n\n```http alias=h\n{\"method\":\"GET\",\"url\":\"https://x.com\",\"params\":[],\"headers\":[],\"body\":\"\"}\n```\n\nOutro text.\n";

    const TWO_BLOCKS_CONSECUTIVE: &str = "```http alias=a\n{\"method\":\"GET\",\"url\":\"https://a.com\",\"params\":[],\"headers\":[],\"body\":\"\"}\n```\n```http alias=b\n{\"method\":\"GET\",\"url\":\"https://b.com\",\"params\":[],\"headers\":[],\"body\":\"\"}\n```\n";

    const COMPLEX: &str = "# API Usage\n\nReport for the last 30 days.\n\n- Bullet 1\n- Bullet 2\n\n```db-postgres alias=q1 connection=prod\nSELECT count(*) FROM events\n```\n\nAfter the query, some notes.\n\n```http alias=api\n{\"method\":\"GET\",\"url\":\"https://x.com/metrics\",\"params\":[],\"headers\":[],\"body\":\"\"}\n```\n\nFinal line.\n";

    const STARTS_WITH_BLOCK: &str = "```http alias=head\n{\"method\":\"GET\",\"url\":\"https://x.com\",\"params\":[],\"headers\":[],\"body\":\"\"}\n```\n\nSome prose after.\n";

    const ENDS_WITH_BLOCK: &str = "Some prose before.\n\n```http alias=tail\n{\"method\":\"GET\",\"url\":\"https://x.com\",\"params\":[],\"headers\":[],\"body\":\"\"}\n```\n";

    const WITH_NON_EXECUTABLE_FENCE: &str = "Here is JS:\n\n```javascript\nconsole.log(\"hi\");\n```\n\nAnd a real block:\n\n```http alias=x\n{\"method\":\"GET\",\"url\":\"https://x.com\",\"params\":[],\"headers\":[],\"body\":\"\"}\n```\n";

    fn assert_semantic_roundtrip(md: &str) {
        let doc = Document::from_markdown(md).unwrap();
        let serialized = doc.to_markdown();
        let reparsed = Document::from_markdown(&serialized).unwrap();

        assert_eq!(
            doc.segment_count(),
            reparsed.segment_count(),
            "segment count differs after roundtrip\nbefore: {:#?}\nafter: {:#?}",
            describe_segments(&doc),
            describe_segments(&reparsed)
        );

        for (a, b) in doc.segments().iter().zip(reparsed.segments().iter()) {
            match (a, b) {
                (Segment::Prose(ra), Segment::Prose(rb)) => {
                    assert_eq!(ra.to_string().trim_end(), rb.to_string().trim_end());
                }
                (Segment::Block(ba), Segment::Block(bb)) => {
                    assert_eq!(ba.block_type, bb.block_type);
                    assert_eq!(ba.alias, bb.alias);
                    assert_eq!(ba.display_mode, bb.display_mode);
                    assert_eq!(ba.params, bb.params);
                }
                _ => panic!("segment kind mismatch"),
            }
        }
    }

    fn describe_segments(doc: &Document) -> Vec<String> {
        doc.segments()
            .iter()
            .map(|s| match s {
                Segment::Prose(r) => format!("Prose({:?})", r.to_string()),
                Segment::Block(b) => format!("Block(type={}, alias={:?})", b.block_type, b.alias),
            })
            .collect()
    }

    #[test]
    fn roundtrip_empty() {
        let doc = Document::from_markdown(EMPTY).unwrap();
        assert_eq!(doc.segment_count(), 1);
        assert!(doc.segments()[0].is_prose());
    }

    #[test]
    fn roundtrip_only_prose() {
        assert_semantic_roundtrip(ONLY_PROSE);
    }

    #[test]
    fn roundtrip_only_http() {
        assert_semantic_roundtrip(ONLY_HTTP);
    }

    #[test]
    fn roundtrip_only_db() {
        assert_semantic_roundtrip(ONLY_DB);
    }

    #[test]
    fn roundtrip_only_e2e() {
        assert_semantic_roundtrip(ONLY_E2E);
    }

    #[test]
    fn roundtrip_prose_block_prose() {
        assert_semantic_roundtrip(PROSE_BLOCK_PROSE);
    }

    #[test]
    fn roundtrip_two_blocks_consecutive() {
        assert_semantic_roundtrip(TWO_BLOCKS_CONSECUTIVE);
    }

    #[test]
    fn roundtrip_complex() {
        assert_semantic_roundtrip(COMPLEX);
    }

    #[test]
    fn roundtrip_starts_with_block() {
        assert_semantic_roundtrip(STARTS_WITH_BLOCK);
    }

    #[test]
    fn roundtrip_ends_with_block() {
        assert_semantic_roundtrip(ENDS_WITH_BLOCK);
    }

    #[test]
    fn roundtrip_with_non_executable_fence() {
        assert_semantic_roundtrip(WITH_NON_EXECUTABLE_FENCE);
    }

    #[test]
    fn double_serialize_converges() {
        for md in [
            ONLY_PROSE,
            ONLY_HTTP,
            ONLY_DB,
            PROSE_BLOCK_PROSE,
            COMPLEX,
            STARTS_WITH_BLOCK,
            TWO_BLOCKS_CONSECUTIVE,
        ] {
            let s1 = Document::from_markdown(md).unwrap().to_markdown();
            let s2 = Document::from_markdown(&s1).unwrap().to_markdown();
            assert_eq!(s1, s2, "second serialization must match first");
        }
    }

    #[test]
    fn cursor_starts_in_prose_when_doc_starts_with_prose() {
        let doc = Document::from_markdown(ONLY_PROSE).unwrap();
        assert_eq!(
            doc.cursor(),
            Cursor::InProse {
                segment_idx: 0,
                offset: 0
            }
        );
    }

    #[test]
    fn cursor_starts_in_prose_padding_when_doc_starts_with_block() {
        // The parser injects an empty prose segment ahead of any leading
        // block so the user has somewhere to type when they land on the
        // file. The block then sits at segment index 1.
        let doc = Document::from_markdown(ONLY_HTTP).unwrap();
        assert_eq!(
            doc.cursor(),
            Cursor::InProse {
                segment_idx: 0,
                offset: 0,
            }
        );
        assert!(doc.segments()[0].is_prose());
        assert!(doc.segments()[1].is_block());
    }

    #[test]
    fn cursor_starts_in_prose_for_empty_doc() {
        let doc = Document::from_markdown(EMPTY).unwrap();
        assert_eq!(
            doc.cursor(),
            Cursor::InProse {
                segment_idx: 0,
                offset: 0
            }
        );
    }

    /// Helper: build an `InBlock` cursor at body `(line, col)` for the
    /// block at `segment_idx`.
    fn cursor_in_body(doc: &Document, segment_idx: usize, line: usize, col: usize) -> Cursor {
        let raw = match doc.segments().get(segment_idx) {
            Some(Segment::Block(b)) => &b.raw,
            _ => panic!("expected block segment at {segment_idx}"),
        };
        Cursor::InBlock {
            segment_idx,
            offset: body_line_col_to_raw_offset(raw, line, col),
        }
    }

    #[test]
    fn set_cursor_persists() {
        let mut doc = Document::from_markdown(COMPLEX).unwrap();
        let target = cursor_in_body(&doc, 1, 0, 0);
        doc.set_cursor(target);
        assert_eq!(doc.cursor(), target);
    }

    #[test]
    fn insert_char_in_block_appends_to_query() {
        let md = "# t\n\n```db-sqlite alias=q\nSELECT 1\n```\n";
        let mut doc = Document::from_markdown(md).unwrap();
        let block_idx = doc.segments().iter().position(|s| s.is_block()).unwrap();
        doc.set_cursor(cursor_in_body(&doc, block_idx, 0, 8));
        doc.insert_char_at_cursor('!');
        let query = doc.segments()[block_idx]
            .as_block()
            .unwrap()
            .params
            .get("query")
            .and_then(|v| v.as_str())
            .unwrap()
            .to_string();
        assert_eq!(query, "SELECT 1!");
        let raw = doc.segments()[block_idx].as_block().unwrap().raw.clone();
        assert_eq!(
            doc.cursor(),
            Cursor::InBlock {
                segment_idx: block_idx,
                offset: body_line_col_to_raw_offset(&raw, 0, 9),
            }
        );
    }

    #[test]
    fn newline_in_block_splits_line() {
        let md = "# t\n\n```db-sqlite alias=q\nSELECT 1\n```\n";
        let mut doc = Document::from_markdown(md).unwrap();
        let block_idx = doc.segments().iter().position(|s| s.is_block()).unwrap();
        doc.set_cursor(cursor_in_body(&doc, block_idx, 0, 6));
        doc.insert_newline_at_cursor();
        let query = doc.segments()[block_idx]
            .as_block()
            .unwrap()
            .params
            .get("query")
            .and_then(|v| v.as_str())
            .unwrap()
            .to_string();
        assert_eq!(query, "SELECT\n 1");
        let raw = doc.segments()[block_idx].as_block().unwrap().raw.clone();
        assert_eq!(
            doc.cursor(),
            Cursor::InBlock {
                segment_idx: block_idx,
                offset: body_line_col_to_raw_offset(&raw, 1, 0),
            }
        );
    }

    #[test]
    fn backspace_in_block_at_col_zero_joins_lines() {
        let md = "# t\n\n```db-sqlite alias=q\nA\nB\n```\n";
        let mut doc = Document::from_markdown(md).unwrap();
        let block_idx = doc.segments().iter().position(|s| s.is_block()).unwrap();
        doc.set_cursor(cursor_in_body(&doc, block_idx, 1, 0));
        doc.delete_char_before_cursor();
        let query = doc.segments()[block_idx]
            .as_block()
            .unwrap()
            .params
            .get("query")
            .and_then(|v| v.as_str())
            .unwrap()
            .to_string();
        assert_eq!(query, "AB");
        let raw = doc.segments()[block_idx].as_block().unwrap().raw.clone();
        assert_eq!(
            doc.cursor(),
            Cursor::InBlock {
                segment_idx: block_idx,
                offset: body_line_col_to_raw_offset(&raw, 0, 1),
            }
        );
    }

    #[test]
    fn block_ids_are_sequential() {
        let doc = Document::from_markdown(COMPLEX).unwrap();
        let ids: Vec<u64> = doc.block_ids().map(|b| b.0).collect();
        assert_eq!(ids, vec![0, 1]);
    }

    #[test]
    fn block_ids_are_unique() {
        let doc = Document::from_markdown(TWO_BLOCKS_CONSECUTIVE).unwrap();
        let ids: Vec<u64> = doc.block_ids().map(|b| b.0).collect();
        assert_eq!(ids.len(), 2);
        assert_ne!(ids[0], ids[1]);
    }

    #[test]
    fn find_block_by_id_returns_right_block() {
        let doc = Document::from_markdown(COMPLEX).unwrap();
        let ids: Vec<BlockId> = doc.block_ids().collect();
        let first = doc.find_block_by_id(ids[0]).unwrap();
        assert_eq!(first.alias.as_deref(), Some("q1"));
        let second = doc.find_block_by_id(ids[1]).unwrap();
        assert_eq!(second.alias.as_deref(), Some("api"));
    }

    #[test]
    fn find_block_by_id_rejects_unknown_id() {
        let doc = Document::from_markdown(COMPLEX).unwrap();
        assert!(doc.find_block_by_id(BlockId(999)).is_none());
    }

    #[test]
    fn find_block_by_alias_finds_match() {
        let doc = Document::from_markdown(COMPLEX).unwrap();
        let b = doc.find_block_by_alias("api").unwrap();
        assert!(b.is_http());
    }

    #[test]
    fn find_block_by_alias_returns_none_for_unknown() {
        let doc = Document::from_markdown(COMPLEX).unwrap();
        assert!(doc.find_block_by_alias("missing").is_none());
    }

    #[test]
    fn find_block_by_alias_skips_blocks_without_alias() {
        let md = "```http\n{\"method\":\"GET\",\"url\":\"https://x.com\",\"params\":[],\"headers\":[],\"body\":\"\"}\n```\n";
        let doc = Document::from_markdown(md).unwrap();
        assert!(doc.find_block_by_alias("").is_none());
    }

    #[test]
    fn non_executable_fence_stays_in_prose() {
        let doc = Document::from_markdown(WITH_NON_EXECUTABLE_FENCE).unwrap();
        let blocks: Vec<&BlockNode> = doc.segments().iter().filter_map(|s| s.as_block()).collect();
        assert_eq!(blocks.len(), 1);
        assert!(blocks[0].is_http());

        let prose_concat: String = doc
            .segments()
            .iter()
            .filter_map(|s| s.as_prose())
            .map(|r| r.to_string())
            .collect();
        assert!(prose_concat.contains("```javascript"));
    }

    #[test]
    fn starts_with_block_pads_prose_before_it() {
        let doc = Document::from_markdown(STARTS_WITH_BLOCK).unwrap();
        assert!(doc.segments()[0].is_prose());
        assert!(doc.segments()[1].is_block());
    }

    #[test]
    fn ends_with_block_pads_prose_after_it() {
        let doc = Document::from_markdown(ENDS_WITH_BLOCK).unwrap();
        let last = doc.segments().last().unwrap();
        assert!(last.is_prose());
        assert!(last.as_prose().unwrap().len_chars() == 0);
    }

    #[test]
    fn two_consecutive_blocks_yield_two_block_segments() {
        let doc = Document::from_markdown(TWO_BLOCKS_CONSECUTIVE).unwrap();
        let blocks = doc.segments().iter().filter(|s| s.is_block()).count();
        assert_eq!(blocks, 2);
    }

    #[test]
    fn execution_state_defaults_to_idle() {
        let doc = Document::from_markdown(COMPLEX).unwrap();
        for seg in doc.segments() {
            if let Segment::Block(b) = seg {
                assert_eq!(b.state, ExecutionState::Idle);
                assert!(b.cached_result.is_none());
            }
        }
    }

    #[test]
    fn undo_restores_pre_edit_state() {
        let mut d = Document::from_markdown("hello\n").unwrap();
        d.snapshot();
        d.insert_char_at_cursor('X');
        assert_eq!(d.text_in_segment_range(0, 0, 6), "Xhello");
        assert!(d.undo());
        assert_eq!(d.text_in_segment_range(0, 0, 5), "hello");
    }

    #[test]
    fn redo_reapplies_undone_change() {
        let mut d = Document::from_markdown("hello\n").unwrap();
        d.snapshot();
        d.insert_char_at_cursor('X');
        d.undo();
        assert!(d.redo());
        assert_eq!(d.text_in_segment_range(0, 0, 6), "Xhello");
    }

    #[test]
    fn fresh_doc_cannot_undo() {
        let d = Document::from_markdown("hi\n").unwrap();
        assert!(!d.can_undo());
        assert!(!d.can_redo());
    }

    #[test]
    fn new_snapshot_clears_redo_stack() {
        let mut d = Document::from_markdown("hello\n").unwrap();
        d.snapshot();
        d.insert_char_at_cursor('A');
        d.undo();
        assert!(d.can_redo());
        // A new edit invalidates the redo branch.
        d.snapshot();
        d.insert_char_at_cursor('B');
        assert!(!d.can_redo());
    }

    #[test]
    fn reparse_prose_promotes_typed_fence_into_block() {
        let mut d =
            Document::from_markdown("hello\n\n```db-postgres alias=q\nSELECT 1\n```\n").unwrap();
        d.segments = vec![Segment::Prose(Rope::from_str(
            "hello\n\n```db-postgres alias=q\nSELECT 1\n```\n",
        ))];
        let changed = d.reparse_prose_at(0);
        assert!(changed, "fence should have been detected");
        let block_count = d
            .segments
            .iter()
            .filter(|s| matches!(s, Segment::Block(_)))
            .count();
        assert_eq!(block_count, 1, "exactly one block should appear");
        assert!(matches!(d.cursor, Cursor::InProse { .. }));
    }

    #[test]
    fn reparse_prose_is_noop_when_no_fence_present() {
        let mut d = Document::from_markdown("just words\n").unwrap();
        let segs_before = d.segments.len();
        let changed = d.reparse_prose_at(0);
        assert!(!changed);
        assert_eq!(d.segments.len(), segs_before);
    }

    #[test]
    fn yank_block_at_returns_canonical_fence_markdown() {
        let d = Document::from_markdown("```db-postgres alias=q\nSELECT 1\n```\n").unwrap();
        let blk_idx = d
            .segments
            .iter()
            .position(|s| matches!(s, Segment::Block(_)))
            .unwrap();
        let yanked = d.yank_block_at(blk_idx).unwrap();
        assert!(yanked.starts_with("```db-postgres"), "got: {yanked}");
        assert!(yanked.contains("alias=q"));
        assert!(yanked.contains("SELECT 1"));
        assert!(yanked.ends_with('\n'));
        let reparsed = httui_core::blocks::parse_blocks(&yanked);
        assert_eq!(reparsed.len(), 1);
        assert_eq!(reparsed[0].alias.as_deref(), Some("q"));
    }

    #[test]
    fn yank_block_at_returns_none_for_prose_segment() {
        let d = Document::from_markdown("hello\n").unwrap();
        assert!(d.yank_block_at(0).is_none());
    }

    #[test]
    fn delete_block_at_removes_segment_and_yanks_text() {
        let mut d =
            Document::from_markdown("before\n\n```db-postgres alias=q\nSELECT 1\n```\n\nafter\n")
                .unwrap();
        let blk_idx = d
            .segments
            .iter()
            .position(|s| matches!(s, Segment::Block(_)))
            .unwrap();
        let yanked = d.delete_block_at(blk_idx).expect("yanked something");
        assert!(yanked.contains("alias=q"));
        assert!(d.segments.iter().all(|s| !matches!(s, Segment::Block(_))));
        let text: String = d
            .segments
            .iter()
            .filter_map(|s| match s {
                Segment::Prose(r) => Some(r.to_string()),
                _ => None,
            })
            .collect();
        assert!(text.contains("before"));
        assert!(text.contains("after"));
    }

    #[test]
    fn delete_then_paste_round_trips_block() {
        let mut d =
            Document::from_markdown("head\n\n```db-postgres alias=q\nSELECT 1\n```\n\ntail\n")
                .unwrap();
        let blk_idx = d
            .segments
            .iter()
            .position(|s| matches!(s, Segment::Block(_)))
            .unwrap();
        let yanked = d.delete_block_at(blk_idx).unwrap();
        let target_idx = d
            .segments
            .iter()
            .position(|s| matches!(s, Segment::Prose(_)))
            .unwrap();
        if let Some(Segment::Prose(rope)) = d.segments.get_mut(target_idx) {
            rope.append(Rope::from_str(&format!("\n{yanked}")));
        }
        assert!(d.reparse_prose_at(target_idx));
        assert_eq!(
            d.segments
                .iter()
                .filter(|s| matches!(s, Segment::Block(_)))
                .count(),
            1,
            "block reappears after paste + reparse"
        );
    }

    #[test]
    fn reparse_prose_assigns_fresh_block_ids() {
        let mut d =
            Document::from_markdown("```db-postgres alias=existing\nSELECT 1\n```\n\n").unwrap();
        let existing_id = match d.segments.iter().find(|s| matches!(s, Segment::Block(_))) {
            Some(Segment::Block(b)) => b.id,
            _ => panic!("expected a block"),
        };
        let trailing_idx = d.segments.len() - 1;
        if let Some(Segment::Prose(rope)) = d.segments.get_mut(trailing_idx) {
            rope.append(Rope::from_str("```db-mysql alias=fresh\nSELECT 2\n```\n"));
        }
        assert!(d.reparse_prose_at(trailing_idx));
        let new_ids: Vec<BlockId> = d
            .segments
            .iter()
            .filter_map(|s| match s {
                Segment::Block(b) => Some(b.id),
                _ => None,
            })
            .collect();
        assert!(new_ids.contains(&existing_id), "existing block kept its ID");
        assert!(
            new_ids.iter().all(|id| std::iter::once(id).count() == 1),
            "no duplicate IDs"
        );
    }

    #[test]
    fn insert_into_fence_opener_dissolves_block_to_prose() {
        let mut d = Document::from_markdown(ONLY_HTTP).expect("parse");
        let block_idx = d
            .segments
            .iter()
            .position(|s| matches!(s, Segment::Block(_)))
            .expect("block");
        d.set_cursor(Cursor::InBlock {
            segment_idx: block_idx,
            offset: 0,
        });
        d.insert_char_at_cursor('x');
        assert!(
            matches!(d.segments.get(block_idx), Some(Segment::Prose(_))),
            "block must dissolve to prose when fence opener breaks; got {:?}",
            d.segments.get(block_idx),
        );
        match d.cursor {
            Cursor::InProse { segment_idx, .. } => {
                assert_eq!(segment_idx, block_idx);
            }
            other => panic!("cursor must be InProse after dissolve; got {other:?}"),
        }
    }

    #[test]
    fn delete_inside_fence_opener_dissolves_block_to_prose() {
        let mut d = Document::from_markdown(ONLY_HTTP).expect("parse");
        let block_idx = d
            .segments
            .iter()
            .position(|s| matches!(s, Segment::Block(_)))
            .expect("block");
        d.set_cursor(Cursor::InBlock {
            segment_idx: block_idx,
            offset: 1,
        });
        d.delete_char_before_cursor();
        assert!(
            matches!(d.segments.get(block_idx), Some(Segment::Prose(_))),
            "block must dissolve to prose when fence opener breaks"
        );
    }

    #[test]
    fn set_cursor_clamped_pulls_a_stale_cursor_back_inside() {
        let mut d = Document::from_markdown(
            "short
",
        )
        .expect("parse");
        d.set_cursor_clamped(Cursor::InProse {
            segment_idx: 9,
            offset: 99,
        });
        assert_eq!(
            d.cursor(),
            Cursor::InProse {
                segment_idx: 0,
                offset: 5
            }
        );
    }
}
