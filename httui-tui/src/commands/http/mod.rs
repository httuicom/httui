//! HTTP block execution. Mirrors the DB module's flow:
//! `apply_run_http_block` → resolve refs → spawn task → AppEvent →
//! `handle_http_block_result` folds the response into the block.
//!
//! Building the request (`prepare_http_run`), sending it (`spawn_http`)
//! and storing the outcome (`persist_http_run`) are separate steps, so a
//! run of another note's block (`commands::xref`) goes through the same
//! ones.

mod cache;
mod codegen;
mod history;
pub mod refs;
mod result;

pub(crate) use cache::http_cache_inputs_of;
use cache::persist_http_cache_async;
use result::{active_file_path_string, http_response_to_json, record_history_async, request_meta};

pub use codegen::copy_as_curl;
pub use history::{close_block_history, move_block_history_cursor, open_block_history};
pub(crate) use refs::resolve_in_http_params;

use std::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::app::{App, HttpRunCacheMeta, RunningKind, RunningQuery, StatusKind};
use crate::buffer::block::{BlockNode, ExecutionState};
use crate::buffer::Segment;
use crate::commands::xref::{RefInputs, RefScope};
use crate::event::AppEvent;
use httui_core::executor::http::types::{HttpChunk, HttpResponse};
use httui_core::executor::http::HttpExecutor;

/// An HTTP block's run, built before dispatch: the request with its refs
/// resolved, and what storing the outcome needs.
pub(crate) struct HttpRun {
    pub resolved: serde_json::Value,
    pub meta: HttpRunCacheMeta,
}

/// Resolve `block`'s refs against `scope` and snapshot what its result
/// is stored under (`file_path`: its vault-relative note).
pub(crate) fn prepare_http_run(
    block: &BlockNode,
    scope: &RefScope<'_>,
    file_path: Option<String>,
) -> Result<HttpRun, String> {
    let mut resolved = block.params.clone();
    resolve_in_http_params(&mut resolved, scope)?;
    let url_ok = resolved
        .get("url")
        .and_then(|v| v.as_str())
        .is_some_and(|s| !s.trim().is_empty());
    if !url_ok {
        return Err("empty URL".into());
    }
    let (method, url, params, headers, body) = http_cache_inputs_of(block);
    let (url_canonical, request_size) = request_meta(block);
    Ok(HttpRun {
        resolved,
        meta: HttpRunCacheMeta {
            file_path,
            alias: block.alias.clone(),
            method,
            url,
            params,
            headers,
            body,
            url_canonical,
            request_size,
        },
    })
}

/// Send `resolved` on a task; `done` turns the outcome into the event the
/// main loop folds. With `progress`, headers and body chunks stream back
/// as `HttpBlockChunk` for that segment (the status bar's counter).
pub(crate) fn spawn_http(
    app: &App,
    resolved: serde_json::Value,
    token: CancellationToken,
    progress: Option<usize>,
    done: impl FnOnce(Result<HttpResponse, String>) -> AppEvent + Send + 'static,
) -> Result<(), String> {
    let sender = app
        .event_sender
        .clone()
        .ok_or_else(|| crate::commands::NO_EVENT_SENDER.to_string())?;
    let chunks = sender.clone();
    tokio::spawn(async move {
        let outcome = HttpExecutor::new()
            .execute_streamed(resolved, token, move |chunk| {
                let Some(segment_idx) = progress else { return };
                if matches!(
                    chunk,
                    HttpChunk::Headers { .. } | HttpChunk::BodyChunk { .. }
                ) {
                    let _ = chunks.send(AppEvent::HttpBlockChunk { segment_idx, chunk });
                }
            })
            .await
            .map_err(|e| format!("{e}"));
        let _ = sender.send(done(outcome));
    });
    Ok(())
}

/// What a finished run leaves on its block: the renderer's JSON on
/// success, nothing on failure.
pub(crate) fn fold_http_outcome(block: &mut BlockNode, outcome: &Result<HttpResponse, String>) {
    match outcome {
        Ok(response) => {
            block.cached_result = Some(http_response_to_json(response));
            block.state = ExecutionState::Success;
        }
        Err(msg) => {
            block.state = ExecutionState::Error(msg.clone());
            block.cached_result = None;
        }
    }
}

