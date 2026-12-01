//! What a block's `{{refs}}` resolve against: the blocks above it in its
//! note, the active environment, and the blocks of other notes it names.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::app::App;
use crate::buffer::Segment;

use super::notes::NoteTargets;

/// Borrowed view the pure resolver reads.
pub(crate) struct RefScope<'a> {
    pub segments: &'a [Segment],
    /// Segment of the block whose refs resolve.
    pub current: usize,
    pub env_vars: &'a HashMap<String, String>,
    /// Vault-relative path of the note holding `segments`; `None` for a
    /// buffer that was never saved.
    pub note: Option<&'a Path>,
    pub targets: &'a NoteTargets,
}

impl<'a> RefScope<'a> {
    /// A scope with no note and no cross-note targets.
    #[cfg(test)]
    pub(crate) fn local(
        segments: &'a [Segment],
        current: usize,
        env_vars: &'a HashMap<String, String>,
    ) -> Self {
        Self {
            segments,
            current,
            env_vars,
            note: None,
            targets: &super::notes::NO_TARGETS,
        }
    }
}

/// Owned inputs of one run's resolution, gathered on the dispatch thread
/// (a couple of SQLite reads and, for cross-note refs, the notes named).
pub(crate) struct RefInputs {
    pub env_vars: HashMap<String, String>,
    pub segments: Vec<Segment>,
    pub note: Option<PathBuf>,
    pub targets: NoteTargets,
}

impl RefInputs {
    /// For block `idx` of the focused document. Upstream results are
    /// re-read from SQLite so a ref sees what a sibling pane (or another
    /// session) just ran.
    pub(crate) fn for_active(app: &App, idx: usize) -> Self {
        let env_vars = crate::commands::db::active_env_vars(app);
        let mut segments: Vec<Segment> = app
            .document()
            .map(|d| d.segments().to_vec())
            .unwrap_or_default();
        if let Some(path) = app.active_pane().and_then(|p| p.document_path.clone()) {
            crate::block_hydrate::hydrate_segments_blocking(
                app.pool_manager.app_pool(),
                &mut segments,
                &env_vars,
                &app.vault_path,
                &path,
            );
        }
        Self::for_note(app, app.active_doc_key(), segments, idx, env_vars)
    }

    /// For block `idx` of `segments`, already hydrated, of `note`.
    pub(crate) fn for_note(
        app: &App,
        note: Option<PathBuf>,
        segments: Vec<Segment>,
        idx: usize,
        env_vars: HashMap<String, String>,
    ) -> Self {
        let targets = match segments.get(idx) {
            Some(Segment::Block(b)) => {
                NoteTargets::gather(app, note.as_deref(), &b.params, &env_vars)
            }
            _ => NoteTargets::default(),
        };
        Self {
            env_vars,
            segments,
            note,
            targets,
        }
    }

    pub(crate) fn scope(&self, current: usize) -> RefScope<'_> {
        RefScope {
            segments: &self.segments,
            current,
            env_vars: &self.env_vars,
            note: self.note.as_deref(),
            targets: &self.targets,
        }
    }
}
