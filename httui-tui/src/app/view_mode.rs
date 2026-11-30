//! Per-pane DOC / BLOCKS view. Each pane carries its own view; the
//! sidebar serves whichever pane has focus — the file tree beside a
//! DOC pane, notes with their blocks beside a BLOCKS pane.

use super::{App, AppView, BlockIndex, BlockRef, BlocksWorkspace};

impl App {
    /// Rebuild the BLOCKS index from disk, creating the workspace on
    /// first use. A workspace selection that no longer resolves is
    /// dropped; a block sidebar on screen picks up the fresh index.
    pub fn refresh_blocks_index(&mut self) {
        let index = BlockIndex::build(&self.vault_path);
        match self.blocks_workspace.as_mut() {
            None => self.blocks_workspace = Some(BlocksWorkspace::new(index.clone())),
            Some(ws) => {
                ws.index = index.clone();
                let stale = ws.selected.is_some_and(|sel| {
                    ws.index
                        .files
                        .get(sel.file_idx)
                        .map_or(true, |f| sel.block_idx >= f.blocks.len())
                });
                if stale {
                    ws.selected = None;
                }
            }
        }
        if self.tree.block_index.is_some() {
            self.tree.block_index = Some(index);
            let vault = self.vault_path.clone();
            self.tree.refresh(&vault);
        }
        self.refresh_history_dots();
    }

    /// Point the sidebar at the focused pane's view. Expansion and the
    /// selected row survive the switch (clamped by `refresh`).
    pub fn sync_sidebar_mode(&mut self) {
        let want_blocks = self.view() == AppView::Blocks;
        if want_blocks == self.tree.block_index.is_some() {
            return;
        }
        self.tree.block_index = if want_blocks {
            if self.blocks_workspace.is_none() {
                self.refresh_blocks_index();
            }
            self.blocks_workspace.as_ref().map(|ws| ws.index.clone())
        } else {
            None
        };
        let vault = self.vault_path.clone();
        self.tree.refresh(&vault);
    }

    /// A BLOCKS pane paints its block's result from the note's hydrated
    /// Document. A tab opened from the sidebar, a picker or a split starts
    /// without one, so the active tab's BLOCKS panes load (and hydrate
    /// from the result cache) the selected block's note once. A pane
    /// holding unsaved edits to another note keeps them.
    pub fn hydrate_blocks_panes(&mut self) {
        let Some(ws) = self.blocks_workspace.as_ref() else {
            return;
        };
        let vault = self.vault_path.clone();
        let pool = self.pool_manager.app_pool().clone();
        let env_store = self.environments_store.clone();
        let Some(tab) = self.tabs.tabs.get_mut(self.tabs.active) else {
            return;
        };
        super::note_sync::for_each_leaf(&mut tab.root, &mut |pane| {
            if pane.view != AppView::Blocks {
                return;
            }
            let Some(file) = pane
                .block_selected
                .and_then(|sel| ws.index.files.get(sel.file_idx))
            else {
                return;
            };
            let holds_note = pane
                .document_path
                .as_deref()
                .is_some_and(|p| super::vault_relative(&vault, p) == file.path);
            let dirty_other = pane.document.as_ref().is_some_and(|d| d.is_dirty());
            if holds_note || dirty_other {
                return;
            }
            if let Ok(doc) =
                crate::document_loader::load_and_hydrate(&vault, &file.path, &pool, &env_store)
            {
                pane.document = Some(doc);
                pane.document_path = Some(file.path.clone());
            }
        });
    }

    /// Select `target` in the BLOCKS workspace and, when the block
    /// sidebar is showing, expand down to it and move its cursor there.
    pub fn reveal_block(&mut self, target: BlockRef) {
        let Some(ws) = self.blocks_workspace.as_mut() else {
            return;
        };
        ws.select(target);
        ws.expanded.insert(target.file_idx);
        let Some(file) = ws.index.files.get(target.file_idx) else {
            return;
        };
        if self.tree.block_index.is_none() {
            return;
        }
        let mut prefix = String::new();
        for seg in file.display.split('/') {
            prefix = if prefix.is_empty() {
                seg.to_string()
            } else {
                format!("{prefix}/{seg}")
            };
            self.tree.expanded.insert(prefix.clone());
        }
        let vault = self.vault_path.clone();
        self.tree.refresh(&vault);
        if let Some(row) = self.tree.entries.iter().position(|n| {
            n.block
                .as_ref()
                .is_some_and(|b| b.file_idx == target.file_idx && b.block_idx == target.block_idx)
        }) {
            self.tree.selected = row;
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::app::{App, AppView, BlockRef};
    use crate::config::Config;
    use crate::vault::ResolvedVault;
    use httui_core::db::init_db;
    use tempfile::TempDir;

    async fn app_with(files: &[(&str, &str)]) -> (App, TempDir, TempDir) {
        let data = TempDir::new().unwrap();
        let vault = TempDir::new().unwrap();
        for (rel, body) in files {
            let p = vault.path().join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, body).unwrap();
        }
        let pool = init_db(data.path()).await.unwrap();
        let resolved = ResolvedVault {
            vault: vault.path().to_path_buf(),
        };
        (App::new(Config::default(), resolved, pool), data, vault)
    }

    const NOTE: &str =
        "# n\n\n```http alias=a\nGET https://x\n```\n\n```http alias=b\nGET https://y\n```\n";

    #[tokio::test(flavor = "multi_thread")]
    async fn sidebar_follows_the_focused_pane_view() {
        let (mut app, _d, _v) = app_with(&[("dir/n.md", NOTE)]).await;
        app.sync_sidebar_mode();
        assert!(app.tree.block_index.is_none(), "DOC pane → file tree");
        app.set_view(AppView::Blocks);
        app.sync_sidebar_mode();
        assert!(app.tree.block_index.is_some(), "BLOCKS pane → block tree");
        assert!(app.blocks_workspace.is_some(), "workspace built on demand");
        app.set_view(AppView::Doc);
        app.sync_sidebar_mode();
        assert!(app.tree.block_index.is_none());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn reveal_expands_to_the_block_and_selects_it() {
        let (mut app, _d, _v) = app_with(&[("dir/n.md", NOTE)]).await;
        app.set_view(AppView::Blocks);
        app.sync_sidebar_mode();
        let target = BlockRef {
            file_idx: 0,
            block_idx: 1,
        };
        app.reveal_block(target);
        let node = app.tree.current().expect("a row is selected");
        let meta = node.block.as_ref().expect("the block row");
        assert_eq!((meta.file_idx, meta.block_idx), (0, 1));
        assert_eq!(
            app.blocks_workspace.as_ref().unwrap().selected,
            Some(target)
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn refresh_drops_a_selection_that_no_longer_exists() {
        let (mut app, _d, vault) = app_with(&[("n.md", NOTE)]).await;
        app.refresh_blocks_index();
        app.blocks_workspace.as_mut().unwrap().selected = Some(BlockRef {
            file_idx: 0,
            block_idx: 1,
        });
        app.tree.block_index = app.blocks_workspace.as_ref().map(|w| w.index.clone());
        std::fs::write(
            vault.path().join("n.md"),
            "# n\n\n```http alias=a\nGET https://x\n```\n",
        )
        .unwrap();
        app.refresh_blocks_index();
        assert_eq!(app.blocks_workspace.as_ref().unwrap().selected, None);
        assert_eq!(app.tree.block_index.as_ref().unwrap().total_blocks(), 1);
    }
}
