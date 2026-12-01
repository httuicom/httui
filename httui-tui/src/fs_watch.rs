//! Filesystem watcher for the open documents. When an external
//! tool (`git checkout`, formatter, MCP `update_note`) modifies an
//! open file, we want every buffer showing it to reflect the change
//! without the user having to re-`:e`. This mirrors the desktop's
//! `ConflictBanner` flow.
//!
//! Strategy: watch each parent directory non-recursively (atomic
//! renames replace the inode, so watching the file path itself
//! drops the new inode); filter events down to the watched paths
//! at receive-time. The `notify::recommended_watcher` callback runs
//! on a background thread; we forward each relevant event as
//! `AppEvent::FileChangedExternally` so the main loop reloads on
//! its own schedule.
//!
//! "Was this our own write?" is decided in the main loop's reload
//! handler by comparing disk content with each buffer's serialized
//! markdown. If equal, ignore. If different + clean, reload. If
//! different + dirty, keep the unsaved work and flag the conflict.

use std::path::{Path, PathBuf};

use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use tokio::sync::mpsc::UnboundedSender;

use crate::event::AppEvent;

pub struct FileWatcher {
    /// `notify`'s watcher handle. Dropping it stops the background
    /// thread; `Option` so `unwatch` can drop without ownership of
    /// `self`.
    inner: Option<RecommendedWatcher>,
    /// Paths currently being watched. `watch_all(same_paths)` is a
    /// no-op when this matches — the main loop re-syncs after every
    /// key, and rebuilding the watcher would drop events in between.
    current: Vec<PathBuf>,
    sender: UnboundedSender<AppEvent>,
}

impl FileWatcher {
    pub fn new(sender: UnboundedSender<AppEvent>) -> Self {
        Self {
            inner: None,
            current: Vec::new(),
            sender,
        }
    }

    /// Start (or replace) the watch on `path`. Returns `Err` when
    /// the OS notify backend rejects the path — caller surfaces it
    /// as a status hint; the editor keeps working without reload.
    pub fn watch(&mut self, path: &Path) -> Result<(), String> {
        self.watch_all(&[path.to_path_buf()])
    }

    /// Watch exactly `paths` (expected sorted and deduplicated, so an
    /// unchanged set compares equal). An empty set stops watching.
    /// A parent the backend rejects is reported, but the others stay
    /// watched — one deleted folder must not blind every other tab.
    pub fn watch_all(&mut self, paths: &[PathBuf]) -> Result<(), String> {
        if self.current == paths {
            return Ok(());
        }
        // Drop the old watcher before constructing the new one so
        // we don't briefly hold two background threads.
        self.unwatch();
        if paths.is_empty() {
            return Ok(());
        }

        let sender = self.sender.clone();
        let targets = paths.to_vec();
        let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            if let Ok(event) = res {
                for path in changed_targets(&event, &targets) {
                    let _ = sender.send(AppEvent::FileChangedExternally { path });
                }
            }
        })
        .map_err(|e| format!("notify init failed: {e}"))?;

        let mut parents: Vec<&Path> = paths
            .iter()
            .map(|p| p.parent().unwrap_or_else(|| Path::new(".")))
            .collect();
        parents.sort();
        parents.dedup();
        let mut failure = None;
        for parent in parents {
            if let Err(e) = watcher.watch(parent, RecursiveMode::NonRecursive) {
                failure.get_or_insert_with(|| format!("notify watch failed: {e}"));
            }
        }

        self.inner = Some(watcher);
        self.current = paths.to_vec();
        failure.map_or(Ok(()), Err)
    }

    /// Stop the current watch. Cheap to call multiple times.
    pub fn unwatch(&mut self) {
        self.inner = None;
        self.current.clear();
    }
}

/// Watched paths an event touches. Only modify/create matter: access
/// and metadata noise (e.g. `cat` over the file) must not reload, and
/// the parent-dir watch also reports unrelated siblings.
fn changed_targets(event: &notify::Event, targets: &[PathBuf]) -> Vec<PathBuf> {
    if !matches!(event.kind, EventKind::Modify(_) | EventKind::Create(_)) {
        return Vec::new();
    }
    targets
        .iter()
        .filter(|t| event.paths.iter().any(|p| p == *t))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use notify::event::{AccessKind, CreateKind, ModifyKind};
    use std::time::Duration;

    fn event(kind: EventKind, paths: &[&str]) -> notify::Event {
        let mut ev = notify::Event::new(kind);
        for p in paths {
            ev = ev.add_path(PathBuf::from(p));
        }
        ev
    }

    #[test]
    fn changed_targets_keeps_only_watched_paths_on_modify_or_create() {
        let targets = vec![PathBuf::from("/v/a.md"), PathBuf::from("/v/b.md")];
        let modify = event(EventKind::Modify(ModifyKind::Any), &["/v/b.md", "/v/c.md"]);
        assert_eq!(
            changed_targets(&modify, &targets),
            vec![PathBuf::from("/v/b.md")]
        );
        let create = event(EventKind::Create(CreateKind::File), &["/v/a.md"]);
        assert_eq!(
            changed_targets(&create, &targets),
            vec![PathBuf::from("/v/a.md")]
        );
    }

    #[test]
    fn changed_targets_ignores_access_events() {
        let targets = vec![PathBuf::from("/v/a.md")];
        let access = event(EventKind::Access(AccessKind::Any), &["/v/a.md"]);
        assert!(changed_targets(&access, &targets).is_empty());
    }

    #[test]
    fn watch_all_tracks_the_set_and_empty_unwatches() {
        let dir = tempfile::TempDir::new().unwrap();
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let mut w = FileWatcher::new(tx);
        let paths = vec![dir.path().join("a.md"), dir.path().join("b.md")];
        w.watch_all(&paths).unwrap();
        assert_eq!(w.current, paths);
        assert!(w.inner.is_some());
        // Same set: kept as is.
        w.watch_all(&paths).unwrap();
        assert!(w.inner.is_some());
        w.watch_all(&[]).unwrap();
        assert!(w.current.is_empty());
        assert!(w.inner.is_none());
    }

    #[test]
    fn a_missing_parent_is_reported_but_the_rest_stay_watched() {
        let dir = tempfile::TempDir::new().unwrap();
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let mut w = FileWatcher::new(tx);
        let paths = vec![
            dir.path().join("a.md"),
            dir.path().join("gone").join("b.md"),
        ];
        let err = w.watch_all(&paths).expect_err("missing dir reported");
        assert!(err.contains("notify watch failed"), "{err}");
        assert!(w.inner.is_some());
        assert_eq!(w.current, paths);
    }

    #[test]
    fn an_external_write_to_any_watched_file_is_reported() {
        let dir = tempfile::TempDir::new().unwrap();
        let root = dir.path().canonicalize().unwrap();
        std::fs::create_dir(root.join("sub")).unwrap();
        let a = root.join("a.md");
        let b = root.join("sub").join("b.md");
        std::fs::write(&a, "a").unwrap();
        std::fs::write(&b, "b").unwrap();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut w = FileWatcher::new(tx);
        w.watch_all(&[a.clone(), b.clone()]).unwrap();
        std::fs::write(&b, "b changed").unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        loop {
            match rx.try_recv() {
                Ok(AppEvent::FileChangedExternally { path }) if path == b => break,
                Ok(_) => {}
                Err(_) if std::time::Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(e) => panic!("no change event for {}: {e}", b.display()),
            }
        }
    }
}
