//! The note as a BLOCKS pane shows it, for the language server.
//!
//! A BLOCKS pane edits its block field by field (a draft plus one open
//! field buffer), so the note on disk lags behind what the pane shows
//! until the draft is saved. The server gets the note with the selected
//! block serialized from the pane instead. Where each field landed in
//! that text, and where the open field's caret is, come out of the same
//! serialization: private-use markers go around every field value (and
//! at the caret) before serializing, and are stripped after, recording
//! where they were. The serializer copies values verbatim, so a marker
//! lands exactly where its value does; a field the serializer drops (a
//! header row without a key) gets no span.

use std::ops::Range;

use httui_core::blocks::parser::ParsedBlock;

use crate::app::{BlockDraft, EditField};

/// Field `i` opens with `FIELD_MARK + 2i` and closes with the next code
/// point (Supplementary Private Use Area-A).
const FIELD_MARK: u32 = 0xF_0000;
const LAST_FIELD_MARK: u32 = 0xF_FFFD;
/// The open field's caret (Supplementary Private Use Area-B).
const CARET_MARK: char = '\u{10_0000}';

/// The field a pane has open: its text and the caret's char offset in it.
#[derive(Debug, Clone, Copy)]
pub struct FieldEdit<'a> {
    pub field: &'a EditField,
    pub text: &'a str,
    pub caret: usize,
}

/// The note with the selected block as the pane shows it, plus where
/// the pane's fields sit in it. Offsets are chars into `text`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlocksDoc {
    pub text: String,
    fields: Vec<(EditField, Span)>,
    /// The open field's caret.
    pub caret: Option<usize>,
    /// Start of the block's alias in its fence line.
    pub alias: Option<usize>,
    /// Line of the block's last line in `text`, and in the note on disk.
    block_end: (usize, usize),
}

impl BlocksDoc {
    /// `disk` with the block that starts at `line_start` (of type
    /// `block_type`) replaced by `draft`, or by its own parse without
    /// one, and `edit` applied over it. `None` when the block isn't
    /// there anymore, or its text holds one of the markers.
    pub fn build(
        disk: &str,
        line_start: usize,
        block_type: &str,
        draft: Option<&ParsedBlock>,
        edit: Option<FieldEdit<'_>>,
    ) -> Option<Self> {
        let parsed = httui_core::blocks::parse_blocks(disk)
            .into_iter()
            .find(|p| p.line_start == line_start && p.block_type == block_type)?;
        let mut plain = BlockDraft {
            file_path: Default::default(),
            block_line_start: line_start,
            block: draft.cloned().unwrap_or_else(|| parsed.clone()),
        };
        if let Some(e) = edit {
            plain.set_field(e.field, e.text.to_string());
        }
        if has_marker(&httui_core::blocks::serialize_block(&plain.block)) {
            return None;
        }
        let fields = fields_of(&plain);
        let mut marked = plain.clone();
        for (i, field) in fields.iter().enumerate() {
            let caret = edit.filter(|e| e.field == field).map(|e| e.caret);
            marked.set_field(field, mark_value(plain.field(field), i, caret));
        }
        let serialized = httui_core::blocks::serialize_block(&marked.block);
        let stripped = strip(&serialized, fields.len());

        let (start, end) = line_bytes(disk, line_start, parsed.line_end);
        let at = disk[..start].chars().count();
        let mut text = String::with_capacity(disk.len() + stripped.text.len());
        text.push_str(&disk[..start]);
        text.push_str(&stripped.text);
        text.push_str(&disk[end..]);
        let disk_end = parsed.line_end.min(disk.lines().count().saturating_sub(1));
        let block_lines = stripped.text.matches('\n').count();
        let fields = fields
            .into_iter()
            .zip(stripped.spans)
            .filter_map(|(f, span)| span.map(|s| (f, s.shifted(at, start))))
            .collect();
        let alias = plain
            .block
            .alias
            .as_deref()
            .filter(|a| !a.is_empty())
            .and_then(|_| alias_column(&stripped.text))
            .map(|col| at + col);
        Some(Self {
            text,
            fields,
            caret: stripped.caret.map(|c| at + c),
            alias,
            block_end: (line_start + block_lines, disk_end),
        })
    }

    /// Where `field`'s value sits; `None` for an empty field or one the
    /// serialization dropped.
    pub fn field(&self, field: &EditField) -> Option<Range<usize>> {
        self.span(field).map(|s| s.chars.clone())
    }

    /// `field`'s value as it appears in `text`.
    pub fn field_text(&self, field: &EditField) -> Option<&str> {
        self.span(field).map(|s| &self.text[s.bytes.clone()])
    }

    /// Every field with a span, its char range and its value.
    pub fn fields(&self) -> impl Iterator<Item = (&EditField, Range<usize>, &str)> {
        self.fields
            .iter()
            .map(|(f, s)| (f, s.chars.clone(), &self.text[s.bytes.clone()]))
    }

    fn span(&self, field: &EditField) -> Option<&Span> {
        self.fields.iter().find(|(f, _)| f == field).map(|(_, s)| s)
    }

