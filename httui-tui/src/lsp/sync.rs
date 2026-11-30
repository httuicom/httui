//! Mirror the notes shown in panes as LSP documents.

use std::collections::HashSet;
use std::path::Path;

use super::host::{LspHost, OpenDoc};
use super::position::LineIndex;
use super::protocol;
use super::uri::file_uri;
use crate::app::App;
use crate::buffer::Document;

/// URI of the note at `path` (vault-relative or absolute).
pub fn uri_for(app: &App, path: &Path) -> String {
    file_uri(&app.vault_path.join(path))
}

/// Notes held by any pane (DOC tabs and BLOCKS panes alike), focused
/// pane first. When several panes hold the same file, the first one
/// decides the synced text: positions are only ever asked about the
/// focused pane's cursor.
fn pane_documents(app: &App) -> Vec<(String, &Document)> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    let panes = app
        .active_pane()
        .into_iter()
        .chain(app.tabs.tabs.iter().flat_map(|t| t.root.leaf_panes()));
    for pane in panes {
        let (Some(doc), Some(path)) = (pane.document.as_ref(), pane.document_path.as_deref())
        else {
            continue;
        };
        let uri = uri_for(app, path);
        if seen.insert(uri.clone()) {
            out.push((uri, doc));
        }
    }
    out
}

/// Bring the server's documents in line with the panes: `didOpen` for a
/// newly shown note, `didChange` (full text) for an edited one,
/// `didClose` for one no pane holds anymore. Called once per main-loop
/// iteration, so a burst of edits handled together costs one change.
pub fn sync_documents(app: &mut App) {
    if !app.lsp.is_ready() {
        return;
    }
    let desired: Vec<(String, String)> = pane_documents(app)
        .into_iter()
        .map(|(uri, doc)| (uri, doc.source_text()))
        .collect();
    app.lsp.apply_sync(desired);
}

impl LspHost {
    pub(super) fn apply_sync(&mut self, desired: Vec<(String, String)>) {
        let Some(client) = self.ready_client().cloned() else {
            return;
        };
        let mut keep = HashSet::new();
        for (uri, text) in desired {
            let unchanged = self.docs.get(&uri).map(|d| d.index.text() == text);
            if unchanged != Some(true) {
                self.next_version += 1;
                let version = self.next_version;
                let (method, params) = match unchanged {
                    None => (
                        "textDocument/didOpen",
                        protocol::did_open(&uri, version, &text),
                    ),
                    Some(_) => (
                        "textDocument/didChange",
                        protocol::did_change(&uri, version, &text),
                    ),
                };
                // A dead server surfaces as its exit event.
                let _ = client.notify(method, params);
                let index = LineIndex::new(&text);
                self.docs.insert(uri.clone(), OpenDoc { version, index });
            }
            keep.insert(uri);
        }
        let closed: Vec<String> = self
            .docs
            .keys()
            .filter(|uri| !keep.contains(*uri))
            .cloned()
            .collect();
        for uri in closed {
            self.docs.remove(&uri);
            self.diagnostics.remove(&uri);
            self.forget_results(&uri);
            let _ = client.notify("textDocument/didClose", protocol::did_close(&uri));
        }
    }
}
