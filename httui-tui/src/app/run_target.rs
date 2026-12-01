//! Route an async block result back to the document that started the
//! run. Focus can move (tab, pane, BLOCKS tab) while a query is in
//! flight; writing into "the active document at the same segment
//! index" would drop the result into an unrelated block.

use std::path::{Path, PathBuf};

use super::{vault_relative, App};
use crate::buffer::Document;
use crate::pane::PaneNode;

impl App {
    /// Vault-relative path of the active pane's document — recorded on
    /// a `RunningQuery` so the result can find its way back.
    pub fn active_doc_key(&self) -> Option<PathBuf> {
        let path = self.active_pane()?.document_path.as_deref()?;
        Some(vault_relative(&self.vault_path, path))
    }

    /// Document a finished run belongs to: the active pane's when it
    /// still shows that file, otherwise any pane / BLOCKS tab holding
    /// it. `None` key keeps the legacy "active document" routing;
    /// `None` result means the file was closed — drop the result.
    pub fn run_target_document_mut(&mut self, key: Option<&Path>) -> Option<&mut Document> {
        let Some(key) = key else {
            return self.tabs.active_document_mut();
        };
        let vault = self.vault_path.clone();
        let is_target = |p: &Option<PathBuf>| {
            p.as_deref()
                .is_some_and(|p| vault_relative(&vault, p) == key)
        };
        if self
            .active_pane()
            .is_some_and(|p| is_target(&p.document_path))
        {
            return self.tabs.active_document_mut();
        }
        let active = self.tabs.active;
        let order =
            std::iter::once(active).chain((0..self.tabs.tabs.len()).filter(|&i| i != active));
        let idx = order
            .into_iter()
            .find(|&i| find_doc(&self.tabs.tabs[i].root, &is_target))?;
        find_doc_mut(&mut self.tabs.tabs[idx].root, &is_target)
    }

    /// The open buffer of note `key` (vault-relative) a run of one of its
    /// blocks reads: the focused pane's when it shows the note, else the
    /// first copy in tab order. `None` when the note isn't open.
    pub fn note_document(&self, key: &Path) -> Option<&Document> {
        let vault = &self.vault_path;
        let is_target = |p: &Option<PathBuf>| {
            p.as_deref()
                .is_some_and(|p| vault_relative(vault, p) == key)
        };
        if let Some(pane) = self.active_pane().filter(|p| is_target(&p.document_path)) {
            return pane.document.as_ref();
        }
        let active = self.tabs.active;
        std::iter::once(active)
            .chain((0..self.tabs.tabs.len()).filter(|&i| i != active))
            .filter_map(|i| self.tabs.tabs.get(i))
            .find_map(|tab| find_doc_ref(&tab.root, &is_target))
    }

    /// Visit every open copy of note `key`: panes in any tab and the
    /// documents parked in inactive BLOCKS tabs.
    pub fn for_each_note_copy(&mut self, key: &Path, mut f: impl FnMut(&mut Document)) {
        let vault = self.vault_path.clone();
        super::note_sync::for_each_copy(&mut self.tabs, &mut |copy| {
            if copy.path.is_some_and(|p| vault_relative(&vault, p) == key) {
                if let Some(doc) = copy.document.as_mut() {
                    f(doc);
                }
            }
        });
    }
}

fn find_doc_ref<'a>(
    node: &'a PaneNode,
    is_target: &impl Fn(&Option<PathBuf>) -> bool,
) -> Option<&'a Document> {
    match node {
        PaneNode::Leaf(p) => {
            if p.document.is_some() && is_target(&p.document_path) {
                return p.document.as_ref();
            }
            p.block_tabs
                .iter()
                .find(|t| t.document.is_some() && is_target(&t.document_path))
                .and_then(|t| t.document.as_ref())
        }
        PaneNode::Split { first, second, .. } => {
            find_doc_ref(first, is_target).or_else(|| find_doc_ref(second, is_target))
        }
    }
}

fn find_doc(node: &PaneNode, is_target: &impl Fn(&Option<PathBuf>) -> bool) -> bool {
    match node {
        PaneNode::Leaf(p) => {
            (p.document.is_some() && is_target(&p.document_path))
                || p.block_tabs
                    .iter()
                    .any(|t| t.document.is_some() && is_target(&t.document_path))
        }
        PaneNode::Split { first, second, .. } => {
            find_doc(first, is_target) || find_doc(second, is_target)
        }
    }
}

fn find_doc_mut<'a>(
    node: &'a mut PaneNode,
    is_target: &impl Fn(&Option<PathBuf>) -> bool,
) -> Option<&'a mut Document> {
    match node {
        PaneNode::Leaf(p) => {
            if p.document.is_some() && is_target(&p.document_path) {
                return p.document.as_mut();
            }
            p.block_tabs
                .iter_mut()
                .find(|t| t.document.is_some() && is_target(&t.document_path))
                .and_then(|t| t.document.as_mut())
        }
        PaneNode::Split { first, second, .. } => {
            if find_doc(first, is_target) {
                find_doc_mut(first, is_target)
            } else {
                find_doc_mut(second, is_target)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::pane::{Pane, SplitDir, TabState};
    use crate::vault::ResolvedVault;
    use httui_core::db::init_db;
    use tempfile::TempDir;

    async fn app() -> (App, TempDir, TempDir) {
        let data = TempDir::new().unwrap();
        let vault = TempDir::new().unwrap();
        std::fs::write(vault.path().join("a.md"), "aaa\n").unwrap();
        std::fs::write(vault.path().join("b.md"), "bbb\n").unwrap();
        let pool = init_db(data.path()).await.unwrap();
        let resolved = ResolvedVault {
            vault: vault.path().to_path_buf(),
        };
        (App::new(Config::default(), resolved, pool), data, vault)
    }

    fn pane(rel: &str) -> Pane {
        let doc = Document::from_markdown(&format!("{rel}\n")).unwrap();
        Pane::new(doc, rel.into())
    }

    fn text(doc: Option<&mut Document>) -> Option<String> {
        doc.map(|d| d.to_markdown())
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn result_follows_its_document_across_tabs_and_splits() {
        let (mut app, _d, _v) = app().await;
        app.tabs.tabs = vec![TabState::new(pane("a.md"))];
        app.tabs.tabs[0].split(SplitDir::Vertical, pane("b.md"));
        app.tabs.tabs.push(TabState::new(pane("c.md")));
        app.tabs.active = 1;
        assert_eq!(
            text(app.run_target_document_mut(Some(Path::new("c.md")))).as_deref(),
            Some("c.md\n")
        );
        assert_eq!(
            text(app.run_target_document_mut(Some(Path::new("a.md")))).as_deref(),
            Some("a.md\n")
        );
        assert_eq!(
            text(app.run_target_document_mut(Some(Path::new("b.md")))).as_deref(),
            Some("b.md\n")
        );
        assert!(app
            .run_target_document_mut(Some(Path::new("gone.md")))
            .is_none());
        // No key → the active document, as before.
        assert_eq!(
            text(app.run_target_document_mut(None)).as_deref(),
            Some("c.md\n")
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn absolute_pane_paths_match_relative_keys() {
        let (mut app, _d, v) = app().await;
        let doc = Document::from_markdown("abs\n").unwrap();
        app.tabs.tabs = vec![TabState::new(Pane::new(doc, v.path().join("a.md")))];
        assert_eq!(app.active_doc_key(), Some(PathBuf::from("a.md")));
        assert_eq!(
            text(app.run_target_document_mut(Some(Path::new("a.md")))).as_deref(),
            Some("abs\n")
        );
    }
}
