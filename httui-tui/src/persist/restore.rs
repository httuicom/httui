//! [`VaultSession`] → App state. Best-effort throughout: a file that
//! vanished leaves an empty pane, a block that moved drops to "no
//! selection", a cursor past the end of an edited file is clamped.
//!
//! Sessions written before the single tab bar kept a strip of block
//! tabs per pane (a leaf with several `slots`). The active slot stays
//! in its pane; every other one opens as a tab of its own, right after
//! the tab it came from, so none of them is lost.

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
    let wanted = (snap.active_tab as usize).min(snap.tabs.len().saturating_sub(1));
    let mut tabs: Vec<TabState> = Vec::new();
    let mut active = 0;
    for (i, t) in snap.tabs.iter().enumerate() {
        if i == wanted {
            active = tabs.len();
        }
        let (tab, split_off) = restore_tab(t, &ctx);
        tabs.extend(tab);
        tabs.extend(split_off);
    }
    // Nothing survived (every file gone) → keep the initial document
    // `App::new` already opened.
    if !tabs.is_empty() {
        let active = active.min(tabs.len() - 1);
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

/// The tab, `None` when no leaf has anything left to show, plus a tab
/// for each extra slot of an old-format leaf (see the module docs).
fn restore_tab(snap: &TabSnapshot, ctx: &Ctx) -> (Option<TabState>, Vec<TabState>) {
    let mut split_off = Vec::new();
    let root = restore_pane(&snap.root, ctx, &mut split_off);
    let split_off = split_off
        .into_iter()
        .filter(shows_something)
        .map(TabState::new)
        .collect();
    if !root.leaf_panes().into_iter().any(shows_something) {
        return (None, split_off);
    }
    let focused = sanitize_focus(&root, &snap.focused);
    let mut tab = TabState::new(Pane::empty());
    tab.root = root;
    tab.focused = focused;
    (Some(tab), split_off)
}

fn shows_something(pane: &Pane) -> bool {
    pane.document.is_some() || pane.block_selected.is_some()
}

fn restore_pane(snap: &PaneSnapshot, ctx: &Ctx, split_off: &mut Vec<Pane>) -> PaneNode {
    match snap {
        PaneSnapshot::Leaf(leaf) => PaneNode::Leaf(restore_leaf(leaf, ctx, split_off)),
        PaneSnapshot::Split(split) => PaneNode::Split {
            direction: if split.direction == SPLIT_HORIZONTAL {
                SplitDir::Horizontal
            } else {
                SplitDir::Vertical
            },
            ratio: split.ratio.clamp(0.1, 0.9),
            first: Box::new(restore_pane(&split.first, ctx, split_off)),
            second: Box::new(restore_pane(&split.second, ctx, split_off)),
        },
    }
}

/// The leaf's pane from its active slot. Other slots only exist in old
/// sessions, where they were BLOCKS tabs: each becomes a BLOCKS pane
/// pushed onto `split_off`.
fn restore_leaf(leaf: &LeafSnapshot, ctx: &Ctx, split_off: &mut Vec<Pane>) -> Pane {
    let mut pane = Pane::empty();
    pane.view = match leaf.view.as_deref() {
        Some(name) => parse_view(Some(name)),
        None => ctx.fallback_view,
    };
    let Some(last) = leaf.slots.len().checked_sub(1) else {
        return pane;
    };
    let active = (leaf.active_slot as usize).min(last);
    for (i, slot) in leaf.slots.iter().enumerate() {
        if i == active {
            restore_slot(&mut pane, slot, ctx);
        } else {
            let mut extra = Pane::empty();
            extra.view = AppView::Blocks;
            restore_slot(&mut extra, slot, ctx);
            split_off.push(extra);
        }
    }
    pane
}

fn restore_slot(pane: &mut Pane, snap: &SlotSnapshot, ctx: &Ctx) {
    if let Some(rel) = snap.file.as_deref() {
        let path = PathBuf::from(rel);
        if let Ok(mut doc) =
            crate::document_loader::load_and_hydrate(ctx.vault, &path, ctx.pool, ctx.env_store)
        {
            if let Some(c) = snap.cursor.and_then(|c| clamp_cursor(&doc, c)) {
                doc.set_cursor(c);
                pane.viewport_top = snap.viewport_top;
            }
            pane.document = Some(doc);
            pane.document_path = Some(path);
        }
    }
    pane.block_selected = ctx
        .index
        .and_then(|idx| block_ref_from_selection(snap.block.as_ref(), idx));
    pane.block_region = snap.region as usize;
    pane.block_row = snap.row as usize;
    pane.block_col = snap.col as usize;
    // Request-card tab memory isn't persisted: derive it from the
    // region the same way `Pane::note_req_tab` does.
    pane.block_req_tab = crate::pane::req_tab_for_region(pane.block_region).unwrap_or(0);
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
