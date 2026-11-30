//! Mirror the notes shown in panes as LSP documents.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;

use super::host::{LspHost, OpenDoc, TEXT_HISTORY};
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
///
/// BLOCKS panes add the documents of the blocks they show (see
/// [`super::blocks`]), each with the offset of its alias, where the
/// "used by" footer asks for references.
pub fn sync_documents(app: &mut App) {
    if !app.lsp.is_ready() {
        return;
    }
    let blocks = super::blocks::documents(app);
    let anchors: HashMap<String, usize> = blocks
        .iter()
        .filter_map(|(uri, doc)| doc.alias.map(|at| (uri.clone(), at)))
        .collect();
    let mut desired: Vec<(String, String)> = pane_documents(app)
        .into_iter()
        .map(|(uri, doc)| (uri, doc.source_text()))
        .collect();
    desired.extend(blocks.into_iter().map(|(uri, doc)| (uri, doc.text)));
    app.lsp.apply_sync(desired);
    app.lsp.reference_anchors = anchors;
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
                self.record_text(&uri, version, &text);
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
            self.tokens_asked.remove(&uri);
            self.references_asked.remove(&uri);
            self.diagnostics.remove(&uri);
            self.forget_results(&uri);
            let _ = client.notify("textDocument/didClose", protocol::did_close(&uri));
        }
    }

    /// `text` is what the server now has for `uri` at `version`; the
    /// text it replaces joins the history.
    pub(super) fn record_text(&mut self, uri: &str, version: i32, text: &str) {
        let previous = self.docs.remove(uri).map_or_else(VecDeque::new, |old| {
            let mut previous = old.previous;
            previous.push_front((old.version, old.index));
            previous.truncate(TEXT_HISTORY);
            previous
        });
        let doc = OpenDoc {
            version,
            index: LineIndex::new(text),
            previous,
        };
        self.docs.insert(uri.to_string(), doc);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn older_texts_stay_reachable_for_a_few_versions() {
        let mut host = LspHost::default();
        for v in 1..=10 {
            host.record_text("u", v, &format!("text {v}"));
        }
        assert_eq!(host.text_at("u", 10).unwrap().text(), "text 10");
        assert_eq!(host.text_at("u", 9).unwrap().text(), "text 9");
        assert_eq!(host.text_at("u", 2).unwrap().text(), "text 2");
        assert!(host.text_at("u", 1).is_none(), "fell out of the history");
        assert!(host.text_at("other", 10).is_none());
    }
}
