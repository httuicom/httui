//! [`VaultSession`] → App state. Best-effort throughout: a file that
//! vanished leaves an empty pane, a block that moved drops to "no
//! selection", a cursor past the end of an edited file is clamped.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use httui_core::vault_config::{BlockKey, BlockSelection, EnvironmentsStore, SidebarPos};
use sqlx::sqlite::SqlitePool;

use super::schema::{
    CursorKind, CursorSnapshot, LeafSnapshot, PaneSnapshot, SlotSnapshot, TabSnapshot, VaultSession,
};
use super::{SPLIT_HORIZONTAL, VIEW_BLOCKS};
use crate::app::{App, AppView, BlockIndex, BlockMeta, BlockRef, BlocksWorkspace};
use crate::buffer::{Cursor, Document, Segment};
use crate::pane::{Pane, PaneNode, SplitDir, TabState};
use crate::pane_tabs::BlockTab;

struct Ctx<'a> {
    vault: &'a Path,
    /// View for panes saved without their own.
    fallback_view: AppView,
    index: Option<&'a BlockIndex>,
    pool: &'a SqlitePool,
    env_store: &'a Arc<EnvironmentsStore>,
}

pub fn restore(app: &mut App, snap: &VaultSession) {
    let fallback_view = parse_view(Some(snap.last_view.as_str()));
    let vault = app.vault_path.clone();
    app.tree.visible = snap.sidebar_open;

    // The block index resolves BLOCKS selections; it is needed even for
    // DOC panes so their selections survive the next toggle.
    let any_blocks =
        fallback_view == AppView::Blocks || snap.tabs.iter().any(|t| pane_has_blocks_view(&t.root));
    let index =
        (any_blocks || snap.blocks.is_some() || snap.tabs.iter().any(|t| pane_has_block(&t.root)))
            .then(|| BlockIndex::build(&vault));

    if let Some(index) = index.as_ref() {
        let mut ws = BlocksWorkspace::new(index.clone());
        if let Some(sidebar) = snap.blocks.as_ref() {
            ws.expanded = sidebar
                .expanded_files
                .iter()
                .filter_map(|disp| ws.index.files.iter().position(|f| &f.display == disp))
                .collect();
            if let Some(idx) = sidebar
                .cursor
                .as_ref()
                .and_then(|p| sidebar_cursor_index(&ws, p))
            {
                ws.cursor = idx;
            }
        }
        app.blocks_workspace = Some(ws);
    }

    let pool = app.pool_manager.app_pool().clone();
    let env_store = app.environments_store.clone();
    let ctx = Ctx {
        vault: &vault,
        fallback_view,
        index: index.as_ref(),
        pool: &pool,
        env_store: &env_store,
    };
    let tabs: Vec<TabState> = snap
        .tabs
        .iter()
        .filter_map(|t| restore_tab(t, &ctx))
        .collect();
    // Nothing survived (every file gone) → keep the initial document
    // `App::new` already opened.
    if !tabs.is_empty() {
        let active = (snap.active_tab as usize).min(tabs.len() - 1);
        app.tabs.tabs = tabs;
        app.tabs.active = active;
        let focused_block = app.tabs.tabs[active].active_leaf().block_selected;
        if let (Some(ws), Some(target)) = (app.blocks_workspace.as_mut(), focused_block) {
            ws.selected = Some(target);
        }
    }

    app.tree.expanded = snap.tree_expanded.iter().cloned().collect();
    app.tree.block_index = None;
    app.sync_sidebar_mode();
    app.tree.refresh(&vault);
}

fn parse_view(name: Option<&str>) -> AppView {
    if name == Some(VIEW_BLOCKS) {
        AppView::Blocks
    } else {
        AppView::Doc
    }
}

fn pane_has_blocks_view(node: &PaneSnapshot) -> bool {
    match node {
        PaneSnapshot::Leaf(leaf) => leaf.view.as_deref() == Some(VIEW_BLOCKS),
        PaneSnapshot::Split(s) => pane_has_blocks_view(&s.first) || pane_has_blocks_view(&s.second),
    }
}

fn pane_has_block(node: &PaneSnapshot) -> bool {
    match node {
        PaneSnapshot::Leaf(leaf) => leaf.slots.iter().any(|s| s.block.is_some()),
        PaneSnapshot::Split(s) => pane_has_block(&s.first) || pane_has_block(&s.second),
    }
}

/// `None` when no leaf of the tab has anything left to show.
fn restore_tab(snap: &TabSnapshot, ctx: &Ctx) -> Option<TabState> {
    let root = restore_pane(&snap.root, ctx);
    if root
        .leaf_panes()
        .iter()
        .all(|p| p.document.is_none() && p.block_selected.is_none() && p.tab_count() <= 1)
    {
        return None;
    }
    let focused = sanitize_focus(&root, &snap.focused);
    let mut tab = TabState::new(Pane::empty());
    tab.root = root;
    tab.focused = focused;
    Some(tab)
}

fn restore_pane(snap: &PaneSnapshot, ctx: &Ctx) -> PaneNode {
    match snap {
        PaneSnapshot::Leaf(leaf) => PaneNode::Leaf(restore_leaf(leaf, ctx)),
        PaneSnapshot::Split(split) => PaneNode::Split {
            direction: if split.direction == SPLIT_HORIZONTAL {
                SplitDir::Horizontal
            } else {
                SplitDir::Vertical
            },
            ratio: split.ratio.clamp(0.1, 0.9),
            first: Box::new(restore_pane(&split.first, ctx)),
            second: Box::new(restore_pane(&split.second, ctx)),
        },
    }
}

