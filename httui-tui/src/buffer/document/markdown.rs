//! Line-exact conversion between markdown text and the segment list.
//!
//! Every segment covers whole source lines: a prose run holds its lines
//! joined by `\n`, a block its fence lines. Serializing joins the
//! emitted segments with one `\n` and re-adds the source's final
//! newline, so everything outside blocks round-trips byte-for-byte.
//! The only segments that cover no line are the synthetic padding runs
//! (`Document::pads`), which emit nothing while they stay empty.

use httui_core::blocks::{parse_blocks, parser::ParsedBlock};
use ropey::Rope;

use crate::buffer::block::{BlockId, BlockNode, ExecutionState};
use crate::buffer::cursor::Cursor;
use crate::buffer::segment::Segment;

use super::Document;

/// Blocks of `text` whose closing fence exists. `parse_blocks` runs an
/// unclosed fence to the end of the text (`line_end == line_count`);
/// such a fence stays prose so the text is kept as typed.
pub(super) fn closed_blocks(text: &str, line_count: usize) -> Vec<ParsedBlock> {
    parse_blocks(text)
        .into_iter()
        .filter(|b| b.line_end < line_count)
        .collect()
}

/// Cut `lines` into prose runs and blocks (no padding). A prose run
/// always covers at least one line, so an empty run is a blank line.
pub(super) fn split_lines(
    lines: &[&str],
    blocks: &[ParsedBlock],
    next_id: &mut u64,
) -> Vec<Segment> {
    let mut out = Vec::with_capacity(blocks.len() * 2 + 1);
    let mut line_cursor = 0usize;
    for block in blocks {
        if block.line_start > line_cursor {
            let prose = lines[line_cursor..block.line_start].join("\n");
            out.push(Segment::Prose(Rope::from_str(&prose)));
        }
        // Keep the block's source lines verbatim so `Cursor::InBlock`
        // edits can mutate the rope directly.
        let raw = lines[block.line_start..=block.line_end].join("\n");
        out.push(Segment::Block(block_node(block, &raw, BlockId(*next_id))));
        *next_id += 1;
        line_cursor = block.line_end + 1;
    }
    if line_cursor < lines.len() {
        let prose = lines[line_cursor..].join("\n");
        out.push(Segment::Prose(Rope::from_str(&prose)));
    }
    out
}

/// Re-split a prose run's text, where every `\n` separates two lines.
/// `lines()` folds a final newline: right after the last closer it only
/// terminates the fence (templates and yanked blocks end with one), but
/// after trailing prose it is a blank line the run must keep.
pub(super) fn split_prose(text: &str, next_id: &mut u64) -> Vec<Segment> {
    let mut lines: Vec<&str> = text.lines().collect();
    let blocks = closed_blocks(text, lines.len());
    let prose_after_last = blocks.last().is_some_and(|b| b.line_end + 1 < lines.len());
    if text.ends_with('\n') && prose_after_last {
        lines.push("");
    }
    split_lines(&lines, &blocks, next_id)
}

fn block_node(block: &ParsedBlock, raw: &str, id: BlockId) -> BlockNode {
    BlockNode {
        id,
        raw: Rope::from_str(raw),
        block_type: block.block_type.clone(),
        alias: block.alias.clone(),
        display_mode: block.display_mode.clone(),
        params: block.params.clone(),
        state: ExecutionState::Idle,
        cached_result: None,
        result_idx: 0,
    }
}

/// Where an emitted segment lands in a rendered text, in chars.
struct Span {
    segment_idx: usize,
    start: usize,
    len: usize,
}

impl Document {
    /// Serialize the document back to markdown. Prose, blank lines and
    /// the final newline (or its absence) come back exactly as loaded;
    /// blocks are re-emitted in canonical form (e.g. DB info strings
    /// emit `alias → connection → limit → timeout → display`), so a
    /// file holding non-canonical fences is not byte-identical.
    pub fn to_markdown(&self) -> String {
        self.render(canonical_text).0
    }

    /// The text as the user sees and edits it: prose verbatim and each
    /// block's raw rope, laid out exactly like [`Document::to_markdown`].
    /// Cursor offsets (chars into a prose run or a block's raw rope)
    /// map onto it one to one through [`Document::source_offset_for`];
    /// the canonical re-serialization would shift them while a block
    /// is being typed into.
    pub fn source_text(&self) -> String {
        self.render(source_text_of).0
    }

