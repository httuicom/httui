//! Block source as the cards paint it: the raw lines the user edits,
//! styled with the semantic tokens and diagnostics `httui-lsp` sent for
//! the note.
//!
//! Both are positioned against the text the server had at the version
//! they are stamped with. That text is compared with the document being
//! painted: ranges inside the common prefix keep their offsets, ranges
//! inside the common suffix shift by the length difference, and ranges
//! touching the changed span are dropped. A reply that lost the race
//! with the next keystroke therefore never paints a wrong range, and
//! the blocks the keystroke didn't touch keep their colors.

use std::collections::HashMap;

use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ropey::Rope;

use crate::buffer::block::body_line_count;
use crate::buffer::{Document, Segment};
use crate::lsp::{LineIndex, LspHost, Position};

use super::token_style::{diagnostic_style, token_style};

/// Styles over one block's raw text, by raw line (0 is the fence
/// header).
#[derive(Debug, Default, Clone, PartialEq)]
pub(crate) struct BlockMarks {
    lines: Vec<Vec<Mark>>,
}

/// `style` over chars `start..end` of a line.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Mark {
    start: usize,
    end: usize,
    style: Style,
}

impl BlockMarks {
    fn push(&mut self, line: usize, start: usize, end: usize, style: Style) {
        if self.lines.len() <= line {
            self.lines.resize_with(line + 1, Vec::new);
        }
        self.lines[line].push(Mark { start, end, style });
    }
}

/// Marks of every block of a document, by segment index.
pub(crate) type DocMarks = HashMap<usize, BlockMarks>;

/// Raw line `line` of a block, whose text is `text`: `base` everywhere,
/// then each mark patched over it — tokens first, diagnostics on top.
pub(crate) fn source_line(
    marks: Option<&BlockMarks>,
    line: usize,
    text: &str,
    base: Style,
) -> Line<'static> {
    let line_marks = marks
        .and_then(|m| m.lines.get(line))
        .map_or(&[][..], Vec::as_slice);
    if line_marks.is_empty() {
        return Line::from(Span::styled(text.to_string(), base));
    }
    let chars: Vec<char> = text.chars().collect();
    let mut styles = vec![base; chars.len()];
    for m in line_marks {
        for s in styles.iter_mut().take(m.end).skip(m.start) {
            *s = s.patch(m.style);
        }
    }
    let mut spans = Vec::new();
    let mut start = 0;
    for i in 1..=chars.len() {
        if i == chars.len() || styles[i] != styles[start] {
            let run: String = chars[start..i].iter().collect();
            spans.push(Span::styled(run, styles[start]));
            start = i;
        }
    }
    Line::from(spans)
}

/// The block's body lines (between the fence header and the closer):
/// exactly as many as `buffer::layout` reserves rows for.
pub(crate) fn body_lines(raw: &Rope) -> Vec<String> {
    (1..=body_line_count(raw))
        .map(|i| line_text(raw, i))
        .collect()
}

/// Raw line `i` without its line break.
pub(crate) fn line_text(raw: &Rope, i: usize) -> String {
    let mut s = raw.line(i).to_string();
    while s.ends_with(['\n', '\r']) {
        s.pop();
    }
    s
}

/// Raw index of the closer line, when the block has one.
pub(crate) fn closer_line(raw: &Rope) -> Option<usize> {
    let idx = body_line_count(raw) + 1;
    (raw.len_lines() > idx).then_some(idx)
}

/// Marks for every block of `doc` from what the server last sent for
/// `uri`; empty when nothing it sent still maps onto `doc`.
pub(crate) fn doc_marks(doc: &Document, uri: &str, lsp: &LspHost) -> DocMarks {
    let mut out = DocMarks::new();
    let tokens = lsp.results().semantic_tokens.get(uri);
    let diagnostics = lsp.diagnostics().get(uri);
    if tokens.is_none() && diagnostics.is_none() {
        return out;
    }
    let current = doc.source_text();
    let blocks = block_spans(doc);
    if let Some(stamped) = tokens {
        if let Some(map) = lsp
            .text_at(uri, stamped.version)
            .map(|old| Remap::new(old, &current))
        {
            for t in &stamped.value {
                let start = Position::new(t.line, t.start);
                let end = Position::new(t.line, t.start.saturating_add(t.length));
                if let Some(range) = map.range(start, end) {
                    place(&blocks, range, &mut out, |text| {
                        token_style(&t.token_type, &t.modifiers, text)
                    });
                }
            }
        }
    }
    if let Some(published) = diagnostics {
        if let Some(map) = published
            .version
            .and_then(|v| lsp.text_at(uri, v))
            .map(|old| Remap::new(old, &current))
        {
            let mut items: Vec<_> = published.items.iter().collect();
            // Most severe last, so its color wins where ranges overlap.
            items.sort_by_key(|d| std::cmp::Reverse(d.severity));
            for d in items {
                if let Some((a, b)) = map.range(d.range.start, d.range.end) {
                    // An empty range still marks the char it sits on.
                    place(&blocks, (a, b.max(a + 1)), &mut out, |_| {
                        diagnostic_style(d.severity)
                    });
                }
            }
        }
    }
    out
}

