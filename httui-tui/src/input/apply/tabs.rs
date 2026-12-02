//! The tab bar's commands, one set for notes and blocks alike: open a
//! block in a tab, cycle, close a pane or a tab, quit — and the
//! unsaved-drafts prompt closing and quitting stand behind.

use std::path::PathBuf;

use crate::app::{App, AppView, BlockRef, BlocksUnsavedPromptState, StatusKind, UnsavedThen};
use crate::buffer::Cursor;
use crate::input::action::Action;
use crate::input::apply::blocks_view::{
    commit_edit, discard_focused_draft, save_draft, shift_response_subtab, toggle_view, walk_panes,
    walk_panes_mut,
};
use crate::modal::Modal;
use crate::pane::TabState;
use crate::vim::mode::Mode;

const NO_WRITE: &str = "no write since last change (add ! to override)";

pub(crate) fn apply_tabs(app: &mut App, action: Action) {
    match action {
        Action::NewBlockTab => new_block_tab(app),
        Action::TabClose => {
            let outcome = close_active_tab(app, false, false);
            report(app, outcome);
        }
        Action::TabNext => cycle(app, 1),
        Action::TabPrev => cycle(app, -1),
        Action::TabGoto(n) => {
            commit_edit(app);
            app.goto_tab(n);
            app.refresh_viewport_for_cursor();
        }
        _ => unreachable!("apply_tabs: action outside the group"),
    }
}

/// `Ctrl+T`: a new tab on the empty BLOCKS state, the sidebar focused
/// on the blocks to pick from.
fn new_block_tab(app: &mut App) {
    commit_edit(app);
    app.refresh_blocks_index();
    app.tabs.open_block_tab(None);
    app.tree.visible = true;
    app.sync_sidebar_mode();
    app.vim.mode = Mode::Tree;
    app.vim.reset_pending();
}

/// `gt` / `gT`, `Ctrl+PgDn` / `Ctrl+PgUp`. On a block's result they
/// cycle its result tabs instead — the BLOCKS result band, or the DOC
/// cursor on a block.
fn cycle(app: &mut App, dir: isize) {
    if app.view() == AppView::Blocks {
        if shift_response_subtab(app, dir) {
            return;
        }
    } else if matches!(
        app.document().map(|d| d.cursor()),
        Some(Cursor::InBlock { .. } | Cursor::InBlockResult { .. })
    ) {
        app.cycle_result_tab_at_cursor(dir as i32);
        return;
    }
    commit_edit(app);
    if dir > 0 {
        app.next_tab();
    } else {
        app.prev_tab();
    }
    app.refresh_viewport_for_cursor();
}

/// Sidebar `Enter` on a block. With several panes a picker asks which
/// one shows it. Otherwise a tab already showing it comes forward, an
/// empty BLOCKS pane takes it, and a busy one leaves it to a new tab.
pub(crate) fn open_block(app: &mut App, target: BlockRef) {
    let leaves = app.active_tab().map(TabState::leaf_count).unwrap_or(1);
    if leaves > 1 {
        if let Some(ws) = app.blocks_workspace.as_mut() {
            ws.pane_picker = Some(crate::app::PanePickerIntent {
                target,
                action: crate::app::PanePickerAction::Open,
            });
        }
        return;
    }
    if let Some(idx) = app.tabs.find_block(target) {
        app.tabs.active = idx;
    } else if let Some(pane) = app.active_pane_mut().filter(|p| p.block_selected.is_none()) {
        pane.view = AppView::Blocks;
        pane.block_selected = Some(target);
        pane.block_region = 0;
    } else {
        app.tabs.open_block_tab(Some(target));
    }
    app.vim.enter_normal();
}

/// Sidebar `Ctrl+Enter` on a block: always a new tab.
pub(crate) fn open_block_in_new_tab(app: &mut App, target: BlockRef) {
    app.tabs.open_block_tab(Some(target));
    app.vim.enter_normal();
}

/// What closing did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CloseOutcome {
    /// A pane of a split went.
    Pane,
    /// The tab went; the message names it.
    Tab(String),
    /// The last tab went, so the app quits.
    Quit(String),
    /// Unsaved drafts: the prompt is up, and closes on Save / Discard.
    Asked,
    Refused(String),
}

/// `:q`, `Ctrl+W q`: close the focused pane, or the tab when it is its
/// only pane. A note with unsaved edits refuses unless `force_doc`;
/// unsaved block drafts ask first unless `force_drafts`.
pub(crate) fn close_focused(app: &mut App, force_doc: bool, force_drafts: bool) -> CloseOutcome {
    if app.active_tab().map(TabState::leaf_count).unwrap_or(0) <= 1 {
        return close_active_tab(app, force_doc, force_drafts);
    }
    commit_edit(app);
    if !force_doc && app.document().is_some_and(|d| d.is_dirty()) {
        return CloseOutcome::Refused(NO_WRITE.into());
    }
    let draft = app
        .active_pane()
        .and_then(|p| p.block_draft.as_ref())
        .map(|d| d.file_path.clone());
    if let (false, Some(path)) = (force_drafts, draft) {
        ask(app, vec![path], UnsavedThen::ClosePane);
        return CloseOutcome::Asked;
    }
    if let Some(tab) = app.active_tab_mut() {
        tab.close_focused();
    }
    app.refresh_viewport_for_cursor();
    CloseOutcome::Pane
}