    /// The note line on disk of line `line` of `text`: lines past the
    /// block shift by the difference between its two serializations.
    pub fn disk_line(&self, line: usize) -> usize {
        let (end, disk_end) = self.block_end;
        if line > end {
            line - end + disk_end
        } else {
            line
        }
    }
}

/// The fields a block's cards show, in card order.
fn fields_of(draft: &BlockDraft) -> Vec<EditField> {
    let kind = draft.block.block_type.as_str();
    if kind == "http" {
        let rows = |n: usize, key: fn(usize) -> EditField, value: fn(usize) -> EditField| {
            (0..n).flat_map(move |r| [key(r), value(r)])
        };
        let params = draft.kv_count(crate::app::KvList::Params);
        let headers = draft.kv_count(crate::app::KvList::Headers);
        std::iter::once(EditField::HttpUrl)
            .chain(rows(
                params,
                EditField::HttpParamKey,
                EditField::HttpParamValue,
            ))
            .chain(rows(
                headers,
                EditField::HttpHeaderKey,
                EditField::HttpHeaderValue,
            ))
            .chain(std::iter::once(EditField::HttpBody))
            .collect()
    } else if kind.starts_with("db") {
        vec![EditField::DbQuery]
    } else if kind == "shell" {
        vec![EditField::ShellCommand]
    } else {
        Vec::new()
    }
}

fn has_marker(text: &str) -> bool {
    text.chars()
        .any(|c| c == CARET_MARK || (FIELD_MARK..=LAST_FIELD_MARK).contains(&u32::from(c)))
}

/// `value` with field `i`'s markers around it and the caret mark at
/// `caret`. The closing marker goes before trailing newlines, which a
/// serializer may trim; an empty value gets no markers, so a row the
/// serializer skips for being empty stays skipped.
fn mark_value(value: &str, i: usize, caret: Option<usize>) -> String {
    let mut chars: Vec<char> = value.chars().collect();
    if let Some(c) = caret {
        chars.insert(c.min(chars.len()), CARET_MARK);
    }
    if value.is_empty() {
        return chars.into_iter().collect();
    }
    let tail = chars.iter().rev().take_while(|c| **c == '\n').count();
    let mark = |k: u32| char::from_u32(FIELD_MARK + k).unwrap_or(CARET_MARK);
    let open = mark(2 * i as u32);
    let close = mark(2 * i as u32 + 1);
    let body = chars.len() - tail;
    std::iter::once(open)
        .chain(chars[..body].iter().copied())
        .chain(std::iter::once(close))
        .chain(chars[body..].iter().copied())
        .collect()
}

/// A stretch of text, in chars and in bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Span {
    chars: Range<usize>,
    bytes: Range<usize>,
}

impl Span {
    /// This span moved `chars` chars and `bytes` bytes further.
    fn shifted(self, chars: usize, bytes: usize) -> Span {
        Span {
            chars: self.chars.start + chars..self.chars.end + chars,
            bytes: self.bytes.start + bytes..self.bytes.end + bytes,
        }
    }
}

struct Stripped {
    text: String,
    /// Per field, its span when both markers survived.
    spans: Vec<Option<Span>>,
    caret: Option<usize>,
}

fn strip(serialized: &str, fields: usize) -> Stripped {
    let mut text = String::with_capacity(serialized.len());
    let mut opens = vec![None; fields];
    let mut closes = vec![None; fields];
    let mut caret = None;
    let mut at = 0usize;
    for c in serialized.chars() {
        let code = u32::from(c);
        if c == CARET_MARK {
            caret = Some(at);
        } else if (FIELD_MARK..=LAST_FIELD_MARK).contains(&code) {
            let k = (code - FIELD_MARK) as usize;
            let side = if k % 2 == 0 { &mut opens } else { &mut closes };
            if let Some(slot) = side.get_mut(k / 2) {
                *slot = Some((at, text.len()));
            }
        } else {
            text.push(c);
            at += 1;
        }
    }
    let spans = opens
        .into_iter()
        .zip(closes)
        .map(|(o, c)| match (o, c) {
            (Some(o), Some(c)) if o.0 <= c.0 => Some(Span {
                chars: o.0..c.0,
                bytes: o.1..c.1,
            }),
            _ => None,
        })
        .collect();
    Stripped { text, spans, caret }
}

/// Byte range of lines `first..=last` of `text`, without the line break
/// that ends the last one. Lines past the end clamp to it.
fn line_bytes(text: &str, first: usize, last: usize) -> (usize, usize) {
    let mut starts = vec![0];
    starts.extend(text.match_indices('\n').map(|(i, _)| i + 1));
    let start = starts.get(first).copied().unwrap_or(text.len());
    let end = starts
        .get(last + 1)
        .map_or(text.len(), |next| next - 1)
        .max(start);
    (start, end)
}

/// Char column where the alias value starts in a serialized block's
/// fence line.
fn alias_column(block: &str) -> Option<usize> {
    const KEY: &str = " alias=";
    let fence = block.lines().next()?;
    let at = fence.find(KEY)?;
    Some(fence[..at].chars().count() + KEY.len())
}

#[cfg(test)]
#[path = "blocks_doc_tests.rs"]
mod tests;