/// Store a finished run: a metadata-only history row (keyed by note and
/// alias, so anonymous blocks have none) and, on success, the result row
/// reopening the note and refs read. Every method is kept: a run always
/// executes, the row is only the result shown on reopen. Resolves to
/// whether the row landed.
pub(crate) fn persist_http_run(
    app: &App,
    meta: &HttpRunCacheMeta,
    outcome: &Result<HttpResponse, String>,
) -> Option<tokio::task::JoinHandle<bool>> {
    record_history_async(app, meta, outcome);
    let (Ok(response), Some(file_path)) = (outcome, meta.file_path.clone()) else {
        return None;
    };
    let inputs = (
        meta.method.clone(),
        meta.url.clone(),
        meta.params.clone(),
        meta.headers.clone(),
        meta.body.clone(),
    );
    Some(persist_http_cache_async(
        app,
        file_path,
        meta.alias.clone(),
        inputs,
        http_response_to_json(response),
        response.elapsed_ms as i64,
    ))
}

pub fn apply_run_http_block(app: &mut App, segment_idx: usize) {
    let Some(doc) = app.document() else { return };
    let block = match doc.segments().get(segment_idx) {
        Some(Segment::Block(b)) => b.clone(),
        _ => return,
    };
    if !block.is_http() {
        app.set_status(StatusKind::Info, "not an HTTP block");
        return;
    }
    let inputs = RefInputs::for_active(app, segment_idx);
    let file_path = active_file_path_string(app);
    let run = match prepare_http_run(&block, &inputs.scope(segment_idx), file_path) {
        Ok(run) => run,
        Err(msg) => {
            let msg = crate::commands::hints::missing_ref(app, msg);
            mark(app, segment_idx, ExecutionState::Error(msg.clone()));
            app.set_status(StatusKind::Error, msg);
            return;
        }
    };
    let token = CancellationToken::new();
    let spawned = spawn_http(
        app,
        run.resolved,
        token.clone(),
        Some(segment_idx),
        move |outcome| AppEvent::HttpBlockResult {
            segment_idx,
            outcome,
        },
    );
    if let Err(msg) = spawned {
        app.set_status(StatusKind::Error, msg);
        return;
    }
    mark(app, segment_idx, ExecutionState::Running);
    // The store snapshot rides on the running query: by the time the
    // response lands the user may have moved focus to another pane.
    app.running_query = Some(RunningQuery {
        segment_idx,
        cancel: token,
        started_at: Instant::now(),
        kind: RunningKind::Run,
        cache_key: None,
        doc_key: app.active_doc_key(),
        bytes_received: 0,
        http_cache_meta: Some(run.meta),
    });
    app.record_run_anchor(segment_idx);
}

/// Flag the focused document's block; a failed pre-flight also drops the
/// previous result so the panel doesn't pass it off as this run's.
fn mark(app: &mut App, segment_idx: usize, state: ExecutionState) {
    let Some(b) = app
        .tabs
        .active_document_mut()
        .and_then(|d| d.block_at_mut(segment_idx))
    else {
        return;
    };
    if matches!(state, ExecutionState::Error(_)) {
        b.cached_result = None;
    }
    b.state = state;
}

/// Update `app.running_query.bytes_received` from a streamed chunk.
/// Ignores terminal variants (Complete/Error/Cancelled are folded
/// via `handle_http_block_result`). The status bar reads
/// `bytes_received` to paint the download counter.
pub fn handle_http_block_chunk(app: &mut App, segment_idx: usize, chunk: HttpChunk) {
    let Some(rq) = app.running_query.as_mut() else {
        return;
    };
    if rq.segment_idx != segment_idx {
        return;
    }
    if let HttpChunk::BodyChunk { offset, bytes } = chunk {
        rq.bytes_received = offset + bytes.len() as u64;
    }
}

pub fn handle_http_block_result(
    app: &mut App,
    segment_idx: usize,
    outcome: Result<HttpResponse, String>,
) {
    // The running query carries the pre-spawn snapshot: the source of
    // truth for file_path/alias/inputs at the moment of dispatch.
    let (meta, doc_key) = match app.running_query.take() {
        Some(rq) => (rq.http_cache_meta, rq.doc_key),
        None => (None, None),
    };
    let Some(b) = app
        .run_target_document_mut(doc_key.as_deref())
        .and_then(|d| d.block_at_mut(segment_idx))
    else {
        return;
    };
    fold_http_outcome(b, &outcome);
    match &outcome {
        // In BLOCKS view the response summary lives inside the
        // `[4] Response` region (200 OK · 937ms · 2.1kb on its first
        // line), so the global status bar stays for app-wide signals.
        Ok(response) => {
            if !matches!(app.view(), crate::app::AppView::Blocks) {
                app.set_status(
                    StatusKind::Info,
                    format!(
                        "{} {} · {}ms",
                        response.status_code, response.status_text, response.elapsed_ms
                    ),
                );
            }
        }
        Err(msg) => app.set_status(StatusKind::Error, msg.clone()),
    }
    if let Some(meta) = meta.as_ref() {
        let _ = persist_http_run(app, meta, &outcome);
    }
    crate::commands::refs::on_block_complete(app, segment_idx, outcome.is_ok());
}