/// Close the active tab with every pane in it; quit when it was the
/// last. Same guards as [`close_focused`], over the whole tab.
pub(crate) fn close_active_tab(app: &mut App, force_doc: bool, force_drafts: bool) -> CloseOutcome {
    commit_edit(app);
    let Some(tab) = app.active_tab() else {
        return CloseOutcome::Refused("no tab to close".into());
    };
    if !force_doc && crate::app::tab_has_dirty(tab) {
        return CloseOutcome::Refused(NO_WRITE.into());
    }
    let drafts = drafts_in(std::slice::from_ref(tab));
    if !force_drafts && !drafts.is_empty() {
        ask(app, drafts, UnsavedThen::CloseTab);
        return CloseOutcome::Asked;
    }
    match app.close_tab(true) {
        Ok(msg) if app.tabs.is_empty() => {
            app.should_quit = true;
            CloseOutcome::Quit(msg)
        }
        Ok(msg) => CloseOutcome::Tab(msg),
        Err(msg) => CloseOutcome::Refused(msg),
    }
}

/// Status line for a close.
pub(crate) fn report(app: &mut App, outcome: CloseOutcome) {
    match outcome {
        CloseOutcome::Pane | CloseOutcome::Asked => {}
        CloseOutcome::Tab(msg) | CloseOutcome::Quit(msg) => app.set_status(StatusKind::Info, msg),
        CloseOutcome::Refused(msg) => app.set_status(StatusKind::Error, msg),
    }
}

/// `Ctrl+C` / quit: unsaved block drafts, in any tab, ask first. Notes
/// need no question — they are written on the way out.
pub(crate) fn request_quit(app: &mut App) {
    commit_edit(app);
    let drafts = drafts_in(&app.tabs.tabs);
    if drafts.is_empty() {
        app.should_quit = true;
    } else {
        ask(app, drafts, UnsavedThen::Quit);
    }
}

fn ask(app: &mut App, dirty: Vec<PathBuf>, then: UnsavedThen) {
    app.modal = Some(Modal::BlocksUnsavedPrompt(BlocksUnsavedPromptState {
        dirty,
        then,
        ..Default::default()
    }));
}

/// Files with an unsaved block draft in `tabs`, each once.
fn drafts_in(tabs: &[TabState]) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for tab in tabs {
        walk_panes(&tab.root, &mut |pane| {
            if let Some(d) = pane.block_draft.as_ref() {
                if !out.contains(&d.file_path) {
                    out.push(d.file_path.clone());
                }
            }
        });
    }
    out
}

/// The prompt's Save: write the drafts it covers, then go on. A close
/// or a quit stops when a write failed and left a draft behind; the
/// view toggle goes on, the draft staying on its pane.
pub(crate) fn save_then(app: &mut App, then: UnsavedThen) {
    let left = match then {
        UnsavedThen::Quit => {
            let active = app.tabs.active;
            for idx in 0..app.tabs.len() {
                app.tabs.active = idx;
                save_draft(app);
            }
            app.tabs.active = active;
            !drafts_in(&app.tabs.tabs).is_empty()
        }
        _ => {
            save_draft(app);
            app.active_tab()
                .is_some_and(|t| !drafts_in(std::slice::from_ref(t)).is_empty())
        }
    };
    if left && then != UnsavedThen::ToggleView {
        return;
    }
    proceed(app, then);
}

/// The prompt's Discard: drop the drafts it covers and go on.
pub(crate) fn discard_then(app: &mut App, then: UnsavedThen) {
    match then {
        UnsavedThen::ToggleView | UnsavedThen::ClosePane => discard_focused_draft(app),
        UnsavedThen::CloseTab => {
            let idx = app.tabs.active;
            if let Some(tab) = app.tabs.tabs.get_mut(idx) {
                walk_panes_mut(&mut tab.root, &mut |pane| {
                    pane.block_draft = None;
                    pane.block_edit = None;
                });
            }
        }
        UnsavedThen::Quit => {}
    }
    proceed(app, then);
}

fn proceed(app: &mut App, then: UnsavedThen) {
    let outcome = match then {
        UnsavedThen::ToggleView => {
            toggle_view(app);
            return;
        }
        UnsavedThen::ClosePane => close_focused(app, false, true),
        UnsavedThen::CloseTab => close_active_tab(app, false, true),
        UnsavedThen::Quit => {
            app.should_quit = true;
            return;
        }
    };
    report(app, outcome);
}

#[cfg(test)]
#[path = "tabs_tests.rs"]
mod tests;