    /// Translate a `(segment_idx, offset)` pair to a flat char offset
    /// inside `to_markdown()`. Used by cross-segment operators that
    /// need to reason about the doc as one rope. Padding maps to where
    /// the next emitted segment starts; out-of-range inputs clamp to
    /// the end of the last emitted segment.
    pub fn global_offset_for(&self, segment_idx: usize, offset: usize) -> usize {
        offset_in(&self.render(canonical_text).1, segment_idx, offset)
    }

    /// Inverse of [`Document::global_offset_for`]: the cursor at char
    /// `target` of `to_markdown()`. Past the end, parks at the start
    /// of the last segment.
    pub fn cursor_at_global_offset(&self, target: usize) -> Cursor {
        self.cursor_in(&self.render(canonical_text).1, target)
    }

    /// [`Document::global_offset_for`] over [`Document::source_text`].
    /// Reads segment lengths only, so it never builds the text.
    pub fn source_offset_for(&self, segment_idx: usize, offset: usize) -> usize {
        offset_in(&self.source_spans(), segment_idx, offset)
    }

    /// Inverse of [`Document::source_offset_for`]. The `\n` joining two
    /// segments belongs to the first one; past the end, parks at the
    /// start of the last segment.
    pub fn cursor_at_source_offset(&self, target: usize) -> Cursor {
        self.cursor_in(&self.source_spans(), target)
    }

    fn source_spans(&self) -> Vec<Span> {
        spans_of(self.emitted().map(|(i, seg)| {
            let len = match seg {
                Segment::Prose(r) => r.len_chars(),
                Segment::Block(b) => b.raw.len_chars(),
            };
            (i, len)
        }))
    }

    /// Segments that produce text: all but empty padding.
    fn emitted(&self) -> impl Iterator<Item = (usize, &Segment)> {
        self.segments
            .iter()
            .enumerate()
            .filter(|(i, _)| !self.is_padding(*i))
    }

    fn cursor_in(&self, spans: &[Span], target: usize) -> Cursor {
        for s in spans {
            if target >= s.start && target <= s.start + s.len {
                let offset = target - s.start;
                return match self.segments[s.segment_idx] {
                    Segment::Prose(_) => Cursor::InProse {
                        segment_idx: s.segment_idx,
                        offset,
                    },
                    Segment::Block(_) => Cursor::InBlock {
                        segment_idx: s.segment_idx,
                        offset,
                    },
                };
            }
        }
        Cursor::InProse {
            segment_idx: self.segments.len().saturating_sub(1),
            offset: 0,
        }
    }

    /// Join the emitted segments' text with one `\n` and re-add the
    /// source's final newline.
    fn render(&self, text_of: fn(&Segment) -> String) -> (String, Vec<Span>) {
        let texts: Vec<(usize, String)> =
            self.emitted().map(|(i, seg)| (i, text_of(seg))).collect();
        let spans = spans_of(texts.iter().map(|(i, t)| (*i, t.chars().count())));
        let mut out = texts
            .into_iter()
            .map(|(_, t)| t)
            .collect::<Vec<_>>()
            .join("\n");
        if self.trailing_newline && !spans.is_empty() {
            out.push('\n');
        }
        (out, spans)
    }
}

fn canonical_text(seg: &Segment) -> String {
    match seg {
        Segment::Prose(r) => r.to_string(),
        Segment::Block(b) => b.to_fence_markdown(),
    }
}

fn source_text_of(seg: &Segment) -> String {
    match seg {
        Segment::Prose(r) => r.to_string(),
        Segment::Block(b) => b.raw.to_string(),
    }
}

/// Lay `(segment_idx, char_len)` pairs out back to back, one `\n`
/// between neighbours.
fn spans_of(lens: impl Iterator<Item = (usize, usize)>) -> Vec<Span> {
    let mut spans: Vec<Span> = Vec::new();
    let mut chars = 0usize;
    for (segment_idx, len) in lens {
        if !spans.is_empty() {
            chars += 1;
        }
        spans.push(Span {
            segment_idx,
            start: chars,
            len,
        });
        chars += len;
    }
    spans
}

/// Char offset of `(segment_idx, offset)` in the text `spans` lay out.
/// Padding maps to where the next emitted segment starts; out-of-range
/// inputs clamp to the end of the last emitted segment.
fn offset_in(spans: &[Span], segment_idx: usize, offset: usize) -> usize {
    if let Some(s) = spans.iter().find(|s| s.segment_idx == segment_idx) {
        return s.start + offset.min(s.len);
    }
    spans
        .iter()
        .find(|s| s.segment_idx > segment_idx)
        .map(|s| s.start)
        .unwrap_or_else(|| spans.last().map_or(0, |s| s.start + s.len))
}

#[cfg(test)]
#[path = "markdown_tests.rs"]
mod tests;