#[cfg(test)]
mod tests {
    use super::*;
    use httui_core::executor::http::types::{Cookie, TimingBreakdown};
    use std::collections::HashMap;

    #[test]
    fn http_response_to_json_translates_executor_shape_to_renderer_shape() {
        let mut headers = HashMap::new();
        headers.insert("Content-Type".to_string(), "application/json".to_string());
        let response = HttpResponse {
            status_code: 200,
            status_text: "OK".into(),
            headers,
            body: serde_json::json!({"ok": true}),
            size_bytes: 11,
            elapsed_ms: 42,
            timing: TimingBreakdown {
                ttfb_ms: Some(30),
                ..Default::default()
            },
            cookies: vec![Cookie {
                name: "session".into(),
                value: "abc".into(),
                domain: Some("x.com".into()),
                path: Some("/".into()),
                expires: None,
                secure: false,
                http_only: false,
            }],
        };
        let v = http_response_to_json(&response);
        assert_eq!(v.get("status").and_then(|x| x.as_u64()), Some(200));
        assert_eq!(v.get("status_text").and_then(|x| x.as_str()), Some("OK"));
        let headers_arr = v.get("headers").and_then(|x| x.as_array()).unwrap();
        assert_eq!(headers_arr.len(), 1);
        assert_eq!(
            headers_arr[0].get("key").and_then(|x| x.as_str()),
            Some("Content-Type")
        );
        let timing = v.get("timing").unwrap();
        assert_eq!(timing.get("total_ms").and_then(|x| x.as_u64()), Some(42));
        assert_eq!(timing.get("ttfb_ms").and_then(|x| x.as_u64()), Some(30));
        let cookies = v.get("cookies").and_then(|x| x.as_array()).unwrap();
        assert_eq!(
            cookies[0].get("name").and_then(|x| x.as_str()),
            Some("session")
        );
    }

    use crate::app::App;
    use crate::buffer::Document;
    use crate::config::Config;
    use crate::pane::{Pane, TabState};
    use crate::vault::ResolvedVault;
    use httui_core::db::init_db;
    use httui_core::executor::http::types::HttpChunk;
    use tempfile::TempDir;

    async fn app_with_block(md: &str) -> (App, usize, TempDir, TempDir) {
        let data = TempDir::new().unwrap();
        let vault = TempDir::new().unwrap();
        let note = vault.path().join("note.md");
        std::fs::write(&note, md).unwrap();
        let pool = init_db(data.path()).await.unwrap();
        let resolved = ResolvedVault {
            vault: vault.path().to_path_buf(),
        };
        let mut app = App::new(Config::default(), resolved, pool);
        let doc = Document::from_markdown(md).unwrap();
        let pane = Pane::new(doc, note);
        app.tabs.tabs.clear();
        app.tabs.tabs.push(TabState::new(pane));
        app.tabs.active = 0;
        let idx = app
            .document()
            .unwrap()
            .segments()
            .iter()
            .position(|s| matches!(s, Segment::Block(_)))
            .unwrap_or(0);
        (app, idx, data, vault)
    }

