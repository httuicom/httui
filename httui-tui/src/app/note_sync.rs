//! Panes showing the same note stay in step with the file: after any
//! pane writes it (`:w` in DOC, `Ctrl+S` on a BLOCKS card) the others
//! reload, so a DOC pane beside a BLOCKS pane never shows stale text.

use std::path::Path;

use super::{vault_relative, App, StatusKind};
use crate::pane::{Pane, PaneNode};

impl App {
    /// `rel` (vault-relative) was just written. Clean panes showing it
    /// reload from disk, keeping their cursor when it still fits; panes
    /// with unsaved edits keep them and the status bar says so. The
    /// BLOCKS index is rebuilt so cards follow moved or renamed blocks.
    pub fn note_written(&mut self, rel: &Path) {
        let vault = self.vault_path.clone();
        let Ok(disk) = httui_core::fs::read_note(&vault.to_string_lossy(), &rel.to_string_lossy())
        else {
            return;
        };
        let pool = self.pool_manager.app_pool().clone();
        let env_store = self.environments_store.clone();
        let mut kept = 0usize;
        for tab in &mut self.tabs.tabs {
            for_each_leaf(&mut tab.root, &mut |pane| {
                let same = pane
                    .document_path
                    .as_deref()
                    .is_some_and(|p| vault_relative(&vault, p) == rel);
                let Some(doc) = pane.document.as_ref().filter(|_| same) else {
                    return;
                };
                if doc.to_markdown().trim_end_matches('\n') == disk.trim_end_matches('\n') {
                    return;
                }
                if doc.is_dirty() {
                    kept += 1;
                    return;
                }
                let cursor = crate::persist::cursor_snapshot(doc.cursor());
                if let Ok(mut fresh) =
                    crate::document_loader::load_and_hydrate(&vault, rel, &pool, &env_store)
                {
                    if let Some(c) = crate::persist::clamp_cursor(&fresh, cursor) {
                        fresh.set_cursor(c);
                    }
                    pane.document = Some(fresh);
                }
            });
        }
        if self.blocks_workspace.is_some() {
            self.refresh_blocks_index();
        }
        if kept > 0 {
            self.set_status(
                StatusKind::Error,
                format!(
                    "{} changed on disk; {kept} pane(s) with unsaved edits kept theirs",
                    rel.display()
                ),
            );
        }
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
mod tests {
    use crate::app::App;
    use crate::buffer::{Cursor, Document};
    use crate::config::Config;
    use crate::pane::{Pane, PaneNode, SplitDir, TabState};
    use crate::vault::ResolvedVault;
    use httui_core::db::init_db;
    use std::path::PathBuf;
    use tempfile::TempDir;

    const OLD: &str = "# n\n\nfirst line";
    const NEW: &str = "# n\n\nfirst line\nadded on disk";

    async fn two_panes_on(rel: &str) -> (App, TempDir, TempDir) {
        let data = TempDir::new().unwrap();
        let vault = TempDir::new().unwrap();
        std::fs::write(vault.path().join(rel), OLD).unwrap();
        let pool = init_db(data.path()).await.unwrap();
        let resolved = ResolvedVault {
            vault: vault.path().to_path_buf(),
        };
        let mut app = App::new(Config::default(), resolved, pool);
        let pane = || Pane::new(Document::from_markdown(OLD).unwrap(), PathBuf::from(rel));
        let mut tab = TabState::new(pane());
        tab.root = PaneNode::Split {
            direction: SplitDir::Vertical,
            ratio: 0.5,
            first: Box::new(PaneNode::Leaf(pane())),
            second: Box::new(PaneNode::Leaf(pane())),
        };
        tab.focused = vec![0];
        app.tabs.tabs = vec![tab];
        app.tabs.active = 0;
        (app, data, vault)
    }

    fn leaves(app: &App) -> Vec<&Pane> {
        app.tabs.tabs[0].root.leaf_panes()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn clean_panes_reload_and_keep_their_cursor() {
        let (mut app, _d, vault) = two_panes_on("n.md").await;
        if let PaneNode::Split { second, .. } = &mut app.tabs.tabs[0].root {
            if let PaneNode::Leaf(p) = second.as_mut() {
                p.document.as_mut().unwrap().set_cursor(Cursor::InProse {
                    segment_idx: 0,
                    offset: 3,
                });
            }
        }
        std::fs::write(vault.path().join("n.md"), NEW).unwrap();
        app.note_written(std::path::Path::new("n.md"));
        for p in leaves(&app) {
            assert_eq!(p.document.as_ref().unwrap().to_markdown(), NEW);
        }
        let cursor = leaves(&app)[1].document.as_ref().unwrap().cursor();
        assert!(
            matches!(cursor, Cursor::InProse { offset: 3, .. }),
            "{cursor:?}"
        );
        assert!(app.status_message.is_none());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_pane_with_unsaved_edits_keeps_them_and_warns() {
        let (mut app, _d, vault) = two_panes_on("n.md").await;
        if let PaneNode::Split { first, .. } = &mut app.tabs.tabs[0].root {
            if let PaneNode::Leaf(p) = first.as_mut() {
                let doc = p.document.as_mut().unwrap();
                doc.set_cursor(Cursor::InProse {
                    segment_idx: 0,
                    offset: 0,
                });
                doc.insert_char_at_cursor('!');
            }
        }
        std::fs::write(vault.path().join("n.md"), NEW).unwrap();
        app.note_written(std::path::Path::new("n.md"));
        let docs: Vec<String> = leaves(&app)
            .iter()
            .map(|p| p.document.as_ref().unwrap().to_markdown())
            .collect();
        assert!(docs[0].starts_with('!'), "unsaved edit kept: {:?}", docs[0]);
        assert_eq!(docs[1], NEW);
        let msg = app.status_message.as_ref().expect("warning");
        assert!(msg.text.contains("unsaved"), "{}", msg.text);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_missing_file_changes_nothing() {
        let (mut app, _d, _v) = two_panes_on("n.md").await;
        app.note_written(std::path::Path::new("gone.md"));
        for p in leaves(&app) {
            assert_eq!(p.document.as_ref().unwrap().to_markdown(), OLD);
        }
    }
}
