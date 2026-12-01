//! A block alias renamed in its settings carries its refs along. The
//! language server's rename names the declaration and every ref that
//! resolves to it; the declaration is left to the fence rewrite and the
//! refs are edited in the same change. Without a server the refs stay as
//! they are and the status says so.

use std::collections::BTreeMap;
use std::ops::Range;

use crate::app::App;
use crate::buffer::{Cursor, Document, Segment};
use crate::lsp::rename::{alias_offset, apply_edits, ref_edits, CharEdit};
use crate::lsp::{LineIndex, LspHost, Position};

/// What renaming an alias did to its refs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RefsRenamed {
    Updated(usize),
    /// No server answered: the refs to this (old) alias are as they were.
    NotUpdated(String),
}

impl RefsRenamed {
    /// The status chunk, when there is something to say.
    pub(crate) fn summary(&self) -> Option<String> {
        match self {
            Self::Updated(0) => None,
            Self::Updated(1) => Some("1 ref renamed".into()),
            Self::Updated(n) => Some(format!("{n} refs renamed")),
            Self::NotUpdated(old) => Some(format!("refs to `{old}` not updated")),
        }
    }
}

/// The ref edits renaming `old` to `new` in `text`, where the declaring
/// block spans chars `block` and opens with `fence`.
fn plan(
    lsp: &LspHost,
    note_uri: &str,
    text: &str,
    block: Range<usize>,
    fence: &str,
    old: &str,
    new: &str,
) -> Option<Vec<CharEdit>> {
    let at = block.start + alias_offset(fence, old)?;
    let edits = lsp.rename_alias(note_uri, text, at, new)?;
    Some(ref_edits(text, edits, &block, old))
}

/// DOC view: the refs to rename in the focused note — in blocks and in
/// prose — as char edits keyed by segment. Asked before the fence is
/// rewritten, while the note still declares `old`.
pub(super) fn doc_ref_edits(
    app: &App,
    segment_idx: usize,
    old: &str,
    new: &str,
) -> Result<Vec<(usize, CharEdit)>, RefsRenamed> {
    let not_updated = || RefsRenamed::NotUpdated(old.to_string());
    let pane = app.active_pane().ok_or_else(not_updated)?;
    let (Some(doc), Some(path)) = (pane.document.as_ref(), pane.document_path.as_deref()) else {
        return Err(not_updated());
    };
    let Some(Segment::Block(block)) = doc.segments().get(segment_idx) else {
        return Err(not_updated());
    };
    let start = doc.source_offset_for(segment_idx, 0);
    let span = start..start + block.raw.len_chars();
    let fence = block.raw.line(0).to_string();
    let uri = crate::lsp::uri_for(app, path);
    let text = doc.source_text();
    let edits = plan(&app.lsp, &uri, &text, span, &fence, old, new).ok_or_else(not_updated)?;
    Ok(edits
        .into_iter()
        .filter_map(|e| match doc.cursor_at_source_offset(e.range.start) {
            Cursor::InBlock {
                segment_idx,
                offset,
            }
            | Cursor::InProse {
                segment_idx,
                offset,
            } => Some((
                segment_idx,
                CharEdit {
                    range: offset..offset + e.range.len(),
                    new_text: e.new_text,
                },
            )),
            _ => None,
        })
        .collect())
}

/// Apply [`doc_ref_edits`]: blocks re-derive their fields so a run
/// reads the renamed refs; prose segments just take the new text.
pub(super) fn apply_doc_ref_edits(
    doc: &mut Document,
    edits: Vec<(usize, CharEdit)>,
) -> RefsRenamed {
    let mut by_segment: BTreeMap<usize, Vec<CharEdit>> = BTreeMap::new();
    for (idx, edit) in edits {
        by_segment.entry(idx).or_default().push(edit);
    }
    let mut renamed = 0;
    for (idx, edits) in by_segment {
        let count = edits.len();
        if let Some(block) = doc.block_at_mut(idx) {
            block.raw = ropey::Rope::from_str(&apply_edits(&block.raw.to_string(), edits));
            block.reparse_from_raw();
        } else if let Some(Segment::Prose(rope)) = doc.segments().get(idx) {
            let text = apply_edits(&rope.to_string(), edits);
            doc.replace_segment(idx, Segment::Prose(ropey::Rope::from_str(&text)));
        } else {
            continue;
        }
        renamed += count;
    }
    RefsRenamed::Updated(renamed)
}

/// BLOCKS save: `text`, the note on disk, with the refs to the block at
/// `target` renamed when its draft carries another alias (`new`). The
/// block itself is replaced by the caller.
pub(crate) fn rename_refs_on_disk(
    lsp: &LspHost,
    note_uri: &str,
    text: &str,
    target: &httui_core::blocks::parser::ParsedBlock,
    new: Option<&str>,
) -> (String, Option<RefsRenamed>) {
    let (Some(old), Some(new)) = (target.alias.as_deref(), new) else {
        return (text.to_string(), None);
    };
    if old == new {
        return (text.to_string(), None);
    }
    let index = LineIndex::new(text);
    let line_start = |line: usize| index.offset_of(Position::new(line as u32, 0));
    let span = line_start(target.line_start)..line_start(target.line_end + 1);
    let fence = text.lines().nth(target.line_start).unwrap_or_default();
    match plan(lsp, note_uri, text, span, fence, old, new) {
        Some(edits) => {
            let renamed = RefsRenamed::Updated(edits.len());
            (apply_edits(text, edits), Some(renamed))
        }
        None => (text.to_string(), Some(RefsRenamed::NotUpdated(old.into()))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summaries_name_the_count_or_the_missing_server() {
        assert_eq!(RefsRenamed::Updated(0).summary(), None);
        assert_eq!(
            RefsRenamed::Updated(1).summary().as_deref(),
            Some("1 ref renamed")
        );
        assert_eq!(
            RefsRenamed::Updated(3).summary().as_deref(),
            Some("3 refs renamed")
        );
        assert_eq!(
            RefsRenamed::NotUpdated("a".into()).summary().as_deref(),
            Some("refs to `a` not updated")
        );
    }

    #[test]
    fn without_a_server_disk_text_is_kept_and_the_status_says_so() {
        let text = "```http alias=a\nGET /x\n```\n\n```http alias=b\nGET /{{a.response.id}}\n```\n";
        let target = httui_core::blocks::parse_blocks(text).remove(0);
        let host = LspHost::default();
        let (out, renamed) = rename_refs_on_disk(&host, "file:///n.md", text, &target, Some("z"));
        assert_eq!(out, text);
        assert_eq!(renamed, Some(RefsRenamed::NotUpdated("a".into())));
        for new in [None, Some("a")] {
            let (out, renamed) = rename_refs_on_disk(&host, "file:///n.md", text, &target, new);
            assert_eq!((out.as_str(), renamed), (text, None));
        }
    }
}
