//! Requests issued through the host and the replies they produce.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use httui_core::lsp::LspClient;
use serde_json::{json, Value};

use super::host::LspHost;
use super::position::Position;
use super::protocol::{self, CompletionItem, Hover, Location, SemanticToken};
use super::{LspEvent, Reply, RequestKind, Ticket};
use crate::event::AppEvent;

/// A reply's value plus what it was asked about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stamped<T> {
    pub ticket: Ticket,
    pub uri: String,
    /// Document version the reply describes. Completion and hover are
    /// stored only for the current one; tokens also for a recent older
    /// one whose text [`LspHost::text_at`] still holds, so a reply that
    /// lost the race with the next keystroke still paints the unchanged
    /// parts of the note.
    pub version: i32,
    pub value: T,
}

/// The references request last sent for a BLOCKS document: its version,
/// the alias offset it asked about and its ticket.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct ReferencesAsked {
    pub version: i32,
    pub anchor: usize,
    pub ticket: Ticket,
}

/// The latest reply of each kind that still matched its document.
#[derive(Debug, Default)]
pub struct LspResults {
    pub completion: Option<Stamped<Vec<CompletionItem>>>,
    pub hover: Option<Stamped<Option<Hover>>>,
    /// Keyed by URI.
    pub semantic_tokens: HashMap<String, Stamped<Vec<SemanticToken>>>,
    /// Ranges of the references to a BLOCKS block's alias in its own
    /// document, keyed by that document's URI, with the char offset of
    /// the alias they answer (see [`LspHost::references_for`]).
    pub references: HashMap<String, (usize, Stamped<Vec<super::Range>>)>,
}

impl LspResults {
    fn forget(&mut self, uri: &str) {
        if self.completion.as_ref().is_some_and(|s| s.uri == uri) {
            self.completion = None;
        }
        if self.hover.as_ref().is_some_and(|s| s.uri == uri) {
            self.hover = None;
        }
        self.semantic_tokens.remove(uri);
        self.references.remove(uri);
    }
}

/// Sends `httui/refresh` from wherever a block result gets persisted:
/// the server re-reads inferred shapes and republishes diagnostics for
/// every open document. Empty (a no-op) while no server is ready.
#[derive(Debug, Clone, Default)]
pub struct RefreshHandle {
    client: Option<LspClient>,
    /// The host's refresh count: bumped after the notification is
    /// queued, so tokens asked for once the host sees it go out after
    /// the refresh.
    sent: Arc<AtomicU64>,
}

