//! Block identity across the BLOCKS index and pane documents. A
//! block is its position in the file, never its alias.

use std::path::{Path, PathBuf};

use super::{App, BlockMeta, FileBlocks};

impl FileBlocks {
    /// Position of `block` in this file. Equals the ordinal of its
    /// `Segment::Block` in a `Document` parsed from the same text —
    /// both come from `parse_blocks`, in source order.
    pub fn ordinal_of(&self, block: &BlockMeta) -> Option<usize> {
        self.blocks
            .iter()
            .position(|b| b.line_start == block.line_start)
    }
}

/// Segment index of the `ordinal`-th block in `doc`, if it is still a
/// block of `block_type` (`"db"` matches any `db-*`). Blocks are
/// identified by position, never by alias: aliases repeat (templates
/// default to `db1` / `req1`) or are missing, and matching on them
/// made every same-alias block show the first one's result.
pub fn block_segment(
    doc: &crate::buffer::Document,
    ordinal: usize,
    block_type: &str,
) -> Option<usize> {
    let (idx, seg) = doc
        .segments()
        .iter()
        .enumerate()
        .filter(|(_, s)| s.is_block())
        .nth(ordinal)?;
    match seg {
        crate::buffer::Segment::Block(b)
            if b.block_type == block_type
                || (block_type == "db" && b.block_type.starts_with("db")) =>
        {
            Some(idx)
        }
        _ => None,
    }
}

/// Segment index (in the active pane's own document) of the block the
/// pane has selected in BLOCKS view, plus its type. `None` when the
/// pane's document is a different file than the selected block's.
pub fn selected_block_segment(app: &App) -> Option<(usize, String)> {
    let pane = app.active_pane()?;
    let sel = pane.block_selected?;
    let file = app
        .blocks_workspace
        .as_ref()?
        .index
        .files
        .get(sel.file_idx)?;
    let meta = file.blocks.get(sel.block_idx)?;
    if vault_relative(&app.vault_path, pane.document_path.as_deref()?) != file.path {
        return None;
    }
    let idx = block_segment(pane.document.as_ref()?, sel.block_idx, &meta.block_type)?;
    Some((idx, meta.block_type.clone()))
}

/// Vault-relative form of a document path. Panes may hold either form
/// (DOC opens relative, older BLOCKS code stored absolute); compare and
/// key caches through this.
pub fn vault_relative(vault: &Path, path: &Path) -> PathBuf {
    path.strip_prefix(vault).unwrap_or(path).to_path_buf()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::Document;

    const MD: &str = "intro\n\n```http alias=a\nGET https://x\n```\n\nmid\n\n```db-postgres alias=a connection=c\nSELECT 1\n```\n";

    #[test]
    fn block_segment_finds_the_nth_block_and_checks_its_type() {
        let doc = Document::from_markdown(MD).unwrap();
        let http = block_segment(&doc, 0, "http").unwrap();
        let db = block_segment(&doc, 1, "db-postgres").unwrap();
        assert!(http < db);
        assert_eq!(
            block_segment(&doc, 1, "db"),
            Some(db),
            "`db` matches any db-*"
        );
        assert_eq!(block_segment(&doc, 0, "db"), None, "type mismatch");
        assert_eq!(block_segment(&doc, 2, "http"), None, "no third block");
    }

    #[test]
    fn ordinal_of_uses_the_fence_line() {
        let meta = |line_start| BlockMeta {
            alias: Some("a".into()),
            block_type: "http".into(),
            line_start,
            method: None,
        };
        let file = FileBlocks {
            path: "f.md".into(),
            display: "f.md".into(),
            blocks: vec![meta(2), meta(8)],
        };
        assert_eq!(file.ordinal_of(&meta(8)), Some(1));
        assert_eq!(file.ordinal_of(&meta(5)), None);
    }

    #[test]
    fn vault_relative_strips_only_the_vault_prefix() {
        let v = Path::new("/v");
        assert_eq!(
            vault_relative(v, Path::new("/v/a/b.md")),
            PathBuf::from("a/b.md")
        );
        assert_eq!(
            vault_relative(v, Path::new("a/b.md")),
            PathBuf::from("a/b.md")
        );
        assert_eq!(
            vault_relative(v, Path::new("/w/b.md")),
            PathBuf::from("/w/b.md")
        );
    }
}
