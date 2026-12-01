//! Moving a pane between a block's two views: DOC (the note) and
//! BLOCKS (the block's cards). Every switch acts on the focused pane
//! only; the sidebar follows focus (`App::sync_sidebar_mode`).

use crate::app::{
    App, AppView, BlockRef, BlocksUnsavedPromptFocus, BlocksUnsavedPromptState, StatusKind,
};
use crate::buffer::{Cursor, Segment};
use crate::modal::Modal;
use crate::pane::{Pane, SplitDir};
use crate::vim::mode::Mode;

/// `Alt+M`: flip the focused pane. Leaving BLOCKS with an unsaved
/// block edit asks to save or discard it first.
pub(super) fn request_toggle_view(app: &mut App) {
    let draft = app
        .active_pane()
        .filter(|p| p.view == AppView::Blocks)
        .and_then(|p| p.block_draft.as_ref())
        .map(|d| d.file_path.clone());
    match draft {
        Some(path) => {
            app.modal = Some(Modal::BlocksUnsavedPrompt(BlocksUnsavedPromptState {
                dirty: vec![path],
                focus: BlocksUnsavedPromptFocus::default(),
            }));
        }
        None => toggle_view(app),
    }
}

pub(super) fn toggle_view(app: &mut App) {
    match app.view() {
        AppView::Doc => enter_blocks(app),
        AppView::Blocks => exit_blocks(app),
    }
}

/// The pane shows its BLOCKS selection; focus lands on the sidebar so
/// a block can be picked.
fn enter_blocks(app: &mut App) {
    app.refresh_blocks_index();
    app.set_view(AppView::Blocks);
    app.tree.visible = true;
    app.sync_sidebar_mode();
    app.vim.mode = Mode::Tree;
    app.vim.reset_pending();
}

fn exit_blocks(app: &mut App) {
    app.set_view(AppView::Doc);
    app.sync_sidebar_mode();
    if matches!(app.vim.mode, Mode::Tree | Mode::TreePrompt) {
        app.vim.enter_normal();
    }
}

/// Drop the focused pane's unsaved block edit (the toggle prompt's
/// Discard); other panes keep theirs.
pub(super) fn discard_focused_draft(app: &mut App) {
    if let Some(pane) = app.active_pane_mut() {
        pane.block_draft = None;
        pane.block_edit = None;
    }
}

/// `go` / `Alt+O` (`split = false`) and `gO` / `Alt+V` (`split = true`):
/// show the block under focus in the other view — in this pane, or in a
/// new pane to the right.
pub(crate) fn open_other_view(app: &mut App, split: bool) {
    let result = match app.view() {
        AppView::Doc => doc_to_blocks(app, split),
        AppView::Blocks => blocks_to_doc(app, split),
    };
    match result {
        Ok(()) => {
            app.sync_sidebar_mode();
            app.vim.enter_normal();
            app.refresh_viewport_for_cursor();
        }
        Err(msg) => app.set_status(StatusKind::Error, msg),
    }
}

fn doc_to_blocks(app: &mut App, split: bool) -> Result<(), String> {
    let (path, ordinal, block_type) = cursor_block(app)?;
    // BLOCKS reads and writes the file on disk; an unsaved note would
    // show stale cards and lose edits on the next block save.
    if app
        .active_pane()
        .and_then(|p| p.document.as_ref())
        .is_some_and(|d| d.is_dirty())
    {
        return Err("save the note first (:w) — BLOCKS works on the file on disk".into());
    }
    app.refresh_blocks_index();
    let target = locate(app, &path, ordinal, &block_type)
        .ok_or_else(|| format!("block not found in {}", path.display()))?;
    let tab = app.active_tab_mut().ok_or("no pane")?;
    if split {
        let mut pane = tab.active_leaf().snapshot_clone();
        show_block(&mut pane, target);
        tab.split(SplitDir::Vertical, pane);
    } else {
        show_block(tab.active_leaf_mut(), target);
    }
    app.sync_sidebar_mode();
    app.reveal_block(target);
    Ok(())
}

fn show_block(pane: &mut Pane, target: BlockRef) {
    pane.view = AppView::Blocks;
    pane.block_selected = Some(target);
    pane.block_region = 0;
    pane.block_row = 0;
    pane.block_col = 1;
}

