//! Client side of `httui-lsp`, the language server the desktop app uses
//! too.
//!
//! - [`LspHost`] (`App.lsp`) owns the server: spawn at startup,
//!   `initialize`, respawn with backoff after a crash, a missing binary
//!   or repeated crashes reported once, shutdown on quit. Every
//!   reply and server message comes back to the main loop as an
//!   [`AppEvent::Lsp`](crate::event::AppEvent::Lsp) and is folded in by
//!   [`handle_event`].
//! - [`sync_documents`] mirrors every note shown in a pane as one LSP
//!   document (full sync), once per main-loop iteration, plus, for each
//!   file a BLOCKS pane shows a block of, the note as that pane shows
//!   it, under its own URI ([`blocks`], [`blocks_doc`]).
//! - Positions: a buffer [`Cursor`](crate::buffer::Cursor) maps to a
//!   char offset in [`Document::source_text`](crate::buffer::Document::source_text),
//!   a BLOCKS field caret to one in its pane's document, and from there
//!   to an LSP [`Position`] through the synced document's
//!   [`LineIndex`] (see [`cursor_target`]).
//! - Requests ([`LspHost::completion`], [`LspHost::hover`],
//!   [`LspHost::semantic_tokens_full`], [`LspHost::references`]) are
//!   stamped with the document version and land in
//!   [`LspHost::results`]. Completion and hover replies for an older
//!   version are dropped; token and reference replies are kept while
//!   [`LspHost::text_at`] still holds the text they describe.
//!   Tokens are asked for on the tick after a document changes and
//!   after `httui/refresh`; the references to a BLOCKS block's alias
//!   on the tick after its document changes.

// The request API and the decoded replies exist for the editor features
// built on this client; the ones without a caller yet still compile.
#![allow(dead_code)]

pub mod blocks;
pub mod blocks_doc;
mod cursor;
pub mod diagnostics;
mod host;
mod hover;
pub mod position;
pub mod protocol;
pub mod rename;
mod requests;
#[cfg(test)]
mod seed;
mod sync;
pub mod uri;

#[cfg(all(test, unix))]
mod blocks_tests;
#[cfg(all(test, unix))]
mod completion_flow_tests;
#[cfg(all(test, unix))]
mod db_persist_flow_tests;
#[cfg(all(test, unix))]
mod fake_server;
#[cfg(all(test, unix))]
mod harness;
#[cfg(all(test, unix))]
mod host_tests;
#[cfg(all(test, unix))]
mod hover_tests;
#[cfg(all(test, unix))]
mod refresh_flow_tests;
#[cfg(all(test, unix))]
mod rename_flow_tests;
#[cfg(all(test, unix))]
mod tokens_tests;

use httui_core::lsp::ServerEvent;
use serde_json::Value;

use crate::app::{App, StatusKind};

#[allow(unused_imports)]
pub use cursor::{cursor_diagnostic, cursor_target, request_completion, request_hover};
#[allow(unused_imports)]
pub use diagnostics::{Diagnostic, DiagnosticsStore, Severity};
#[allow(unused_imports)]
pub use host::{Backoff, Launch, LspHost, LspStatus, OpenDoc};
pub use hover::{show_hover, HoverPopup};
#[allow(unused_imports)]
pub use position::{LineIndex, Position, Range};
#[allow(unused_imports)]
pub use protocol::{CompletionItem, Hover, Legend, Location, SemanticToken};
#[allow(unused_imports)]
pub use requests::{refresh_after, LspResults, RefreshHandle, Stamped};
#[allow(unused_imports)]
pub use sync::{sync_documents, uri_for};

/// Identifies one request issued through the host.
pub type Ticket = u64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RequestKind {
    Completion,
    Hover,
    SemanticTokens,
    References,
}

/// Language-server traffic routed through the main loop. `generation`
/// names the server process an event belongs to; events from a server
/// that has since been replaced are ignored.
#[derive(Debug)]
pub enum LspEvent {
    /// The `initialize` request finished (or failed / timed out).
    Initialized {
        generation: u64,
        outcome: Result<Value, String>,
    },
    /// A notification, request, error or exit from the server.
    Server { generation: u64, event: ServerEvent },
    /// The reply to a request issued through the host.
    Reply(Reply),
}

#[derive(Debug)]
pub struct Reply {
    pub generation: u64,
    pub ticket: Ticket,
    pub kind: RequestKind,
    pub uri: String,
    /// Version of the document the request was made against.
    pub version: i32,
    pub outcome: Result<Value, String>,
}

/// What the main loop has to do after the host folded an event in.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Effect {
    None,
    /// The server just finished `initialize`: open every document.
    Ready,
    /// The host gave up on the server; tell the user once.
    GaveUp(String),
}

/// Start the server for `app` (production wiring; tests build a
/// [`Launch`] around a fake server instead).
pub fn start(app: &mut App, events: tokio::sync::mpsc::UnboundedSender<crate::event::AppEvent>) {
    let db = app
        .pool_manager
        .app_pool()
        .connect_options()
        .get_filename()
        .to_path_buf();
    let root = uri::file_uri(&app.vault_path);
    start_with(app, Launch::for_app(&db, Some(root)), events);
}

/// Start the server described by `launch`.
pub fn start_with(
    app: &mut App,
    launch: Launch,
    events: tokio::sync::mpsc::UnboundedSender<crate::event::AppEvent>,
) {
    let effect = app.lsp.start(launch, events);
    apply(app, effect);
}

/// Fold an [`LspEvent`] into `app`. A hover reply may open the hover
/// popup and a completion reply the completion popup.
pub fn handle_event(app: &mut App, event: LspEvent) {
    let hover = match &event {
        LspEvent::Reply(r) if r.kind == RequestKind::Hover => {
            Some((r.ticket, r.outcome.as_ref().err().cloned()))
        }
        _ => None,
    };
    let completion = matches!(&event, LspEvent::Reply(r) if r.kind == RequestKind::Completion);
    let effect = app.lsp.handle(event);
    apply(app, effect);
    if let Some((ticket, error)) = hover {
        hover::on_reply(app, ticket, error);
    }
    if completion {
        crate::input::apply::completion::on_completion_reply(app);
    }
}

/// Per-tick housekeeping: respawn a crashed server once its backoff
/// has elapsed, and ask for the tokens of documents changed since the
/// last tick.
pub fn on_tick(app: &mut App) {
    let effect = app.lsp.on_tick();
    apply(app, effect);
    app.lsp.request_stale_tokens();
    app.lsp.request_stale_references();
}

fn apply(app: &mut App, effect: Effect) {
    match effect {
        Effect::None => {}
        Effect::Ready => sync_documents(app),
        Effect::GaveUp(message) => app.set_status(StatusKind::Error, message),
    }
}
