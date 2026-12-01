//! An `App` wired to the fake server in `fake_server.rs`, driven the
//! way `main_loop` drives it: fold `AppEvent`s, tick, sync.

use std::time::Duration;

use tempfile::TempDir;
use tokio::sync::mpsc;
use tokio::time::Instant;

use super::fake_server::{FakeServer, WAIT};
use super::*;
use crate::app::App;
use crate::buffer::Document;
use crate::config::Config;
use crate::event::AppEvent;
use crate::vault::ResolvedVault;

/// An `App` over a fresh vault holding `files`, with its own database.
pub(super) async fn app_over(files: &[(&str, &str)]) -> (App, TempDir, TempDir) {
    let data = TempDir::new().unwrap();
    let vault = TempDir::new().unwrap();
    for (rel, body) in files {
        std::fs::write(vault.path().join(rel), body).unwrap();
    }
    let pool = httui_core::db::init_db(data.path()).await.unwrap();
    let resolved = ResolvedVault {
        vault: vault.path().to_path_buf(),
    };
    (App::new(Config::default(), resolved, pool), data, vault)
}

pub(super) fn fast_backoff(max_restarts: u32) -> Backoff {
    Backoff {
        initial: Duration::from_millis(10),
        max: Duration::from_millis(40),
        max_restarts,
        stable_after: Duration::from_secs(600),
        init_timeout: Duration::from_secs(10),
    }
}

pub(super) struct Harness {
    pub(super) app: App,
    pub(super) rx: mpsc::UnboundedReceiver<AppEvent>,
    pub(super) server: FakeServer,
    pub(super) vault: TempDir,
    _data: TempDir,
}

impl Harness {
    pub(super) async fn start(files: &[(&str, &str)], mode: &str, max_restarts: u32) -> Self {
        let (mut app, data, vault) = app_over(files).await;
        let (tx, rx) = mpsc::unbounded_channel();
        app.event_sender = Some(tx.clone());
        let server = FakeServer::new();
        let launch = Launch {
            command: server.command(mode),
            root_uri: Some(uri::file_uri(vault.path())),
            backoff: fast_backoff(max_restarts),
        };
        start_with(&mut app, launch, tx);
        Self {
            app,
            rx,
            server,
            vault,
            _data: data,
        }
    }

    pub(super) async fn ready(files: &[(&str, &str)]) -> Self {
        let mut h = Self::start(files, "normal", 3).await;
        h.pump_until(|app| app.lsp.is_ready()).await;
        h
    }

    /// Fold what the main loop would; other events are dropped.
    pub(super) fn fold(&mut self, event: AppEvent) {
        match event {
            AppEvent::Lsp(event) => handle_event(&mut self.app, event),
            AppEvent::SchemaLoaded {
                connection_id,
                result,
            } => self.app.on_schema_loaded(connection_id, result),
            _ => {}
        }
    }

    pub(super) async fn pump_until(&mut self, done: impl Fn(&App) -> bool) {
        let deadline = Instant::now() + WAIT;
        let mut tick = tokio::time::interval(Duration::from_millis(10));
        while !done(&self.app) {
            assert!(
                Instant::now() < deadline,
                "timed out; lsp status {:?}",
                self.app.lsp.status()
            );
            tokio::select! {
                Some(event) = self.rx.recv() => self.fold(event),
                _ = tick.tick() => on_tick(&mut self.app),
            }
            sync_documents(&mut self.app);
        }
    }

    /// Fold events until a completion or hover reply has been handled.
    /// Token replies don't count: ticks ask for tokens on their own.
    pub(super) async fn pump_reply(&mut self) {
        self.pump_reply_where(|kind| kind != RequestKind::SemanticTokens)
            .await;
    }

    /// Fold events until a reply of `kind` has been handled.
    pub(super) async fn pump_reply_of(&mut self, kind: RequestKind) {
        self.pump_reply_where(|k| k == kind).await;
    }

    async fn pump_reply_where(&mut self, wanted: impl Fn(RequestKind) -> bool) {
        loop {
            let event = tokio::time::timeout(WAIT, self.rx.recv())
                .await
                .expect("no reply")
                .expect("channel closed");
            let done = matches!(&event, AppEvent::Lsp(LspEvent::Reply(r)) if wanted(r.kind));
            self.fold(event);
            if done {
                return;
            }
        }
    }

    /// Tick and fold for `span`, like an idle main loop.
    pub(super) async fn idle(&mut self, span: Duration) {
        let until = Instant::now() + span;
        let mut tick = tokio::time::interval(Duration::from_millis(10));
        while Instant::now() < until {
            tokio::select! {
                Some(event) = self.rx.recv() => self.fold(event),
                _ = tick.tick() => on_tick(&mut self.app),
            }
            sync_documents(&mut self.app);
        }
    }

    pub(super) fn uri(&self, rel: &str) -> String {
        uri::file_uri(&self.vault.path().join(rel))
    }

    pub(super) fn doc_mut(&mut self) -> &mut Document {
        self.app.tabs.active_document_mut().unwrap()
    }

    pub(super) fn edit(&mut self, text: &str) {
        self.doc_mut().insert_text_in_segment(0, 0, text);
        sync_documents(&mut self.app);
    }

    /// Until the publish the fake computed for `version` (its message
    /// names the version it saw) is the one stored, stamped with it.
    pub(super) async fn pump_until_diagnostics(&mut self, uri: &str, version: i32) {
        let message = format!("v{version}");
        self.pump_until(|app| {
            app.lsp.diagnostics().get(uri).is_some_and(|d| {
                d.version == Some(version) && d.items.first().is_some_and(|i| i.message == message)
            })
        })
        .await;
    }
}