/// Vault-relative file, ordinal among the note's blocks, and type of
/// the block under the DOC cursor.
fn cursor_block(app: &App) -> Result<(std::path::PathBuf, usize, String), String> {
    const NOT_ON_BLOCK: &str = "place the cursor on a block";
    let pane = app.active_pane().ok_or(NOT_ON_BLOCK)?;
    let doc = pane.document.as_ref().ok_or(NOT_ON_BLOCK)?;
    let path = pane.document_path.as_deref().ok_or(NOT_ON_BLOCK)?;
    let segment_idx = match doc.cursor() {
        Cursor::InBlock { segment_idx, .. } | Cursor::InBlockResult { segment_idx, .. } => {
            segment_idx
        }
        Cursor::InProse { .. } => return Err(NOT_ON_BLOCK.into()),
    };
    let Some(Segment::Block(block)) = doc.segments().get(segment_idx) else {
        return Err(NOT_ON_BLOCK.into());
    };
    let ordinal = doc.segments()[..segment_idx]
        .iter()
        .filter(|s| s.is_block())
        .count();
    let rel = crate::app::vault_relative(&app.vault_path, path);
    Ok((rel, ordinal, block.block_type.clone()))
}

fn locate(app: &App, path: &std::path::Path, ordinal: usize, block_type: &str) -> Option<BlockRef> {
    let ws = app.blocks_workspace.as_ref()?;
    let file_idx = ws.index.files.iter().position(|f| f.path == path)?;
    let meta = ws.index.files[file_idx].blocks.get(ordinal)?;
    (meta.block_type == block_type).then_some(BlockRef {
        file_idx,
        block_idx: ordinal,
    })
}

fn blocks_to_doc(app: &mut App, split: bool) -> Result<(), String> {
    super::commit_edit(app);
    let pane = app.active_pane().ok_or("no pane")?;
    let target = pane.block_selected.ok_or("no block selected")?;
    if pane.block_draft.is_some() {
        return Err(format!(
            "save the block first{}",
            super::draft::save_key_hint(app)
        ));
    }
    let (rel, block_type) = {
        let ws = app.blocks_workspace.as_ref().ok_or("no block selected")?;
        let file = ws
            .index
            .files
            .get(target.file_idx)
            .ok_or("block not found")?;
        let meta = file.blocks.get(target.block_idx).ok_or("block not found")?;
        (file.path.clone(), meta.block_type.clone())
    };
    let same_file = pane
        .document_path
        .as_deref()
        .is_some_and(|p| crate::app::vault_relative(&app.vault_path, p) == rel);
    if !split && !same_file && pane.document.as_ref().is_some_and(|d| d.is_dirty()) {
        return Err("this pane's note has unsaved changes (:w first)".into());
    }
    if !split && same_file && pane.document.is_some() {
        let tab = app.active_tab_mut().ok_or("no pane")?;
        let pane = tab.active_leaf_mut();
        pane.view = AppView::Doc;
        if let Some(doc) = pane.document.as_mut() {
            place_cursor(doc, target.block_idx, &block_type);
        }
        return Ok(());
    }
    let mut doc = crate::document_loader::load_and_hydrate(
        &app.vault_path,
        &rel,
        app.pool_manager.app_pool(),
        &app.environments_store,
    )
    .map_err(|e| format!("can't open {}: {e}", rel.display()))?;
    place_cursor(&mut doc, target.block_idx, &block_type);
    let tab = app.active_tab_mut().ok_or("no pane")?;
    if split {
        tab.split(SplitDir::Vertical, Pane::new(doc, rel));
    } else {
        let pane = tab.active_leaf_mut();
        pane.document = Some(doc);
        pane.document_path = Some(rel);
        pane.viewport_top = 0;
        pane.view = AppView::Doc;
    }
    Ok(())
}

/// Cursor on the `ordinal`-th block when it is still there; the note's
/// top otherwise (the file changed since the index was built).
fn place_cursor(doc: &mut crate::buffer::Document, ordinal: usize, block_type: &str) {
    if let Some(segment_idx) = crate::app::block_segment(doc, ordinal, block_type) {
        doc.set_cursor(Cursor::InBlock {
            segment_idx,
            offset: 0,
        });
    }
}
