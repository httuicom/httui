//! Every open copy of a note stays in step with its file. A copy is a
//! pane's own document, in any tab, or one parked in a pane's inactive
//! BLOCKS tab. Three moments reconcile the copies with disk: after we
//! write the note (`:w`, `Ctrl+S` on a card), when the watcher reports
//! a change, and when a copy becomes the shown one — the last covers
//! changes whose event was coalesced or landed while nothing watched.
//!
//! Clean copies that differ from disk reload in place, cursor and
//! viewport kept. Copies with unsaved edits are never touched; when the
//! file moved on from the text they were loaded from or saved as, the
//! conflict is surfaced whenever such a copy is on screen.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::{clamp_viewport, cursor_y, vault_relative, App, StatusKind};
use crate::buffer::layout::layout_document;
use crate::buffer::{Cursor, Document};
use crate::pane::{Pane, PaneNode};

const CONFLICT_HINT: &str =
    "file changed on disk; buffer has unsaved edits — use `:e!` to discard and reload";

/// The document the focused pane shows. A change between two keys
/// means the user switched tab, pane, BLOCKS tab or file.
#[derive(Debug, PartialEq, Eq)]
pub struct ShownDoc {
    tab: usize,
    leaf: Vec<u8>,
    block_tab: usize,
    path: PathBuf,
}

/// One open copy of a note.
struct OpenCopy<'a> {
    document: &'a mut Option<Document>,
    path: Option<&'a Path>,
    viewport_top: &'a mut u16,
    viewport_height: u16,
    /// On screen: a pane's own document in the active tab.
    visible: bool,
}

/// What reconciling a note with disk did to its copies.
#[derive(Default)]
struct Reconciled {
    /// Copies with unsaved edits that differ from disk.
    kept: usize,
    /// A visible copy holds unsaved edits over a file that changed
    /// since that copy last matched it.
    conflict_visible: bool,
    reloaded: bool,
    reloaded_visible: bool,
    failed: Option<String>,
}

/// What a reload needs, taken up front so the copies can be walked
/// while `App::tabs` is mutably borrowed.
struct Loader {
    vault: PathBuf,
    pool: sqlx::SqlitePool,
    env_store: Arc<httui_core::vault_config::EnvironmentsStore>,
}

impl App {
    /// `rel` (vault-relative) was just written by this app. Clean
    /// copies showing it reload; copies with unsaved edits keep them
    /// and the status bar says so. The BLOCKS index is rebuilt so
    /// cards follow moved or renamed blocks.
    pub fn note_written(&mut self, rel: &Path) {
        let Some(done) = self.reconcile_note(rel) else {
            return;
        };
        if self.blocks_workspace.is_some() {
            self.refresh_blocks_index();
        }
        if done.kept > 0 {
            self.set_status(
                StatusKind::Error,
                format!(
                    "{} changed on disk; {} pane(s) with unsaved edits kept theirs",
                    rel.display(),
                    done.kept
                ),
            );
        }
    }

    /// The watcher saw `path` (absolute) change. Our own writes land
    /// here too and change nothing: every copy already matches disk.
    pub fn file_changed_externally(&mut self, path: &Path) {
        let rel = vault_relative(&self.vault_path, path);
        if let Some(done) = self.reconcile_note(&rel) {
            self.report(&rel, &done);
        }
    }

    /// Called after every key. Once the shown document changes, catch
    /// up with its file and surface a pending conflict.
    pub fn check_shown_document(&mut self) {
        let shown = self.shown_doc();
        if shown == self.shown_doc {
            return;
        }
        self.shown_doc = shown;
        let Some(rel) = self
            .shown_doc
            .as_ref()
            .map(|s| vault_relative(&self.vault_path, &s.path))
        else {
            return;
        };
        if let Some(done) = self.reconcile_note(&rel) {
            self.report(&rel, &done);
        }
    }

    /// `:e` / `:e!`: replace the focused pane's buffer with its file.
    /// Without `force`, unsaved edits refuse the reload.
    pub fn reload_document(&mut self, force: bool) -> Result<String, String> {
        let loader = Loader::new(self);
        let Some((pane, rel)) = self
            .active_pane_mut()
            .and_then(|p| p.document_path.clone().map(|rel| (p, rel)))
        else {
            return Err("no file name".into());
        };
        if !force && pane.document.as_ref().is_some_and(Document::is_dirty) {
            return Err("no write since last change (add ! to override)".into());
        }
        let height = pane.viewport_height;
        loader.reload(
            OpenCopy {
                document: &mut pane.document,
                path: None,
                viewport_top: &mut pane.viewport_top,
                viewport_height: height,
                visible: true,
            },
            &rel,
        )?;
        Ok(format!("\"{}\" reloaded", rel.display()))
    }

    /// Absolute path of every open copy, sorted and deduplicated: the
    /// watcher's target set.
    pub fn open_note_paths(&self) -> Vec<PathBuf> {
        let mut out = Vec::new();
        for tab in &self.tabs.tabs {
            for pane in tab.root.leaf_panes() {
                let parked = pane.block_tabs.iter().map(|t| &t.document_path);
                for rel in std::iter::once(&pane.document_path).chain(parked) {
                    out.extend(rel.as_ref().map(|r| self.vault_path.join(r)));
                }
            }
        }
        out.sort();
        out.dedup();
        out
    }