fn restore_leaf(leaf: &LeafSnapshot, ctx: &Ctx) -> Pane {
    let mut pane = Pane::empty();
    pane.view = match leaf.view.as_deref() {
        Some(name) => parse_view(Some(name)),
        None => ctx.fallback_view,
    };
    if leaf.slots.is_empty() {
        return pane;
    }
    pane.block_tabs = leaf.slots.iter().map(|s| restore_slot(s, ctx)).collect();
    let active = (leaf.active_slot as usize).min(pane.block_tabs.len() - 1);
    pane.block_tab_active = active;
    // The mirror fields ARE the active slot; its strip entry stays an
    // empty placeholder (see `pane_tabs`).
    let t = std::mem::replace(&mut pane.block_tabs[active], BlockTab::empty());
    pane.document = t.document;
    pane.document_path = t.document_path;
    pane.viewport_top = t.viewport_top;
    pane.block_selected = t.block_selected;
    pane.block_region = t.block_region;
    pane.block_row = t.block_row;
    pane.block_col = t.block_col;
    pane.block_req_tab = t.block_req_tab;
    pane
}

fn restore_slot(snap: &SlotSnapshot, ctx: &Ctx) -> BlockTab {
    let mut tab = BlockTab::empty();
    if let Some(rel) = snap.file.as_deref() {
        let path = PathBuf::from(rel);
        if let Ok(mut doc) =
            crate::document_loader::load_and_hydrate(ctx.vault, &path, ctx.pool, ctx.env_store)
        {
            if let Some(c) = snap.cursor.and_then(|c| clamp_cursor(&doc, c)) {
                doc.set_cursor(c);
                tab.viewport_top = snap.viewport_top;
            }
            tab.document = Some(doc);
            tab.document_path = Some(path);
        }
    }
    tab.block_selected = ctx
        .index
        .and_then(|idx| block_ref_from_selection(snap.block.as_ref(), idx));
    tab.block_region = snap.region as usize;
    tab.block_row = snap.row as usize;
    tab.block_col = snap.col as usize;
    // Request-card tab memory isn't persisted: derive it from the
    // region the same way `Pane::note_req_tab` does.
    tab.block_req_tab = crate::pane::req_tab_for_region(tab.block_region).unwrap_or(0);
    tab
}

/// Map a saved cursor onto the reloaded document, or `None` when the
/// segment it pointed at no longer exists / changed kind. A result-row
/// cursor comes back on the block itself: result rows are rebuilt from
/// the cache and may not exist anymore.
pub(crate) fn clamp_cursor(doc: &Document, snap: CursorSnapshot) -> Option<Cursor> {
    let segment_idx = snap.segment as usize;
    let pos = snap.pos as usize;
    match (doc.segments().get(segment_idx)?, snap.kind) {
        (Segment::Prose(rope), CursorKind::Prose) => Some(Cursor::InProse {
            segment_idx,
            offset: pos.min(rope.len_chars()),
        }),
        (Segment::Block(block), CursorKind::Block) => Some(Cursor::InBlock {
            segment_idx,
            offset: pos.min(block.raw.len_chars()),
        }),
        (Segment::Block(_), CursorKind::Result) => Some(Cursor::InBlock {
            segment_idx,
            offset: 0,
        }),
        _ => None,
    }
}

fn block_ref_from_selection(sel: Option<&BlockSelection>, index: &BlockIndex) -> Option<BlockRef> {
    let sel = sel?;
    let file_idx = index.files.iter().position(|f| f.display == sel.file)?;
    let block_idx = index.files[file_idx]
        .blocks
        .iter()
        .position(|b| block_matches(b, &sel.key))?;
    Some(BlockRef {
        file_idx,
        block_idx,
    })
}

fn sidebar_cursor_index(ws: &BlocksWorkspace, pos: &SidebarPos) -> Option<usize> {
    let fi = ws.index.files.iter().position(|f| f.display == pos.file)?;
    ws.rows()
        .iter()
        .position(|r| match (&pos.block, r.block_idx) {
            (None, None) => r.file_idx == fi,
            (Some(key), Some(bi)) => {
                r.file_idx == fi
                    && ws.index.files[fi]
                        .blocks
                        .get(bi)
                        .is_some_and(|m| block_matches(m, key))
            }
            _ => false,
        })
}

/// Alias wins when both sides carry one (survives line shifts);
/// otherwise fall back to the fence's line.
pub(super) fn block_matches(meta: &BlockMeta, key: &BlockKey) -> bool {
    match (meta.alias.as_ref(), key.alias.as_ref()) {
        (Some(a), Some(b)) => a == b,
        _ => meta.line_start as u32 == key.line_start,
    }
}

/// Walk `focused` as far as the restored tree allows, then descend to
/// the leftmost leaf — `active_leaf()` requires focus to land on a leaf.
pub(super) fn sanitize_focus(root: &PaneNode, focused: &[u8]) -> Vec<u8> {
    let mut prefix: Vec<u8> = Vec::new();
    let mut node = root;
    for &step in focused {
        match node {
            PaneNode::Leaf(_) => break,
            PaneNode::Split { first, second, .. } => {
                let go_first = step == 0;
                prefix.push(if go_first { 0 } else { 1 });
                node = if go_first { first } else { second };
            }
        }
    }
    loop {
        match node {
            PaneNode::Leaf(_) => return prefix,
            PaneNode::Split { first, .. } => {
                prefix.push(0);
                node = first;
            }
        }
    }
}