impl RefreshHandle {
    pub fn notify(&self) {
        if let Some(client) = &self.client {
            let _ = client.notify("httui/refresh", json!({}));
            self.sent.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// Fire `refresh` once the save task `saved` reports a landed row.
pub fn refresh_after(saved: tokio::task::JoinHandle<bool>, refresh: RefreshHandle) {
    tokio::spawn(async move {
        if matches!(saved.await, Ok(true)) {
            refresh.notify();
        }
    });
}

impl LspHost {
    /// `textDocument/completion` at `pos` of the synced document `uri`.
    /// A newer completion request cancels the one still in flight.
    pub fn completion(&mut self, uri: &str, pos: Position) -> Option<Ticket> {
        let params = protocol::text_document_position(uri, pos);
        self.request(RequestKind::Completion, uri, params)
    }

    /// `textDocument/hover`; cancels the previous hover in flight.
    pub fn hover(&mut self, uri: &str, pos: Position) -> Option<Ticket> {
        let params = protocol::text_document_position(uri, pos);
        self.request(RequestKind::Hover, uri, params)
    }

    /// `textDocument/semanticTokens/full`; one request in flight per
    /// document.
    pub fn semantic_tokens_full(&mut self, uri: &str) -> Option<Ticket> {
        self.request(
            RequestKind::SemanticTokens,
            uri,
            protocol::text_document(uri),
        )
    }

    /// `textDocument/references` at `pos`; one request in flight per
    /// document.
    pub fn references(&mut self, uri: &str, pos: Position) -> Option<Ticket> {
        let params = protocol::reference_params(uri, pos);
        self.request(RequestKind::References, uri, params)
    }

    /// The references last sent for the BLOCKS document `uri`, when they
    /// answer the alias it shows now. Two blocks of one note can sync the
    /// same text, so the version alone doesn't tell their replies apart.
    pub fn references_for(&self, uri: &str) -> Option<&Stamped<Vec<super::Range>>> {
        let (anchor, stamped) = self.results.references.get(uri)?;
        (self.reference_anchors.get(uri) == Some(anchor)).then_some(stamped)
    }

    pub fn refresh_handle(&self) -> RefreshHandle {
        RefreshHandle {
            client: self.ready_client().cloned(),
            sent: Arc::clone(&self.refreshes),
        }
    }

    /// Ask for the tokens of every document whose current version has
    /// not been asked about yet, and of all of them after a refresh went
    /// out: the server never pushes token changes. Called once per tick,
    /// which also debounces a burst of edits into one request.
    pub(crate) fn request_stale_tokens(&mut self) {
        if !self.is_ready() || self.legend().token_types.is_empty() {
            return;
        }
        let refreshes = self.refreshes.load(Ordering::Relaxed);
        if refreshes != self.refreshes_seen {
            self.refreshes_seen = refreshes;
            self.tokens_asked.clear();
        }
        let stale: Vec<(String, i32)> = self
            .docs
            .iter()
            .filter(|(uri, doc)| self.tokens_asked.get(*uri) != Some(&doc.version))
            .map(|(uri, doc)| (uri.clone(), doc.version))
            .collect();
        for (uri, version) in stale {
            if self.semantic_tokens_full(&uri).is_some() {
                self.tokens_asked.insert(uri, version);
            }
        }
    }

    /// Ask for the references to the alias of every BLOCKS document
    /// whose current version or alias has not been asked about yet. Once
    /// per tick, like tokens.
    pub(crate) fn request_stale_references(&mut self) {
        if !self.is_ready() {
            return;
        }
        let stale: Vec<(String, i32, usize, Position)> = self
            .reference_anchors
            .iter()
            .filter_map(|(uri, &at)| {
                let doc = self.docs.get(uri)?;
                let fresh = self
                    .references_asked
                    .get(uri)
                    .is_some_and(|asked| asked.version == doc.version && asked.anchor == at);
                (!fresh).then(|| (uri.clone(), doc.version, at, doc.index.position_of(at)))
            })
            .collect();
        for (uri, version, anchor, pos) in stale {
            if let Some(ticket) = self.references(&uri, pos) {
                let asked = ReferencesAsked {
                    version,
                    anchor,
                    ticket,
                };
                self.references_asked.insert(uri, asked);
            }
        }
    }

    /// Issue `kind` against the current version of `uri`. `None` while
    /// the server isn't ready or the document isn't synced. The reply
    /// arrives as an [`AppEvent::Lsp`].
    fn request(&mut self, kind: RequestKind, uri: &str, params: Value) -> Option<Ticket> {
        let client = self.ready_client()?.clone();
        let tx = self.event_sender()?.clone();
        let version = self.docs.get(uri)?.version;
        self.next_ticket += 1;
        let ticket = self.next_ticket;
        let generation = self.generation();
        let uri = uri.to_string();
        let slot = (kind, slot_uri(kind, &uri));
        let reply_uri = uri.clone();
        let task = tokio::spawn(async move {
            let outcome = client
                .request(method(kind), params)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(AppEvent::Lsp(LspEvent::Reply(Reply {
                generation,
                ticket,
                kind,
                uri: reply_uri,
                version,
                outcome,
            })));
        });
        // Aborting drops the pending request, which cancels it server side.
        if let Some((_, previous)) = self.inflight.insert(slot, (ticket, task)) {
            previous.abort();
        }
        Some(ticket)
    }

    /// Store a reply that still describes its document's current text.
    pub(super) fn on_reply(&mut self, reply: Reply) {
        let Reply {
            generation,
            ticket,
            kind,
            uri,
            version,
            outcome,
        } = reply;
        if generation != self.generation() {
            return;
        }
        let slot = (kind, slot_uri(kind, &uri));
        if self.inflight.get(&slot).is_some_and(|(t, _)| *t == ticket) {
            self.inflight.remove(&slot);
        }
        let usable = match kind {
            RequestKind::SemanticTokens | RequestKind::References => {
                self.text_at(&uri, version).is_some()
            }
            RequestKind::Completion | RequestKind::Hover => {
                self.docs.get(&uri).map(|d| d.version) == Some(version)
            }
        };
        if !usable {
            return;
        }
        let value = match outcome {
            Ok(value) => value,
            Err(err) => {
                tracing::debug!("httui-lsp {kind:?} failed: {err}");
                return;
            }
        };
        let stamp = Stamp {
            ticket,
            uri: &uri,
            version,
        };
        match kind {
            RequestKind::Completion => {
                self.results.completion = Some(stamp.wrap(protocol::parse_completion(value)));
            }
            RequestKind::Hover => {
                self.results.hover = Some(stamp.wrap(protocol::parse_hover(value)));
            }
            RequestKind::SemanticTokens => {
                let tokens = protocol::parse_semantic_tokens(value, self.legend());
                self.results
                    .semantic_tokens
                    .insert(uri.clone(), stamp.wrap(tokens));
            }
            RequestKind::References => {
                // Only the latest request per document counts: an older
                // one may have asked about the block shown before.
                let Some(asked) = self.references_asked.get(&uri).copied() else {
                    return;
                };
                if asked.ticket != ticket {
                    return;
                }
                let ranges = protocol::parse_locations(value)
                    .into_iter()
                    .filter(|l: &Location| l.uri == uri)
                    .map(|l| l.range)
                    .collect();
                self.results
                    .references
                    .insert(uri.clone(), (asked.anchor, stamp.wrap(ranges)));
            }
        }
    }

    pub(super) fn forget_results(&mut self, uri: &str) {
        self.results.forget(uri);
    }
}

#[derive(Clone, Copy)]
struct Stamp<'a> {
    ticket: Ticket,
    uri: &'a str,
    version: i32,
}

impl Stamp<'_> {
    fn wrap<T>(self, value: T) -> Stamped<T> {
        Stamped {
            ticket: self.ticket,
            uri: self.uri.to_string(),
            version: self.version,
            value,
        }
    }
}

fn method(kind: RequestKind) -> &'static str {
    match kind {
        RequestKind::Completion => "textDocument/completion",
        RequestKind::Hover => "textDocument/hover",
        RequestKind::SemanticTokens => "textDocument/semanticTokens/full",
        RequestKind::References => "textDocument/references",
    }
}