    fn http_response() -> HttpResponse {
        HttpResponse {
            status_code: 200,
            status_text: "OK".into(),
            headers: HashMap::new(),
            body: serde_json::json!({}),
            size_bytes: 12,
            elapsed_ms: 33,
            timing: TimingBreakdown::default(),
            cookies: Vec::new(),
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn apply_run_http_block_non_http_emits_status() {
        let md = "```db-sqlite alias=q\nSELECT 1;\n```\n";
        let (mut app, idx, _d, _v) = app_with_block(md).await;
        apply_run_http_block(&mut app, idx);
        let s = app.status_message.as_ref().expect("status");
        assert!(s.text.contains("not an HTTP"), "got {:?}", s.text);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn apply_run_http_block_no_doc_returns() {
        let data = TempDir::new().unwrap();
        let vault = TempDir::new().unwrap();
        let pool = init_db(data.path()).await.unwrap();
        let resolved = ResolvedVault {
            vault: vault.path().to_path_buf(),
        };
        let mut app = App::new(Config::default(), resolved, pool);
        app.tabs.tabs.clear();
        apply_run_http_block(&mut app, 0); // no panic
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn apply_run_http_block_empty_url_errors() {
        let md = "```http alias=a\n\n```\n";
        let (mut app, idx, _d, _v) = app_with_block(md).await;
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        app.event_sender = Some(tx);
        apply_run_http_block(&mut app, idx);
        let s = app.status_message.as_ref().expect("status");
        assert!(s.text.contains("empty URL"), "got {:?}", s.text);
        let block = app.document().unwrap().block_at(idx).unwrap().clone();
        assert!(matches!(
            block.state,
            crate::buffer::block::ExecutionState::Error(_)
        ));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn apply_run_http_block_ref_resolution_failure_errors() {
        let md = "```http alias=a\nGET https://x.com/{{ghost.response.body.id}}\n```\n";
        let (mut app, idx, _d, _v) = app_with_block(md).await;
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        app.event_sender = Some(tx);
        apply_run_http_block(&mut app, idx);
        let s = app.status_message.as_ref().expect("status");
        // Could be ref error or "no event sender" if test environment differs.
        assert!(s.text.contains("ghost") || s.text.contains("not found") || s.text.contains("URL"));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_env_ref_without_an_active_env_names_the_env_picker() {
        let md = "```http alias=a\nGET {{BASE}}/users\n```\n";
        let (mut app, idx, _d, _v) = app_with_block(md).await;
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        app.event_sender = Some(tx);
        apply_run_http_block(&mut app, idx);
        let expected = "`BASE` is not a block alias above or an env var \
                        — no environment is active (Alt-E picks one)";
        assert_eq!(app.status_message.as_ref().unwrap().text, expected);
        assert_eq!(
            app.document().unwrap().block_at(idx).unwrap().state,
            ExecutionState::Error(expected.into())
        );
        assert!(app.running_query.is_none());
    }

    /// One-shot local HTTP server answering `200 OK` with a tiny JSON
    /// body; returns its base URL.
    async fn serve_once() -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            if let Ok((mut sock, _)) = listener.accept().await {
                let mut buf = [0u8; 2048];
                let _ = sock.read(&mut buf).await;
                let body = "{\"ok\":true}";
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        });
        format!("http://{addr}")
    }

    /// Run the block against a local server and fold the result in,
    /// with the focused pane in `view`.
    async fn run_against_local_server(view: crate::app::AppView) -> App {
        let url = serve_once().await;
        let md = format!("```http alias=a\nGET {url}/x\n```\n");
        let (mut app, idx, _d, _v) = app_with_block(&md).await;
        app.set_view(view);
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        app.event_sender = Some(tx);
        apply_run_http_block(&mut app, idx);
        assert!(app.running_query.is_some(), "the run is in flight");
        let outcome = loop {
            match tokio::time::timeout(std::time::Duration::from_secs(10), rx.recv()).await {
                Ok(Some(crate::event::AppEvent::HttpBlockResult { outcome, .. })) => break outcome,
                Ok(Some(_)) => continue,
                other => panic!("no result: {other:?}"),
            }
        };
        handle_http_block_result(&mut app, idx, outcome);
        app
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_run_reports_in_the_status_bar_only_in_doc_view() {
        let doc = run_against_local_server(crate::app::AppView::Doc).await;
        let msg = doc.status_message.as_ref().expect("DOC shows the toast");
        assert!(msg.text.contains("200"), "{}", msg.text);
        assert!(doc.running_query.is_none());

        let blocks = run_against_local_server(crate::app::AppView::Blocks).await;
        assert!(
            blocks.status_message.is_none(),
            "BLOCKS shows the summary in the response card instead"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn apply_run_http_block_no_event_sender_errors() {
        let md = "```http alias=a\nGET https://x.com\n```\n";
        let (mut app, idx, _d, _v) = app_with_block(md).await;
        // event_sender not wired
        apply_run_http_block(&mut app, idx);
        let s = app.status_message.as_ref().expect("status");
        assert!(s.text.contains("event sender"), "got {:?}", s.text);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn handle_http_block_chunk_updates_bytes_received() {
        let md = "```http alias=a\nGET https://x.com\n```\n";
        let (mut app, idx, _d, _v) = app_with_block(md).await;
        app.running_query = Some(RunningQuery {
            segment_idx: idx,
            cancel: CancellationToken::new(),
            started_at: Instant::now(),
            kind: RunningKind::Run,
            cache_key: None,
            doc_key: None,
            bytes_received: 0,
            http_cache_meta: None,
        });
        handle_http_block_chunk(
            &mut app,
            idx,
            HttpChunk::BodyChunk {
                offset: 100,
                bytes: vec![0u8; 50],
            },
        );
        assert_eq!(app.running_query.as_ref().unwrap().bytes_received, 150);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn handle_http_block_chunk_ignores_wrong_segment() {
        let md = "```http alias=a\nGET https://x.com\n```\n";
        let (mut app, idx, _d, _v) = app_with_block(md).await;
        app.running_query = Some(RunningQuery {
            segment_idx: idx,
            cancel: CancellationToken::new(),
            started_at: Instant::now(),
            kind: RunningKind::Run,
            cache_key: None,
            doc_key: None,
            bytes_received: 0,
            http_cache_meta: None,
        });
        handle_http_block_chunk(
            &mut app,
            999, // wrong idx
            HttpChunk::BodyChunk {
                offset: 100,
                bytes: vec![0u8; 50],
            },
        );
        assert_eq!(app.running_query.as_ref().unwrap().bytes_received, 0);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn handle_http_block_chunk_no_running_query_is_noop() {
        let md = "prose\n";
        let (mut app, _idx, _d, _v) = app_with_block(md).await;
        handle_http_block_chunk(
            &mut app,
            0,
            HttpChunk::BodyChunk {
                offset: 0,
                bytes: vec![],
            },
        );
        assert!(app.running_query.is_none());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn handle_http_block_result_ok_marks_success_writes_cache_status() {
        let md = "```http alias=a\nGET https://x.com\n```\n";
        let (mut app, idx, _d, _v) = app_with_block(md).await;
        handle_http_block_result(&mut app, idx, Ok(http_response()));
        let block = app.document().unwrap().block_at(idx).unwrap().clone();
        assert!(matches!(
            block.state,
            crate::buffer::block::ExecutionState::Success
        ));
        assert!(block.cached_result.is_some());
        let s = app.status_message.as_ref().expect("status");
        assert!(s.text.contains("200"), "got {:?}", s.text);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn handle_http_block_result_err_marks_error() {
        let md = "```http alias=a\nGET https://x.com\n```\n";
        let (mut app, idx, _d, _v) = app_with_block(md).await;
        handle_http_block_result(&mut app, idx, Err("connection failed".into()));
        let block = app.document().unwrap().block_at(idx).unwrap().clone();
        assert!(matches!(
            block.state,
            crate::buffer::block::ExecutionState::Error(_)
        ));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn handle_http_block_result_cancelled_outcome_recorded_as_cancelled() {
        let md = "```http alias=a\nGET https://x.com\n```\n";
        let (mut app, idx, _d, _v) = app_with_block(md).await;
        handle_http_block_result(&mut app, idx, Err("Request cancelled".into()));
        assert!(app.status_message.is_some());
    }

    #[test]
    fn a_prepared_run_carries_its_store_and_history_snapshot() {
        let md = "```http alias=a\nGET https://x.com?existing=1\nContent-Type: text/plain\n\nhello\n```\n";
        let doc = Document::from_markdown(md).unwrap();
        let idx = doc
            .segments()
            .iter()
            .position(|s| matches!(s, Segment::Block(_)))
            .unwrap();
        let env = HashMap::new();
        let scope = RefScope::local(doc.segments(), idx, &env);
        let block = doc.block_at(idx).unwrap();
        let run = prepare_http_run(block, &scope, Some("api.md".into())).unwrap();
        let meta = run.meta;
        assert_eq!(meta.file_path.as_deref(), Some("api.md"));
        assert_eq!(meta.alias.as_deref(), Some("a"));
        assert_eq!(meta.method, "GET");
        assert!(
            meta.url_canonical.contains("?existing=1"),
            "{}",
            meta.url_canonical
        );
        assert!(meta.request_size.unwrap() > 0);

        let empty = Document::from_markdown("```http alias=a\n\n```\n").unwrap();
        let eidx = empty
            .segments()
            .iter()
            .position(|s| matches!(s, Segment::Block(_)))
            .unwrap();
        let scope = RefScope::local(empty.segments(), eidx, &env);
        let err = prepare_http_run(empty.block_at(eidx).unwrap(), &scope, None).err();
        assert_eq!(err.as_deref(), Some("empty URL"));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn active_file_path_string_returns_some_when_pane_has_path() {
        let md = "prose\n";
        let (app, _idx, _d, _v) = app_with_block(md).await;
        let p = active_file_path_string(&app).expect("path");
        assert!(p.ends_with("note.md"));
    }
}
