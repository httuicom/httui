//! App state → [`VaultSession`].

use httui_core::vault_config::{BlockKey, BlockSelection, SidebarPos};

use super::schema::{
    BlocksSidebarSnapshot, CursorKind, CursorSnapshot, LeafSnapshot, PaneSnapshot, SlotSnapshot,
    SplitSnapshot, TabSnapshot, VaultSession,
};
use super::{SPLIT_HORIZONTAL, SPLIT_VERTICAL, VIEW_BLOCKS, VIEW_DOC};
use crate::app::{App, AppView, BlockIndex, BlockRef, BlocksWorkspace};
use crate::buffer::{Cursor, Document};
use crate::pane::{Pane, PaneNode, SplitDir};

fn view_name(view: AppView) -> &'static str {
    match view {
        AppView::Doc => VIEW_DOC,
        AppView::Blocks => VIEW_BLOCKS,
    }
}

pub fn capture(app: &App) -> VaultSession {
    let last_view = view_name(app.view()).to_string();
    let mut tree_expanded: Vec<String> = app.tree.expanded.iter().cloned().collect();
    tree_expanded.sort();
    let index = app.blocks_workspace.as_ref().map(|ws| &ws.index);
    VaultSession {
        last_view,
        sidebar_open: app.tree.visible,
        tree_expanded,
        blocks: app.blocks_workspace.as_ref().map(capture_blocks_sidebar),
        tabs: app
            .tabs
            .tabs
            .iter()
            .map(|t| TabSnapshot {
                root: capture_pane(&t.root, index),
                focused: t.focused.clone(),
            })
            .collect(),
        active_tab: app.tabs.active as u32,
    }
}

fn capture_blocks_sidebar(ws: &BlocksWorkspace) -> BlocksSidebarSnapshot {
    let mut expanded_files: Vec<String> = ws
        .expanded
        .iter()
        .filter_map(|&fi| ws.index.files.get(fi))
        .map(|f| f.display.clone())
        .collect();
    expanded_files.sort();
    BlocksSidebarSnapshot {
        expanded_files,
        cursor: sidebar_pos_for_cursor(ws),
    }
}

fn sidebar_pos_for_cursor(ws: &BlocksWorkspace) -> Option<SidebarPos> {
    let row = ws.current_row()?;
    let file = ws.index.files.get(row.file_idx)?;
    let block = row.block_idx.and_then(|bi| {
        file.blocks.get(bi).map(|b| BlockKey {
            alias: b.alias.clone(),
            line_start: b.line_start as u32,
        })
    });
    Some(SidebarPos {
        file: file.display.clone(),
        block,
    })
}

fn capture_pane(node: &PaneNode, index: Option<&BlockIndex>) -> PaneSnapshot {
    match node {
        PaneNode::Leaf(pane) => PaneSnapshot::Leaf(capture_leaf(pane, index)),
        PaneNode::Split {
            direction,
            ratio,
            first,
            second,
        } => PaneSnapshot::Split(SplitSnapshot {
            direction: match direction {
                SplitDir::Vertical => SPLIT_VERTICAL.into(),
                SplitDir::Horizontal => SPLIT_HORIZONTAL.into(),
            },
            ratio: *ratio,
            first: Box::new(capture_pane(first, index)),
            second: Box::new(capture_pane(second, index)),
        }),
    }
}

/// The pane's direct fields mirror the ACTIVE slot; inactive slots
/// live in `pane.block_tabs[i]`.
fn capture_leaf(pane: &Pane, index: Option<&BlockIndex>) -> LeafSnapshot {
    let slots = (0..pane.tab_count())
        .map(|i| match pane.inactive_tab(i) {
            None => slot(
                pane.document_path.as_deref(),
                pane.document.as_ref(),
                pane.viewport_top,
                pane.block_selected,
                (pane.block_region, pane.block_row, pane.block_col),
                index,
            ),
            Some(t) => slot(
                t.document_path.as_deref(),
                t.document.as_ref(),
                t.viewport_top,
                t.block_selected,
                (t.block_region, t.block_row, t.block_col),
                index,
            ),
        })
        .collect();
    LeafSnapshot {
        slots,
        active_slot: pane.block_tab_active as u32,
        view: Some(view_name(pane.view).to_string()),
    }
}

fn slot(
    path: Option<&std::path::Path>,
    doc: Option<&Document>,
    viewport_top: u16,
    selected: Option<BlockRef>,
    (region, row, col): (usize, usize, usize),
    index: Option<&BlockIndex>,
) -> SlotSnapshot {
    SlotSnapshot {
        file: path.map(|p| p.to_string_lossy().into_owned()),
        cursor: doc.map(|d| cursor_snapshot(d.cursor())),
        viewport_top,
        block: index.and_then(|idx| block_selection(selected, idx)),
        region: region as u32,
        row: row as u32,
        col: col as u32,
    }
}

pub(crate) fn cursor_snapshot(c: Cursor) -> CursorSnapshot {
    let (kind, segment, pos) = match c {
        Cursor::InProse {
            segment_idx,
            offset,
        } => (CursorKind::Prose, segment_idx, offset),
        Cursor::InBlock {
            segment_idx,
            offset,
        } => (CursorKind::Block, segment_idx, offset),
        Cursor::InBlockResult { segment_idx, row } => (CursorKind::Result, segment_idx, row),
    };
    CursorSnapshot {
        kind,
        segment: segment as u32,
        pos: pos as u32,
    }
}

fn block_selection(selected: Option<BlockRef>, index: &BlockIndex) -> Option<BlockSelection> {
    let sel = selected?;
    let file = index.files.get(sel.file_idx)?;
    let block = file.blocks.get(sel.block_idx)?;
    Some(BlockSelection {
        file: file.display.clone(),
        key: BlockKey {
            alias: block.alias.clone(),
            line_start: block.line_start as u32,
        },
    })
}