/// Completion and hover are about the cursor, so one request of each is
/// enough app-wide; tokens and references are per document.
fn slot_uri(kind: RequestKind, uri: &str) -> String {
    match kind {
        RequestKind::SemanticTokens | RequestKind::References => uri.to_string(),
        RequestKind::Completion | RequestKind::Hover => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stamped<T>(uri: &str, value: T) -> Stamped<T> {
        Stamped {
            ticket: 1,
            uri: uri.into(),
            version: 1,
            value,
        }
    }

    #[test]
    fn forgetting_a_document_drops_only_its_results() {
        let mut r = LspResults {
            completion: Some(stamped("a", Vec::new())),
            hover: Some(stamped("b", None)),
            semantic_tokens: HashMap::from([
                ("a".to_string(), stamped("a", Vec::new())),
                ("b".to_string(), stamped("b", Vec::new())),
            ]),
            references: HashMap::from([("a".to_string(), (0, stamped("a", Vec::new())))]),
        };
        r.forget("a");
        assert!(r.completion.is_none());
        assert!(r.hover.is_some());
        assert!(!r.semantic_tokens.contains_key("a"));
        assert!(r.references.is_empty());
        assert!(r.semantic_tokens.contains_key("b"));
        r.forget("b");
        assert!(r.hover.is_none());
    }

    #[test]
    fn requests_need_a_ready_server() {
        let mut host = LspHost::default();
        assert_eq!(host.completion("u", Position::new(0, 0)), None);
        assert_eq!(host.hover("u", Position::new(0, 0)), None);
        assert_eq!(host.semantic_tokens_full("u"), None);
        assert_eq!(host.references("u", Position::new(0, 0)), None);
        host.reference_anchors.insert("u".into(), 0);
        host.request_stale_references();
        assert!(host.references_asked.is_empty());
        // An empty handle is a silent no-op.
        host.refresh_handle().notify();
    }

    #[test]
    fn methods_and_slots_per_kind() {
        assert_eq!(method(RequestKind::Hover), "textDocument/hover");
        assert_eq!(method(RequestKind::References), "textDocument/references");
        assert_eq!(slot_uri(RequestKind::References, "u"), "u");
        assert_eq!(slot_uri(RequestKind::Completion, "u"), "");
        assert_eq!(slot_uri(RequestKind::SemanticTokens, "u"), "u");
    }
}
