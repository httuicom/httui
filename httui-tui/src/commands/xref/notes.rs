//! Reading another note the way a run of it would: the open buffer when
//! the note is open in a tab (unsaved edits included), the file on disk
//! otherwise — either way with every block's latest saved result.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use crate::app::App;
use crate::buffer::block::BlockNode;
use crate::buffer::Segment;

use super::parse;

/// Segments of `note` (vault-relative), hydrated from `block_results`.
pub(crate) fn note_segments(
    app: &App,
    note: &Path,
    env_vars: &HashMap<String, String>,
) -> Result<Vec<Segment>, String> {
    let mut segments = match app.note_document(note) {
        Some(doc) => doc.segments().to_vec(),
        None => from_disk(&app.vault_path, note)?,
    };
    crate::block_hydrate::hydrate_segments_blocking(
        app.pool_manager.app_pool(),
        &mut segments,
        env_vars,
        &app.vault_path,
        note,
    );
    Ok(segments)
}

fn from_disk(vault: &Path, note: &Path) -> Result<Vec<Segment>, String> {
    if !vault.join(note).is_file() {
        return Err(format!(
            "unknown note `{}` — no such note in the vault",
            note.display()
        ));
    }
    crate::document_loader::load_document(vault, note)
        .map(|doc| doc.segments().to_vec())
        .map_err(|e| format!("note `{}`: {e}", note.display()))
}

/// The first block of `segments` declaring `alias`, and its segment. A
/// note's aliases are all in scope from another note, not only the ones
/// above.
pub(crate) fn find_block<'a>(
    segments: &'a [Segment],
    alias: &str,
) -> Option<(usize, &'a BlockNode)> {
    segments.iter().enumerate().find_map(|(i, s)| match s {
        Segment::Block(b) if b.alias.as_deref() == Some(alias) => Some((i, b)),
        _ => None,
    })
}

pub(crate) fn find_alias(segments: &[Segment], alias: &str) -> Option<usize> {
    find_block(segments, alias).map(|(idx, _)| idx)
}

pub(crate) fn alias_not_found(alias: &str, note: &Path) -> String {
    format!(
        "unknown block alias `{alias}` — {} declares no alias={alias}",
        note.display()
    )
}

/// The blocks a block's cross-note refs point at, looked up before its
/// refs resolve so the resolver itself stays pure.
#[derive(Debug, Default)]
pub(crate) struct NoteTargets(BTreeMap<(PathBuf, String), Result<BlockNode, String>>);

/// Shared by scopes that carry no cross-note targets.
#[cfg(test)]
pub(crate) static NO_TARGETS: NoteTargets = NoteTargets(BTreeMap::new());

impl NoteTargets {
    /// Look up every note `params` refers to, except `current` — a ref
    /// to the note it sits in is the resolver's error to report.
    pub(crate) fn gather(
        app: &App,
        current: Option<&Path>,
        params: &serde_json::Value,
        env_vars: &HashMap<String, String>,
    ) -> Self {
        let mut notes: HashMap<PathBuf, Result<Vec<Segment>, String>> = HashMap::new();
        let mut out = BTreeMap::new();
        for placeholder in httui_core::references::extract_placeholders(params) {
            let Some(Ok(cross)) = parse::parse(&placeholder) else {
                continue;
            };
            let note = cross.note_path().to_path_buf();
            let key = (note.clone(), cross.alias.to_string());
            if current == Some(note.as_path()) || out.contains_key(&key) {
                continue;
            }
            let segments = notes
                .entry(note.clone())
                .or_insert_with(|| note_segments(app, &note, env_vars));
            let target = match segments {
                Ok(segs) => find_block(segs, cross.alias)
                    .map(|(_, b)| b.clone())
                    .ok_or_else(|| alias_not_found(cross.alias, &note)),
                Err(e) => Err(e.clone()),
            };
            out.insert(key, target);
        }
        Self(out)
    }

    pub(crate) fn get(&self, note: &Path, alias: &str) -> Option<&Result<BlockNode, String>> {
        self.0.get(&(note.to_path_buf(), alias.to_string()))
    }

    #[cfg(test)]
    pub(crate) fn insert(&mut self, note: &str, alias: &str, target: Result<BlockNode, String>) {
        self.0.insert((note.into(), alias.into()), target);
    }
}
