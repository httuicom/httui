//! Creating a block from the BLOCKS sidebar: `n` asks for the type (the
//! block-template picker), the block lands right after the block under
//! the cursor or at the end of the file, and opens in the pane.

use super::*;
use crate::app::{BlockInsertTarget, BlockTemplate};

/// `n` on a file or block row: open the picker aimed at that file.
pub(crate) fn tree_open_template_picker(app: &mut App) {
    let Some(target) = insert_target(app) else {
        return;
    };
    app.modal = Some(Modal::BlockTemplatePicker(
        crate::app::BlockTemplatePickerState {
            selected: 0,
            target: Some(target),
        },
    ));
    app.vim.mode = Mode::Modal;
}

fn insert_target(app: &App) -> Option<BlockInsertTarget> {
    let node = app.tree.current()?;
    if let Some(meta) = node.block.as_ref() {
        let file = app
            .blocks_workspace
            .as_ref()?
            .index
            .files
            .get(meta.file_idx)?;
        let block = file.blocks.get(meta.block_idx)?;
        return Some(BlockInsertTarget {
            rel_path: file.path.to_string_lossy().into_owned(),
            after_block: Some(block.line_start),
        });
    }
    (!node.is_dir && node.path.ends_with(".md")).then(|| BlockInsertTarget {
        rel_path: node.path.clone(),
        after_block: None,
    })
}

/// Write the picked template into the target file with an alias no other
/// block there uses, then open the new block in the pane.
pub(crate) fn insert_template_from_tree(
    app: &mut App,
    target: &BlockInsertTarget,
    tpl: BlockTemplate,
) {
    let vault = app.vault_path.to_string_lossy().to_string();
    let Ok(text) = httui_core::fs::read_note(&vault, &target.rel_path) else {
        app.set_status(StatusKind::Error, "could not read file");
        return;
    };
    let parsed = httui_core::blocks::parse_blocks(&text);
    let block_text = tpl.text_with_unique_alias(parsed.iter().filter_map(|p| p.alias.as_deref()));
    let after_line = target.after_block.and_then(|start| {
        parsed
            .iter()
            .find(|p| p.line_start == start)
            .map(|p| p.line_end)
    });
    let updated = splice(&text, after_line, &block_text);
    if let Err(e) = httui_core::fs::write_note(&vault, &target.rel_path, &updated) {
        app.set_status(StatusKind::Error, format!("write failed: {e}"));
        return;
    }
    let alias = httui_core::blocks::parse_blocks(&block_text)
        .first()
        .and_then(|p| p.alias.clone())
        .unwrap_or_default();
    app.tree.expanded.insert(target.rel_path.clone());
    refresh_blocks_index_and_tree(app);
    open_in_pane(app, &target.rel_path, &alias);
    app.set_status(
        StatusKind::Info,
        format!("new {} block: {alias}", tpl.label),
    );
}

/// `block` inserted after line `after_line` (the closing fence of the
/// block above) or appended, with one blank line on each side.
fn splice(text: &str, after_line: Option<usize>, block: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let at = after_line.map_or(lines.len(), |l| (l + 1).min(lines.len()));
    let mut out: Vec<&str> = lines[..at].to_vec();
    if out.last().is_some_and(|l| !l.trim().is_empty()) {
        out.push("");
    }
    out.push(block.trim_end_matches('\n'));
    let rest = &lines[at..];
    if rest.first().is_some_and(|l| !l.trim().is_empty()) {
        out.push("");
    }
    out.extend_from_slice(rest);
    let mut joined = out.join("\n");
    joined.push('\n');
    joined
}

/// Point the sidebar at the new block and open it like `Enter` would.
fn open_in_pane(app: &mut App, rel_path: &str, alias: &str) {
    let file_idx = app.blocks_workspace.as_ref().and_then(|ws| {
        ws.index
            .files
            .iter()
            .position(|f| f.path.to_string_lossy() == rel_path)
    });
    let row = app.tree.entries.iter().position(|n| {
        n.block
            .as_ref()
            .is_some_and(|m| Some(m.file_idx) == file_idx && m.label == alias)
    });
    if let Some(row) = row {
        app.tree.selected = row;
        crate::input::apply::tree_nav::apply_tree_nav(app, Action::TreeActivate, false);
    }
}

#[cfg(test)]
mod tests {
    use super::splice;

    const BLOCK: &str = "```shell alias=cmd1 cwd=.\necho hello\n```\n";

    #[test]
    fn appends_with_a_blank_line_before() {
        assert_eq!(
            splice("# t\nprose", None, BLOCK),
            "# t\nprose\n\n```shell alias=cmd1 cwd=.\necho hello\n```\n"
        );
        assert_eq!(
            splice("# t\n\n", None, BLOCK),
            "# t\n\n```shell alias=cmd1 cwd=.\necho hello\n```\n"
        );
        assert_eq!(splice("", None, BLOCK), BLOCK);
    }

    #[test]
    fn inserts_after_the_closing_fence_of_the_block_above() {
        let text = "```http alias=a\nGET /a\n```\nafter\n";
        assert_eq!(
            splice(text, Some(2), BLOCK),
            "```http alias=a\nGET /a\n```\n\n```shell alias=cmd1 cwd=.\necho hello\n```\n\nafter\n"
        );
        let spaced = "```http alias=a\nGET /a\n```\n\nafter\n";
        assert_eq!(
            splice(spaced, Some(2), BLOCK),
            "```http alias=a\nGET /a\n```\n\n```shell alias=cmd1 cwd=.\necho hello\n```\n\nafter\n"
        );
    }
}