struct BlockSpan<'a> {
    segment_idx: usize,
    /// Char offset of the block's raw text in the document source.
    start: usize,
    raw: &'a Rope,
}

fn block_spans(doc: &Document) -> Vec<BlockSpan<'_>> {
    doc.segments()
        .iter()
        .enumerate()
        .filter_map(|(segment_idx, seg)| match seg {
            Segment::Block(b) => Some(BlockSpan {
                segment_idx,
                start: doc.source_offset_for(segment_idx, 0),
                raw: &b.raw,
            }),
            Segment::Prose(_) => None,
        })
        .collect()
}

/// Mark the source chars `a..b` with the style `style_of` gives their
/// text, split per raw line of the block holding `a`. Ranges outside
/// every block (prose) mark nothing.
fn place(
    blocks: &[BlockSpan<'_>],
    (a, b): (usize, usize),
    out: &mut DocMarks,
    style_of: impl Fn(&str) -> Style,
) {
    let Some(block) = blocks
        .iter()
        .find(|s| s.start <= a && a < s.start + s.raw.len_chars())
    else {
        return;
    };
    let len = block.raw.len_chars();
    let (from, to) = (a - block.start, (b - block.start).min(len));
    let style = style_of(&block.raw.slice(from..to).to_string());
    let (first, last) = (block.raw.char_to_line(from), block.raw.char_to_line(to));
    for line in first..=last {
        let line_start = block.raw.line_to_char(line);
        let line_len = line_text(block.raw, line).chars().count();
        let s = if line == first { from - line_start } else { 0 };
        let e = if line == last {
            (to - line_start).min(line_len)
        } else {
            line_len
        };
        if e > s {
            out.entry(block.segment_idx)
                .or_default()
                .push(line, s, e, style);
        }
    }
}

/// Maps char ranges of an older text onto the current one.
struct Remap<'a> {
    old: &'a LineIndex,
    /// Chars both texts start with.
    prefix: usize,
    /// Where, in the old text, the chars both texts end with begin.
    old_tail: usize,
    /// Current length minus old length.
    shift: isize,
}

impl<'a> Remap<'a> {
    fn new(old: &'a LineIndex, current: &str) -> Self {
        let before = old.text();
        let old_len = before.chars().count();
        if before == current {
            return Self {
                old,
                prefix: old_len,
                old_tail: old_len,
                shift: 0,
            };
        }
        let new_len = current.chars().count();
        let prefix = before
            .chars()
            .zip(current.chars())
            .take_while(|(x, y)| x == y)
            .count();
        let suffix = before
            .chars()
            .rev()
            .zip(current.chars().rev())
            .take(old_len.min(new_len) - prefix)
            .take_while(|(x, y)| x == y)
            .count();
        Self {
            old,
            prefix,
            old_tail: old_len - suffix,
            shift: new_len as isize - old_len as isize,
        }
    }

    /// The current char range of the old range `start..end`, when that
    /// text is unchanged.
    fn range(&self, start: Position, end: Position) -> Option<(usize, usize)> {
        let (a, b) = (self.old.offset_of(start), self.old.offset_of(end));
        let moved = |n: usize| n.checked_add_signed(self.shift);
        if b <= self.prefix {
            Some((a, b))
        } else if a >= self.old_tail {
            Some((moved(a)?, moved(b)?))
        } else {
            None
        }
    }
}

#[cfg(test)]
#[path = "source_tests.rs"]
mod tests;