    fn shown_doc(&self) -> Option<ShownDoc> {
        let tab = self.tabs.tabs.get(self.tabs.active)?;
        let pane = tab.active_leaf();
        Some(ShownDoc {
            tab: self.tabs.active,
            leaf: tab.focused.clone(),
            block_tab: pane.block_tab_active,
            path: pane.document_path.clone()?,
        })
    }

    fn report(&mut self, rel: &Path, done: &Reconciled) {
        if done.reloaded && self.blocks_workspace.is_some() {
            self.refresh_blocks_index();
        }
        if let Some(e) = &done.failed {
            self.set_status(StatusKind::Error, format!("reload failed: {e}"));
        } else if done.conflict_visible {
            self.set_status(StatusKind::Error, CONFLICT_HINT);
        } else if done.reloaded_visible {
            self.set_status(
                StatusKind::Info,
                format!("reloaded {} from disk", rel.display()),
            );
        }
    }

    /// Bring every copy of `rel` in line with disk. `None` when the
    /// file can't be read — `notify` also fires on the unlink half of
    /// a rename, so a missing file is expected noise, not an error.
    fn reconcile_note(&mut self, rel: &Path) -> Option<Reconciled> {
        let disk =
            httui_core::fs::read_note(&self.vault_path.to_string_lossy(), &rel.to_string_lossy())
                .ok()?;
        let loader = Loader::new(self);
        let mut done = Reconciled::default();
        for_each_copy(&mut self.tabs, &mut |copy| {
            if copy
                .path
                .is_some_and(|p| vault_relative(&loader.vault, p) == rel)
            {
                reconcile_copy(copy, rel, &disk, &loader, &mut done);
            }
        });
        Some(done)
    }
}

fn reconcile_copy(
    copy: OpenCopy<'_>,
    rel: &Path,
    disk: &str,
    loader: &Loader,
    done: &mut Reconciled,
) {
    let Some(doc) = copy.document.as_mut() else {
        return;
    };
    if same_content(doc, disk) {
        doc.note_disk_text(disk);
        return;
    }
    if doc.is_dirty() {
        done.kept += 1;
        done.conflict_visible |= copy.visible && doc.disk_changed(disk);
        return;
    }
    let visible = copy.visible;
    match loader.reload(copy, rel) {
        Ok(()) => {
            done.reloaded = true;
            done.reloaded_visible |= visible;
        }
        Err(e) => done.failed = Some(e),
    }
}

/// Equal up to trailing newlines and the parser's normalization: a
/// file that doesn't round-trip byte for byte (CRLF, …) must not read
/// as changed every time it is checked.
fn same_content(doc: &Document, disk: &str) -> bool {
    let buffer = doc.to_markdown();
    let buffer = buffer.trim_end_matches('\n');
    buffer == disk.trim_end_matches('\n')
        || Document::from_markdown(disk)
            .is_ok_and(|d| d.to_markdown().trim_end_matches('\n') == buffer)
}

impl Loader {
    fn new(app: &App) -> Self {
        Self {
            vault: app.vault_path.clone(),
            pool: app.pool_manager.app_pool().clone(),
            env_store: app.environments_store.clone(),
        }
    }

    /// Swap in a fresh load of `rel` — hydrated, so cached results
    /// come back — keeping the cursor where it was (clamped when the
    /// document shrank) and the viewport, scrolled only as far as that
    /// cursor needs to stay on screen.
    fn reload(&self, copy: OpenCopy<'_>, rel: &Path) -> Result<(), String> {
        let mut fresh =
            crate::document_loader::load_and_hydrate(&self.vault, rel, &self.pool, &self.env_store)
                .map_err(|e| e.to_string())?;
        if let Some(old) = copy.document.as_ref() {
            fresh.set_cursor_clamped(match old.cursor() {
                Cursor::InBlockResult { segment_idx, .. } => Cursor::InBlock {
                    segment_idx,
                    offset: 0,
                },
                c => c,
            });
        }
        let y = cursor_y(&fresh, &layout_document(&fresh, 80));
        *copy.viewport_top = clamp_viewport(*copy.viewport_top, copy.viewport_height, y);
        *copy.document = Some(fresh);
        Ok(())
    }
}

/// Visit every open copy: each pane's own document, then the ones
/// parked in its inactive BLOCKS tabs.
fn for_each_copy(tabs: &mut super::TabBar, f: &mut impl FnMut(OpenCopy<'_>)) {
    let active = tabs.active;
    for (idx, tab) in tabs.tabs.iter_mut().enumerate() {
        for_each_leaf(&mut tab.root, &mut |pane| {
            let height = pane.viewport_height;
            f(OpenCopy {
                document: &mut pane.document,
                path: pane.document_path.as_deref(),
                viewport_top: &mut pane.viewport_top,
                viewport_height: height,
                visible: idx == active,
            });
            let shown = pane.block_tab_active;
            for (slot, parked) in pane.block_tabs.iter_mut().enumerate() {
                if slot != shown {
                    f(OpenCopy {
                        document: &mut parked.document,
                        path: parked.document_path.as_deref(),
                        viewport_top: &mut parked.viewport_top,
                        viewport_height: height,
                        visible: false,
                    });
                }
            }
        });
    }
}

pub(super) fn for_each_leaf(node: &mut PaneNode, f: &mut impl FnMut(&mut Pane)) {
    match node {
        PaneNode::Leaf(pane) => f(pane),
        PaneNode::Split { first, second, .. } => {
            for_each_leaf(first, f);
            for_each_leaf(second, f);
        }
    }
}

#[cfg(test)]
#[path = "note_sync_tests.rs"]
mod tests;
