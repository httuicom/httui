//! The host against the fake server in `fake_server.rs`, driven the way
//! `main_loop` drives it: fold `AppEvent::Lsp`, tick, sync.

use std::time::Duration;

use httui_core::lsp::{LspCommand, LspError, ServerEvent};
use serde_json::{json, Value};
use tempfile::TempDir;
use tokio::sync::mpsc;
use tokio::time::Instant;

use super::fake_server::{FakeServer, WAIT};
use super::*;
use crate::app::{App, AppView, StatusKind};
use crate::buffer::{Cursor, Document, Segment};
use crate::config::Config;
use crate::event::AppEvent;
use crate::vault::ResolvedVault;

async fn app_over(files: &[(&str, &str)]) -> (App, TempDir, TempDir) {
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

fn fast_backoff(max_restarts: u32) -> Backoff {
    Backoff {
        initial: Duration::from_millis(10),
        max: Duration::from_millis(40),
        max_restarts,
        stable_after: Duration::from_secs(600),
        init_timeout: Duration::from_secs(10),
    }
}

fn spans_text(app: &App) -> String {
    crate::ui::lsp_status::lsp_spans(app)
        .iter()
        .map(|s| s.content.as_ref())
        .collect()
}

struct Harness {
    app: App,
    rx: mpsc::UnboundedReceiver<AppEvent>,
    server: FakeServer,
    vault: TempDir,
    _data: TempDir,
}

impl Harness {
    async fn start(files: &[(&str, &str)], mode: &str, max_restarts: u32) -> Self {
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

    async fn ready(files: &[(&str, &str)]) -> Self {
        let mut h = Self::start(files, "normal", 3).await;
        h.pump_until(|app| app.lsp.is_ready()).await;
        h
    }

    fn fold(&mut self, event: AppEvent) {
        if let AppEvent::Lsp(event) = event {
            handle_event(&mut self.app, event);
        }
    }

    async fn pump_until(&mut self, done: impl Fn(&App) -> bool) {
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

    /// Fold events until one request reply has been handled.
    async fn pump_reply(&mut self) {
        loop {
            let event = tokio::time::timeout(WAIT, self.rx.recv())
                .await
                .expect("no reply")
                .expect("channel closed");
            let is_reply = matches!(event, AppEvent::Lsp(LspEvent::Reply(_)));
            self.fold(event);
            if is_reply {
                return;
            }
        }
    }

    fn uri(&self, rel: &str) -> String {
        uri::file_uri(&self.vault.path().join(rel))
    }

    fn doc_mut(&mut self) -> &mut Document {
        self.app.tabs.active_document_mut().unwrap()
    }

    fn edit(&mut self, text: &str) {
        self.doc_mut().insert_text_in_segment(0, 0, text);
        sync_documents(&mut self.app);
    }

    /// Until the publish the fake computed for `version` (its message
    /// names the version it saw) is the one stored, stamped with it.
    async fn pump_until_diagnostics(&mut self, uri: &str, version: i32) {
        let message = format!("v{version}");
        self.pump_until(|app| {
            app.lsp.diagnostics().get(uri).is_some_and(|d| {
                d.version == Some(version) && d.items.first().is_some_and(|i| i.message == message)
            })
        })
        .await;
    }
}

fn change_texts(messages: &[Value]) -> Vec<(i64, String)> {
    messages
        .iter()
        .filter(|m| m["method"] == "textDocument/didChange")
        .map(|m| {
            let p = &m["params"];
            (
                p["textDocument"]["version"].as_i64().unwrap(),
                p["contentChanges"][0]["text"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn handshake_announces_capabilities_then_opens_the_note() {
    let h = Harness::ready(&[("note.md", "# Title\n\nhéllo 🎉\n")]).await;
    assert_eq!(h.app.lsp.legend().token_types, ["httui.alias", "keyword"]);
    assert_eq!(spans_text(&h.app), "", "no chip once ready");
    let got = h
        .server
        .wait_for(|m| m.iter().any(|m| m["method"] == "textDocument/didOpen"))
        .await;
    let methods: Vec<&str> = got.iter().filter_map(|m| m["method"].as_str()).collect();
    assert_eq!(
        methods[..3],
        ["initialize", "initialized", "textDocument/didOpen"]
    );
    let init = &got[0]["params"];
    assert_eq!(init["rootUri"], uri::file_uri(h.vault.path()));
    let types = init["capabilities"]["textDocument"]["semanticTokens"]["tokenTypes"]
        .as_array()
        .unwrap();
    assert!(types.contains(&json!("httui.http_method")));
    let open = &got[2]["params"]["textDocument"];
    assert_eq!(open["uri"], h.uri("note.md"));
    assert_eq!(open["text"], "# Title\n\nhéllo 🎉\n");
    assert_eq!(open["version"], 1);
    assert_eq!(open["languageId"], "markdown");
}

#[tokio::test(flavor = "multi_thread")]
async fn each_edit_sends_one_full_change_with_a_new_version() {
    let src = "intro\n\n```http alias=a\nGET https://a.com\n```\n";
    let mut h = Harness::ready(&[("note.md", src)]).await;
    h.edit("X");
    sync_documents(&mut h.app);
    let block = h.doc_mut().segments().iter().position(Segment::is_block);
    let block = block.unwrap();
    h.doc_mut().set_cursor(Cursor::InBlock {
        segment_idx: block,
        offset: "```http alias=a\nGET".len(),
    });
    h.doc_mut().insert_char_at_cursor('S');
    sync_documents(&mut h.app);
    let got = h.server.wait_for(|m| change_texts(m).len() >= 2).await;
    assert_eq!(
        change_texts(&got),
        [
            (2, format!("X{src}")),
            (3, format!("X{}", src.replace("GET", "GETS"))),
        ]
    );
    assert_eq!(h.app.lsp.doc(&h.uri("note.md")).unwrap().version, 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_focused_pane_decides_the_text_of_a_note_shown_twice() {
    let mut h = Harness::ready(&[("note.md", "abc\n")]).await;
    let clone = h.app.active_pane().unwrap().snapshot_clone();
    let tab = h.app.active_tab_mut().unwrap();
    tab.split(crate::pane::SplitDir::Vertical, clone);
    h.edit("focused ");
    let got = h.server.wait_for(|m| !change_texts(m).is_empty()).await;
    assert_eq!(change_texts(&got), [(2, "focused abc\n".to_string())]);
}

#[tokio::test(flavor = "multi_thread")]
async fn published_diagnostics_reach_the_store_the_cursor_and_the_status_bar() {
    let mut h = Harness::ready(&[("note.md", "abcdef\nsecond\n")]).await;
    let uri = h.uri("note.md");
    h.pump_until_diagnostics(&uri, 1).await;
    assert_eq!(
        h.app.lsp.diagnostics().get(&uri).unwrap().items[0].message,
        "v1"
    );

    h.doc_mut().set_cursor(Cursor::InProse {
        segment_idx: 0,
        offset: 2,
    });
    assert_eq!(
        cursor_target(&h.app),
        Some((uri.clone(), Position::new(0, 2)))
    );
    assert_eq!(cursor_diagnostic(&h.app).unwrap().message, "v1");
    assert!(spans_text(&h.app).contains("● v1"));

    h.doc_mut().set_cursor(Cursor::InProse {
        segment_idx: 0,
        offset: 9,
    });
    assert!(cursor_diagnostic(&h.app).is_none(), "line 1 has none");

    h.edit("Z");
    h.pump_until_diagnostics(&uri, 2).await;
    assert_eq!(
        h.app.lsp.diagnostics().get(&uri).unwrap().items[0].message,
        "v2"
    );

    h.app.set_view(AppView::Blocks);
    h.doc_mut().set_cursor(Cursor::InProse {
        segment_idx: 0,
        offset: 1,
    });
    assert!(
        cursor_diagnostic(&h.app).is_none(),
        "BLOCKS panes show none"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn completion_hover_and_tokens_round_trip_as_app_events() {
    let mut h = Harness::ready(&[("note.md", "{{req}}\n")]).await;
    let uri = h.uri("note.md");
    h.doc_mut().set_cursor(Cursor::InProse {
        segment_idx: 0,
        offset: 3,
    });

    let ticket = request_completion(&mut h.app).unwrap();
    h.pump_until(|app| app.lsp.results().completion.is_some())
        .await;
    let completion = h.app.lsp.results().completion.clone().unwrap();
    assert_eq!((completion.ticket, completion.version), (ticket, 1));
    assert_eq!(completion.uri, uri);
    assert_eq!(completion.value[0].label, "req1");
    assert_eq!(completion.value[0].kind, Some(6));
    let sent = h.server.received_method("textDocument/completion");
    assert_eq!(
        sent[0]["params"]["position"],
        json!({"line": 0, "character": 3})
    );

    request_hover(&mut h.app).unwrap();
    h.pump_until(|app| app.lsp.results().hover.is_some()).await;
    let hover = h.app.lsp.results().hover.clone().unwrap();
    assert_eq!(hover.value.unwrap().contents, "**hover**");

    h.app.lsp.semantic_tokens_full(&uri).unwrap();
    h.pump_until(|app| app.lsp.results().semantic_tokens.contains_key(&uri))
        .await;
    let tokens = &h.app.lsp.results().semantic_tokens[&uri].value;
    assert_eq!(tokens[0].token_type, "httui.alias");
    assert_eq!(tokens[0].modifiers, ["unresolved"]);
    assert_eq!(tokens[0].length, 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reply_for_an_older_version_is_dropped() {
    let mut h = Harness::ready(&[("note.md", "abc\n")]).await;
    request_completion(&mut h.app).unwrap();
    h.edit("Z");
    h.pump_reply().await;
    assert!(h.app.lsp.results().completion.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn foreign_failed_or_stale_events_change_nothing() {
    let mut h = Harness::ready(&[("note.md", "abc\n")]).await;
    let uri = h.uri("note.md");
    let generation = h.app.lsp.generation();
    let reply = |generation, outcome| {
        LspEvent::Reply(Reply {
            generation,
            ticket: 1,
            kind: RequestKind::Completion,
            uri: uri.clone(),
            version: 1,
            outcome,
        })
    };
    handle_event(&mut h.app, reply(99, Ok(json!([{"label": "x"}]))));
    handle_event(&mut h.app, reply(generation, Err("boom".into())));
    assert!(h.app.lsp.results().completion.is_none());

    let server = |generation, event| LspEvent::Server { generation, event };
    handle_event(
        &mut h.app,
        server(99, ServerEvent::Exit(Default::default())),
    );
    handle_event(
        &mut h.app,
        LspEvent::Initialized {
            generation,
            outcome: Ok(json!({})),
        },
    );
    let note = |method: &str, params| ServerEvent::Notification {
        method: method.into(),
        params,
    };
    handle_event(
        &mut h.app,
        server(
            generation,
            note("window/logMessage", json!({"message": "hi"})),
        ),
    );
    handle_event(
        &mut h.app,
        server(generation, ServerEvent::Error(LspError::NotRunning)),
    );
    let closed = json!({"uri": "file:///closed.md", "diagnostics": []});
    handle_event(
        &mut h.app,
        server(generation, note("textDocument/publishDiagnostics", closed)),
    );
    handle_event(
        &mut h.app,
        server(
            generation,
            note("textDocument/publishDiagnostics", json!(1)),
        ),
    );
    assert!(h.app.lsp.is_ready());
    assert!(h.app.lsp.diagnostics().get("file:///closed.md").is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_note_no_pane_holds_is_closed_and_forgotten() {
    let mut h = Harness::ready(&[("note.md", "abc\n")]).await;
    let uri = h.uri("note.md");
    h.pump_until_diagnostics(&uri, 1).await;
    h.app.lsp.semantic_tokens_full(&uri).unwrap();
    h.pump_until(|app| app.lsp.results().semantic_tokens.contains_key(&uri))
        .await;
    h.app.active_pane_mut().unwrap().document = None;
    sync_documents(&mut h.app);
    assert!(h.app.lsp.doc(&uri).is_none());
    assert!(h.app.lsp.diagnostics().get(&uri).is_none());
    assert!(h.app.lsp.results().semantic_tokens.is_empty());
    let got = h
        .server
        .wait_for(|m| m.iter().any(|m| m["method"] == "textDocument/didClose"))
        .await;
    let close = got
        .iter()
        .find(|m| m["method"] == "textDocument/didClose")
        .unwrap();
    assert_eq!(close["params"]["textDocument"]["uri"], uri);
}

#[tokio::test(flavor = "multi_thread")]
async fn server_requests_are_answered() {
    let mut h = Harness::ready(&[("note.md", "abc\n")]).await;
    h.edit("__ask__");
    // The fake sends its request right before the publish for v2.
    let uri = h.uri("note.md");
    h.pump_until_diagnostics(&uri, 2).await;
    let got = h
        .server
        .wait_for(|m| m.iter().any(|m| m["id"] == "srv-1"))
        .await;
    let answer = got.iter().find(|m| m["id"] == "srv-1").unwrap();
    assert_eq!(answer["result"], json!([null]));
}

#[tokio::test(flavor = "multi_thread")]
async fn persisted_results_send_httui_refresh() {
    let h = Harness::ready(&[("note.md", "abc\n")]).await;
    let saved = crate::commands::db::save_db_cache_async(
        h.app.pool_manager.app_pool().clone(),
        "note.md".into(),
        "hash".into(),
        Some("q".into()),
        json!({"results": []}),
        1,
        &[],
    );
    refresh_after(saved, h.app.lsp.refresh_handle());
    let got = h
        .server
        .wait_for(|m| m.iter().any(|m| m["method"] == "httui/refresh"))
        .await;
    assert!(got.iter().any(|m| m["method"] == "httui/refresh"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_crashed_server_is_respawned_and_its_documents_reopened() {
    let mut h = Harness::ready(&[("note.md", "abc\n")]).await;
    assert_eq!(h.app.lsp.generation(), 1);
    h.edit("__die__");
    h.pump_until(|app| app.lsp.status() == &LspStatus::Restarting)
        .await;
    assert!(spans_text(&h.app).contains("lsp: restarting"));
    h.pump_until(|app| app.lsp.is_ready() && app.lsp.generation() == 2)
        .await;
    let got = h
        .server
        .wait_for(|m| {
            m.iter()
                .filter(|m| m["method"] == "textDocument/didOpen")
                .count()
                == 2
        })
        .await;
    let reopened = got
        .iter()
        .filter(|m| m["method"] == "textDocument/didOpen")
        .nth(1)
        .unwrap();
    assert_eq!(reopened["params"]["textDocument"]["text"], "__die__abc\n");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_keeps_crashing_is_given_up_with_one_message() {
    let mut h = Harness::start(&[("note.md", "abc\n")], "crash", 2).await;
    h.pump_until(|app| matches!(app.lsp.status(), LspStatus::Failed(_)))
        .await;
    assert_eq!(h.app.lsp.generation(), 3, "first run plus two respawns");
    let message = h.app.status_message.clone().unwrap();
    assert_eq!(message.kind, StatusKind::Error);
    assert!(message.text.contains("keeps crashing"), "{}", message.text);
    tokio::time::sleep(Duration::from_millis(60)).await;
    on_tick(&mut h.app);
    assert_eq!(h.app.lsp.generation(), 3, "no respawn after giving up");
    assert!(spans_text(&h.app).contains("lsp: failed"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_initialize_counts_as_a_crash() {
    let mut h = Harness::start(&[("note.md", "abc\n")], "initfail", 0).await;
    assert!(spans_text(&h.app).contains("lsp: starting"));
    h.pump_until(|app| matches!(app.lsp.status(), LspStatus::Failed(_)))
        .await;
    let LspStatus::Failed(reason) = h.app.lsp.status() else {
        unreachable!()
    };
    assert!(reason.contains("initialize failed"), "{reason}");
}

#[tokio::test(flavor = "multi_thread")]
async fn shutdown_runs_the_handshake_and_never_respawns() {
    let mut h = Harness::ready(&[("note.md", "abc\n")]).await;
    h.app.lsp.shutdown(Duration::from_secs(2)).await;
    assert_eq!(h.app.lsp.status(), &LspStatus::Off);
    let got = h
        .server
        .wait_for(|m| m.iter().any(|m| m["method"] == "exit"))
        .await;
    assert!(got.iter().any(|m| m["method"] == "shutdown"));
    while let Ok(Some(event)) = tokio::time::timeout(Duration::from_millis(200), h.rx.recv()).await
    {
        h.fold(event);
    }
    on_tick(&mut h.app);
    assert_eq!(h.app.lsp.status(), &LspStatus::Off);
    assert_eq!(h.app.lsp.generation(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_missing_binary_only_shows_the_not_found_chip() {
    let (mut app, _data, _vault) = app_over(&[("note.md", "abc\n")]).await;
    let (tx, _rx) = mpsc::unbounded_channel();
    let launch = Launch {
        command: LspCommand::new("/nonexistent/httui-lsp"),
        root_uri: None,
        backoff: Backoff::default(),
    };
    start_with(&mut app, launch, tx);
    assert_eq!(app.lsp.status(), &LspStatus::NotFound);
    assert!(app.status_message.is_none());
    assert!(spans_text(&app).contains("lsp: not found"));
    on_tick(&mut app);
    assert_eq!(app.lsp.generation(), 1);
    assert_eq!(request_completion(&mut app), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_binary_that_cannot_run_fails_once_with_a_message() {
    let (mut app, _data, vault) = app_over(&[]).await;
    let bin = vault.path().join("httui-lsp");
    std::fs::write(&bin, "").unwrap();
    let (tx, _rx) = mpsc::unbounded_channel();
    let launch = Launch {
        command: LspCommand::new(&bin),
        root_uri: None,
        backoff: Backoff::default(),
    };
    start_with(&mut app, launch, tx);
    assert!(matches!(app.lsp.status(), LspStatus::Failed(_)));
    let message = app.status_message.unwrap();
    assert!(message.text.contains("language server unavailable"));
}

#[tokio::test(flavor = "multi_thread")]
async fn production_start_resolves_a_binary_or_reports_it_missing() {
    let (mut app, _data, _vault) = app_over(&[]).await;
    let (tx, _rx) = mpsc::unbounded_channel();
    start(&mut app, tx);
    assert_ne!(app.lsp.status(), &LspStatus::Off);
    app.lsp.shutdown(Duration::from_millis(200)).await;
}

/// Run with `HTTUI_LSP_BIN=<path> cargo test -p httui-tui -- --ignored real_server`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a real httui-lsp (HTTUI_LSP_BIN or PATH)"]
async fn real_server_registers_httui_kinds_and_answers() {
    let note = "```http alias=a\nGET https://x.test/{{nope.response.body.id}}\n```\n";
    let (mut app, data, vault) = app_over(&[("note.md", note)]).await;
    let (tx, mut rx) = mpsc::unbounded_channel();
    app.event_sender = Some(tx.clone());
    let db = data.path().join("notes.db");
    start_with(&mut app, Launch::for_app(&db, None), tx);
    let uri = uri::file_uri(&vault.path().join("note.md"));
    let deadline = Instant::now() + WAIT;
    while app.lsp.diagnostics().get(&uri).is_none() {
        assert!(Instant::now() < deadline, "{:?}", app.lsp.status());
        if let Ok(Some(AppEvent::Lsp(event))) =
            tokio::time::timeout(Duration::from_millis(50), rx.recv()).await
        {
            handle_event(&mut app, event);
        }
    }
    assert!(app
        .lsp
        .legend()
        .token_types
        .contains(&"httui.alias".to_string()));
    app.lsp.semantic_tokens_full(&uri).unwrap();
    while !app.lsp.results().semantic_tokens.contains_key(&uri) {
        assert!(Instant::now() < deadline);
        if let Some(AppEvent::Lsp(event)) = rx.recv().await {
            handle_event(&mut app, event);
        }
    }
    let tokens = &app.lsp.results().semantic_tokens[&uri].value;
    assert!(tokens.iter().any(|t| t.token_type == "httui.alias"));
    app.lsp.shutdown(Duration::from_secs(1)).await;
}
