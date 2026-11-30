//! BLOCKS panes as LSP documents: each file a BLOCKS pane shows a block
//! of is synced as the [`BlocksDoc`] of that pane, under its own URI.

use std::collections::HashSet;
use std::path::Path;

use super::blocks_doc::{BlocksDoc, FieldEdit};
use super::uri::file_uri;
use crate::app::{App, AppView, BlockMeta, BlocksWorkspace, FileBlocks};
use crate::pane::Pane;

/// URI of the BLOCKS view of the note at `note_uri`. The fragment keeps
/// it apart from the note the DOC view syncs, while the server, which
/// looks results and environments up by path, still sees the same file.
pub fn blocks_uri(note_uri: &str) -> String {
    format!("{note_uri}#blocks")
}

/// The file and block a BLOCKS pane shows.
fn selected<'a>(ws: &'a BlocksWorkspace, pane: &Pane) -> Option<(&'a FileBlocks, &'a BlockMeta)> {
    let sel = pane.block_selected?;
    let file = ws.index.files.get(sel.file_idx)?;
    Some((file, file.blocks.get(sel.block_idx)?))
}

/// URI and document of `block`, read from disk and shown by `pane`: its
/// draft, when the draft is about this block, and its open field.
pub fn pane_doc(
    vault: &Path,
    file: &FileBlocks,
    block: &BlockMeta,
    pane: &Pane,
) -> Option<(String, BlocksDoc)> {
    let disk =
        httui_core::fs::read_note(&vault.to_string_lossy(), &file.path.to_string_lossy()).ok()?;
    let draft = pane
        .block_draft
        .as_deref()
        .filter(|d| {
            d.block_line_start == block.line_start && d.block.block_type == block.block_type
        })
        .map(|d| &d.block);
    let text = pane.block_edit.as_deref().map(|e| e.current_text());
    let edit = pane
        .block_edit
        .as_deref()
        .zip(text.as_deref())
        .map(|(e, text)| FieldEdit {
            field: &e.field,
            text,
            caret: e.cursor_offset(),
        });
    let doc = BlocksDoc::build(&disk, block.line_start, &block.block_type, draft, edit)?;
    Some((blocks_uri(&file_uri(&vault.join(&file.path))), doc))
}

/// The focused pane's document, when it's a BLOCKS pane on a block.
pub fn active_doc(app: &App) -> Option<(String, BlocksDoc)> {
    let pane = app.active_pane().filter(|p| p.view == AppView::Blocks)?;
    let (file, block) = selected(app.blocks_workspace.as_ref()?, pane)?;
    pane_doc(&app.vault_path, file, block, pane)
}

/// Every BLOCKS pane's document, focused pane first. When several panes
/// show blocks of the same file, the first one decides its text.
pub(super) fn documents(app: &App) -> Vec<(String, BlocksDoc)> {
    let Some(ws) = app.blocks_workspace.as_ref() else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    let panes = app
        .active_pane()
        .into_iter()
        .chain(app.tabs.tabs.iter().flat_map(|t| t.root.leaf_panes()))
        .filter(|p| p.view == AppView::Blocks);
    let mut out = Vec::new();
    for pane in panes {
        let Some((file, block)) = selected(ws, pane) else {
            continue;
        };
        let uri = blocks_uri(&file_uri(&app.vault_path.join(&file.path)));
        if !seen.insert(uri) {
            continue;
        }
        out.extend(pane_doc(&app.vault_path, file, block, pane));
    }
    out
}

/// What the focused BLOCKS pane points at: the caret of its open field,
/// or else the first `{{ref}}` of the field its focus sits on (that
/// field's start when it has none).
pub(super) fn cursor_offset(app: &App) -> Option<(String, usize)> {
    let (uri, doc) = active_doc(app)?;
    if let Some(caret) = doc.caret {
        return Some((uri, caret));
    }
    let field = crate::input::apply::blocks_view::field_for_focus(app)?;
    let span = doc.field(&field)?;
    let value = doc.field_text(&field)?;
    let at = value
        .find("{{")
        .map_or(0, |b| value[..b].chars().count() + 2);
    Some((uri, span.start + at))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_blocks_uri_adds_a_fragment() {
        assert_eq!(blocks_uri("file:///v/a.md"), "file:///v/a.md#blocks");
    }
}
