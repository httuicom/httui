//! DB block run pipeline: executor params, summary, and the apply→inner→spawn chain.
//!
//! Building the run (`prepare_db_run`) and sending it (`spawn_db_task`)
//! are separate steps, so a run of another note's block
//! (`commands::xref`) goes through the same ones.

use tokio_util::sync::CancellationToken;

use crate::app::{App, StatusKind};
use crate::buffer::block::{BlockNode, ExecutionState};
use crate::buffer::Segment;
use crate::commands::xref::{RefInputs, RefScope};
use crate::event::AppEvent;
use httui_core::executor::db::types::DbResponse;

use super::{
    compute_db_cache_hash, is_unscoped_destructive, is_writing_query, resolve_block_refs,
    resolve_connection_id, writing_statement_verb,
};

// ───────────── executor params + response summary ─────────────

/// Assemble the JSON `serde_json::Value` that `DbExecutor`
/// deserializes into its `DbParams`. Pure function — extracted from
/// `spawn_db_query` so it's testable in isolation. Stays in lockstep
/// with `httui_core::executor::db::DbParams`: any new field there
/// has to be threaded through here.
pub fn build_db_executor_params(
    connection_id: &str,
    query: &str,
    bind_values: &[serde_json::Value],
    offset: u64,
    limit: u64,
    timeout_ms: Option<u64>,
    session_override: Option<&crate::session_overrides::ConnectionOverride>,
) -> serde_json::Value {
    serde_json::json!({
        "connection_id": connection_id,
        "query": query,
        "bind_values": bind_values,
        "offset": offset,
        "fetch_size": limit,
        // `timeout_ms` is `Option<u64>`; serde maps `None` → `null`
        // → executor's `Option<u64>` deserializes back to `None`,
        // which falls through to the connection's default timeout
        // and ultimately the 30 s fallback in `execute_with_cancel`.
        "timeout_ms": timeout_ms,
        // `None` ⇒ both fields serialize as `null` and the executor
        // leaves `HostPortOverride` unset (base pool, untouched).
        "session_host_override": session_override.and_then(|o| o.host.clone()),
        "session_port_override": session_override.and_then(|o| o.port).map(|p| p as i64),
    })
}

/// Compact one-liner for the status bar: `5 rows · 12ms` /
/// `mutation: 3 affected · 8ms` / `error: …`. Multi-statement
/// queries get a `(+N more)` suffix so users know the renderer is
/// only surfacing `results[0]` for now (ships tabs).
pub fn summarize_db_response(resp: &httui_core::executor::db::types::DbResponse) -> String {
    use httui_core::executor::db::types::DbResult;
    let elapsed = resp.stats.elapsed_ms;
    let extras = match resp.results.len() {
        0 | 1 => String::new(),
        n => format!(" (+{} more)", n - 1),
    };
    if let Some(first) = resp.results.first() {
        match first {
            DbResult::Select { rows, has_more, .. } => {
                let suffix = if *has_more { "+" } else { "" };
                format!("{}{} rows · {}ms{}", rows.len(), suffix, elapsed, extras)
            }
            DbResult::Mutation { rows_affected } => {
                format!("{} affected · {}ms{}", rows_affected, elapsed, extras)
            }
            DbResult::Error {
                message,
                line,
                column,
            } => {
                // Append `at L:C` when the executor enriched the
                // error with positional info (Postgres always; MySQL
                // when the parser produced one). Same suffix the
                // renderer's `db_summary` paints inside the block.
                let pos = line
                    .map(|l| format!(" at {l}:{}", column.unwrap_or(1)))
                    .unwrap_or_default();
                format!("error: {message}{pos}{extras}")
            }
        }
    } else {
        format!("ok · {}ms", elapsed)
    }
}

// ───────────── block execution (`r` in normal) ─────────────

/// Run the block at the cursor. Phase 1 only handles `db` / `db-*`
/// blocks — everything else surfaces a status hint and bails. The
/// query runs in a `tokio::spawn` task so the UI stays responsive
/// (and `Ctrl-C` can cancel it via the stored `CancellationToken`).
/// When the task finishes it pushes an `AppEvent::DbBlockResult`
/// back to the main loop, which folds the outcome into the block
/// via `handle_db_block_result`.
pub fn apply_run_block(app: &mut App) {
    crate::commands::refs::apply_run_block(app);
}

/// A DB block's run, resolved before dispatch.
pub(crate) struct DbRun {
    pub connection_id: String,
    /// The SQL as written (or the override), refs unresolved: what the
    /// gates read and the cache hash covers.
    pub raw_query: String,
    /// `raw_query` with every ref turned into a `?` bind.
    pub query: String,
    pub bind_values: Vec<serde_json::Value>,
    pub limit: u64,
    pub timeout_ms: Option<u64>,
}

/// Why a DB run can't start. `mark` also flags the block: a ref or a
/// connection that doesn't resolve, as opposed to a block missing its
/// connection or SQL, which the status line alone explains.
pub(crate) struct DbRunError {
    pub msg: String,
    pub mark: bool,
}

/// Resolve `block`'s connection and refs (against `scope`) into the run
/// the executor gets. `query_override` replaces the SQL sent while the
/// block's own text stays untouched (EXPLAIN).
pub(crate) fn prepare_db_run(
    app: &App,
    block: &BlockNode,
    scope: &RefScope<'_>,
    query_override: Option<String>,
) -> Result<DbRun, DbRunError> {
    let fail = |msg: String, mark: bool| DbRunError { msg, mark };
    // The fence parser accepts both `connection` (info-string) and
    // `connection_id` (legacy JSON body); we accept either.
    let connection_raw = block
        .params
        .get("connection_id")
        .or_else(|| block.params.get("connection"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if connection_raw.is_empty() {
        return Err(fail(
            "no connection set on this block (add `connection=<id>` to the fence)".into(),
            false,
        ));
    }
    let raw_query = query_override.unwrap_or_else(|| {
        block
            .params
            .get("query")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string()
    });
    if raw_query.is_empty() {
        return Err(fail("empty SQL".into(), false));
    }
    let (query, bind_values) =
        resolve_block_refs(scope, &raw_query).map_err(|msg| fail(msg, true))?;
    let store = app.connections_store.clone();
    let connection_id = tokio::task::block_in_place(|| {
        tokio::runtime::Handle::current().block_on(resolve_connection_id(&store, &connection_raw))
    })
    .map_err(|msg| fail(msg, true))?;
    Ok(DbRun {
        connection_id,
        raw_query,
        query,
        bind_values,
        limit: block
            .params
            .get("limit")
            .and_then(|v| v.as_u64())
            .unwrap_or(100),
        // Per-query timeout opt-in via `timeout=` (parser writes
        // `timeout_ms`). `None` → the connection's default, then 30s.
        timeout_ms: block.params.get("timeout_ms").and_then(|v| v.as_u64()),
    })
}

/// Run the DB block at `segment_idx`. Shared entry for the
/// cursor-based `r` keypress, the confirm-modal `y`, and `<C-x>`.
/// The `force_unscoped` flag bypasses the unscoped-destructive gate
/// once — set only when the user explicitly confirmed the run, or
/// when the call is internal (EXPLAIN doesn't actually mutate).
/// `query_override` lets callers (currently `run_explain`) substitute
/// the SQL that's actually sent to the executor while keeping the
/// block's `params["query"]` text untouched.
///
/// `as_explain` re-routes the run as an EXPLAIN side-channel:
/// - skips the read-only gate (EXPLAIN is read-only by definition),
/// - skips the unscoped-destructive confirm (EXPLAIN doesn't mutate),
/// - skips the cache (EXPLAIN output is dialect-specific and small —
///   not worth poisoning the main cache slot),
/// - leaves `block.state` and `block.cached_result.results` untouched
///   so the block keeps showing whatever the last `r` produced,
/// - tags the spawn `RunningKind::Explain` so the result handler
///   merges into `cached_result["plan"]` and auto-switches to the
///   Plan tab.
pub fn run_db_block_inner(
    app: &mut App,
    segment_idx: usize,
    force_unscoped: bool,
    query_override: Option<String>,
    as_explain: bool,
) {
    let Some(doc) = app.document() else { return };
    // Snapshot the block so we can release the immutable doc borrow
    // before mutating later.
    let block = match doc.segments().get(segment_idx) {
        Some(Segment::Block(b)) => b.clone(),
        _ => return,
    };

    if !block.is_db() {
        app.set_status(
            StatusKind::Info,
            format!("`{}` blocks aren't runnable yet", block.block_type),
        );
        return;
    }

    // Pre-flight resolves env vars + block refs + connection name.
    // These are fast (in-memory + a couple of SQLite reads) so we
    // keep them on the dispatch thread; only the actual query goes
    // async. If any pre-flight step fails the run never spawns —
    // surface the error and bail.
    let inputs = RefInputs::for_active(app, segment_idx);
    let run = match prepare_db_run(app, &block, &inputs.scope(segment_idx), query_override) {
        Ok(run) => run,
        Err(e) => {
            let msg = crate::commands::hints::missing_ref(app, e.msg);
            if e.mark {
                fail_block(app, segment_idx, &msg);
            }
            app.set_status(StatusKind::Error, msg);
            return;
        }
    };

    // Read-only gate: when the connection is flagged `is_readonly`,
    // any write statement is blocked outright. There's no confirm
    // path here — the user has to either flip the conn's flag or
    // pick a different connection. Skipped for EXPLAIN — the wrapped
    // query is a read by definition.
    if !as_explain
        && is_readonly_connection(app, &run.connection_id)
        && is_writing_query(&run.raw_query)
    {
        let msg = "connection is read-only — flip the flag or pick a writable connection";
        fail_block(app, segment_idx, msg);
        app.set_status(StatusKind::Error, msg);
        return;
    }

    // Confirm gate: ANY write (INSERT/UPDATE/DELETE/CREATE/DROP/
    // ALTER/TRUNCATE/GRANT/REVOKE/VACUUM/REPLACE/MERGE). Pops a y/n
    // modal so the user explicitly OKs every mutation — prevents
    // accidental writes on r-spam in a DB block. The `reason`
    // differentiates unscoped destructive (UPDATE/DELETE without
    // WHERE) with a stronger message; other writes get a neutral
    // confirm. Skipped when `force_unscoped` is true (the user already
    // said yes from the previous popup) — and EXPLAIN calls always
    // pass force_unscoped, so this branch is also a no-op for the
    // side-channel.
    if !force_unscoped && is_writing_query(&run.raw_query) {
        let kind = writing_statement_verb(&run.raw_query).unwrap_or_default();
        let reason = if is_unscoped_destructive(&run.raw_query) {
            format!("{kind} without WHERE will affect every row")
        } else {
            format!("{kind} mutates the database — confirm before running")
        };
        app.modal = Some(crate::modal::Modal::ConfirmPrompt(
            crate::app::ConfirmPromptState {
                title: "Confirm write".to_string(),
                body: reason,
                on_confirm: crate::input::action::Action::ConfirmDbRun,
                on_cancel: crate::input::action::Action::CancelDbRun,
                payload: crate::app::ConfirmPayload::DbSegment(segment_idx),
            },
        ));
        app.vim.mode = crate::vim::mode::Mode::Modal;
        return;
    }

    // A run always executes — the stored row only feeds the result back
    // on reopen (`block_hydrate`) and the language server, so writes are
    // kept like reads, as HTTP mutations are. `cache_key` marks where a
    // successful result gets saved: same hash recipe as the desktop
    // (`raw_query` + only the env vars the body references).
    //
    // EXPLAIN output is dialect-specific and stat-sensitive, and a
    // session override changes the target server (staging vs prod must
    // not share a slot): neither gets a row, only the inferred shape
    // (see `handle_db_block_result`).
    let has_override = app.session_overrides.is_active(&run.connection_id);
    let cache_key: Option<(String, String)> = if as_explain || has_override {
        None
    } else {
        app.active_doc_key().map(|fp| {
            let hash =
                compute_db_cache_hash(&run.raw_query, Some(&run.connection_id), &inputs.env_vars);
            (fp.to_string_lossy().into_owned(), hash)
        })
    };
    // Flip state to `Running` so the renderer paints the spinner /
    // yellow border. Skipped for EXPLAIN — the original query's
    // output stays visible while the plan loads in the background;
    // the status bar carries the "explaining…" affordance instead.
    if !as_explain {
        if let Some(doc) = app.tabs.active_document_mut() {
            if let Some(b) = doc.block_at_mut(segment_idx) {
                b.state = ExecutionState::Running;
            }
        }
    } else {
        app.set_status(StatusKind::Info, "explaining…");
    }

    let token = CancellationToken::new();
    let kind = if as_explain {
        crate::app::RunningKind::Explain
    } else {
        crate::app::RunningKind::Run
    };
    spawn_db_query(
        app,
        segment_idx,
        kind,
        token,
        run.connection_id,
        run.query,
        run.bind_values,
        run.limit,
        0,
        run.timeout_ms,
        cache_key,
    );
}

fn is_readonly_connection(app: &App, connection_id: &str) -> bool {
    let store = app.connections_store.clone();
    let meta = tokio::task::block_in_place(|| {
        tokio::runtime::Handle::current().block_on(store.get(connection_id))
    });
    matches!(meta, Ok(Some(c)) if c.is_readonly)
}

fn fail_block(app: &mut App, segment_idx: usize, msg: &str) {
    if let Some(b) = app
        .tabs
        .active_document_mut()
        .and_then(|d| d.block_at_mut(segment_idx))
    {
        b.state = ExecutionState::Error(msg.to_string());
        b.cached_result = None;
    }
}

/// Send `params` to the executor on a task; `done` turns the outcome
/// into the event the main loop folds.
pub(crate) fn spawn_db_task(
    app: &App,
    params: serde_json::Value,
    token: CancellationToken,
    done: impl FnOnce(Result<DbResponse, String>) -> AppEvent + Send + 'static,
) -> Result<(), String> {
    let sender = app
        .event_sender
        .clone()
        .ok_or_else(|| crate::commands::NO_EVENT_SENDER.to_string())?;
    let executor = httui_core::executor::db::DbExecutor::new(app.pool_manager.clone());
    tokio::spawn(async move {
        let outcome = executor
            .execute_with_cancel(params, token)
            .await
            .map_err(|e| format!("{e}"));
        let _ = sender.send(done(outcome));
    });
    Ok(())
}

/// Executor params for `run`, under the connection's session override.
pub(crate) fn db_run_params(app: &App, run: &DbRun, offset: u64) -> serde_json::Value {
    build_db_executor_params(
        &run.connection_id,
        &run.query,
        &run.bind_values,
        offset,
        run.limit,
        run.timeout_ms,
        app.session_overrides.get(&run.connection_id),
    )
}

/// Common spawn path for both initial runs and load-more pages.
/// Fires the query, stores the cancel handle on `App.running_query`,
/// and arranges for the completion `AppEvent::DbBlockResult` to land
/// back in the main loop. Caller is responsible for setting the
/// block's state to `ExecutionState::Running` before calling — this
/// function only owns the async dispatch.
#[allow(clippy::too_many_arguments)]
pub fn spawn_db_query(
    app: &mut App,
    segment_idx: usize,
    kind: crate::app::RunningKind,
    token: CancellationToken,
    connection_id: String,
    query: String,
    bind_values: Vec<serde_json::Value>,
    limit: u64,
    offset: u64,
    timeout_ms: Option<u64>,
    cache_key: Option<(String, String)>,
) {
    let params = build_db_executor_params(
        &connection_id,
        &query,
        &bind_values,
        offset,
        limit,
        timeout_ms,
        app.session_overrides.get(&connection_id),
    );
    let result_kind = match kind {
        crate::app::RunningKind::Run => crate::event::DbBlockResultKind::Run,
        crate::app::RunningKind::LoadMore => crate::event::DbBlockResultKind::LoadMore,
        crate::app::RunningKind::Explain => crate::event::DbBlockResultKind::Explain,
    };
    let spawned = spawn_db_task(app, params, token.clone(), move |outcome| {
        AppEvent::DbBlockResult {
            segment_idx,
            kind: result_kind,
            outcome,
        }
    });
    if let Err(msg) = spawned {
        app.set_status(StatusKind::Error, msg);
        return;
    }
    app.running_query = Some(crate::app::RunningQuery {
        segment_idx,
        cancel: token,
        started_at: std::time::Instant::now(),
        kind,
        cache_key,
        doc_key: app.active_doc_key(),
        bytes_received: 0,
        http_cache_meta: None,
    });
    // Anchor for `gr` (rerun). Only Run / Explain set this — LoadMore
    // is a transparent pagination follow-up, not a fresh user dispatch,
    // so we'd otherwise pin the anchor to a load-more idx that's a
    // no-op on rerun.
    if !matches!(kind, crate::app::RunningKind::LoadMore) {
        app.record_run_anchor(segment_idx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;
    use crate::buffer::Cursor;
    use crate::buffer::Document;
    use crate::config::Config;
    use crate::pane::{Pane, TabState};
    use crate::vault::ResolvedVault;
    use httui_core::db::init_db;
    use httui_core::executor::db::types::{DbResponse, DbResult, DbStats};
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

    fn place_cursor_in_block(app: &mut App, idx: usize) {
        app.document_mut().unwrap().set_cursor(Cursor::InBlock {
            segment_idx: idx,
            offset: 0,
        });
    }

    #[test]
    fn build_executor_params_uses_session_override_host_and_port() {
        let ov = crate::session_overrides::ConnectionOverride {
            host: Some("h".into()),
            port: Some(5433),
        };
        let v = build_db_executor_params("conn", "SELECT 1", &[], 0, 100, Some(5000), Some(&ov));
        assert_eq!(
            v.get("connection_id").and_then(|v| v.as_str()),
            Some("conn")
        );
        assert_eq!(v.get("query").and_then(|v| v.as_str()), Some("SELECT 1"));
        assert_eq!(
            v.get("session_host_override").and_then(|v| v.as_str()),
            Some("h")
        );
        assert_eq!(
            v.get("session_port_override").and_then(|v| v.as_i64()),
            Some(5433)
        );
        assert_eq!(v.get("timeout_ms").and_then(|v| v.as_u64()), Some(5000));
    }

    #[test]
    fn build_executor_params_no_override_emits_nulls() {
        let v = build_db_executor_params("c", "SELECT 1", &[], 0, 50, None, None);
        assert!(v
            .get("session_host_override")
            .map(|v| v.is_null())
            .unwrap_or(false));
        assert!(v
            .get("session_port_override")
            .map(|v| v.is_null())
            .unwrap_or(false));
        assert!(v.get("timeout_ms").map(|v| v.is_null()).unwrap_or(false));
    }

    fn stats() -> DbStats {
        DbStats {
            elapsed_ms: 12,
            rows_streamed: None,
        }
    }

    #[test]
    fn summarize_db_response_select() {
        let resp = DbResponse {
            results: vec![DbResult::Select {
                columns: vec![],
                rows: vec![serde_json::json!([1]), serde_json::json!([2])],
                has_more: false,
            }],
            messages: vec![],
            plan: None,
            stats: stats(),
        };
        let s = summarize_db_response(&resp);
        assert!(s.contains("2 rows"), "got {s}");
        assert!(s.contains("12ms"), "got {s}");
    }

    #[test]
    fn summarize_db_response_select_with_has_more_suffix() {
        let resp = DbResponse {
            results: vec![DbResult::Select {
                columns: vec![],
                rows: vec![serde_json::json!([1])],
                has_more: true,
            }],
            messages: vec![],
            plan: None,
            stats: stats(),
        };
        let s = summarize_db_response(&resp);
        assert!(s.contains("1+ rows"), "got {s}");
    }

    #[test]
    fn summarize_db_response_mutation() {
        let resp = DbResponse {
            results: vec![DbResult::Mutation { rows_affected: 3 }],
            messages: vec![],
            plan: None,
            stats: stats(),
        };
        let s = summarize_db_response(&resp);
        assert!(s.contains("3 affected"), "got {s}");
    }

    #[test]
    fn summarize_db_response_error_with_pos() {
        let resp = DbResponse {
            results: vec![DbResult::Error {
                message: "syntax".into(),
                line: Some(2),
                column: Some(7),
            }],
            messages: vec![],
            plan: None,
            stats: stats(),
        };
        let s = summarize_db_response(&resp);
        assert!(s.contains("at 2:7"), "got {s}");
    }

    #[test]
    fn summarize_db_response_extras_suffix_when_multi() {
        let resp = DbResponse {
            results: vec![
                DbResult::Mutation { rows_affected: 1 },
                DbResult::Mutation { rows_affected: 2 },
                DbResult::Mutation { rows_affected: 3 },
            ],
            messages: vec![],
            plan: None,
            stats: stats(),
        };
        let s = summarize_db_response(&resp);
        assert!(s.contains("+2 more"), "got {s}");
    }

    #[test]
    fn summarize_db_response_empty_results() {
        let resp = DbResponse {
            results: vec![],
            messages: vec![],
            plan: None,
            stats: stats(),
        };
        let s = summarize_db_response(&resp);
        assert!(s.contains("ok"), "got {s}");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn run_always_executes_even_with_a_saved_result() {
        let data = TempDir::new().unwrap();
        let vault = TempDir::new().unwrap();
        let db = vault.path().join("data.db");
        std::fs::write(
            vault.path().join("connections.toml"),
            format!(
                "version = \"1\"\n\n[connections.local]\ntype = \"sqlite\"\npath = \"{}\"\nread_only = false\n",
                db.display()
            ),
        )
        .unwrap();
        let md = "```db-sqlite alias=q connection=local\nSELECT 1 AS n\n```\n";
        let note = vault.path().join("note.md");
        std::fs::write(&note, md).unwrap();
        let pool = init_db(data.path()).await.unwrap();
        // A result saved by a previous run of the exact same query.
        let hash = compute_db_cache_hash("SELECT 1 AS n", Some("local"), &Default::default());
        httui_core::block_results::save_block_result_with_alias(
            &pool,
            "note.md",
            &hash,
            Some("q"),
            "success",
            r#"{"results":[{"kind":"select","rows":[{"n":"stale"}]}]}"#,
            1,
            None,
        )
        .await
        .unwrap();
        let resolved = ResolvedVault {
            vault: vault.path().to_path_buf(),
        };
        let mut app = App::new(Config::default(), resolved, pool);
        app.tabs.tabs = vec![TabState::new(Pane::new(
            Document::from_markdown(md).unwrap(),
            note,
        ))];
        app.tabs.active = 0;
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        app.event_sender = Some(tx);
        let idx = app
            .document()
            .unwrap()
            .segments()
            .iter()
            .position(|s| matches!(s, Segment::Block(_)))
            .unwrap();
        run_db_block_inner(&mut app, idx, false, None, false);
        let block = app.document().unwrap().block_at(idx).unwrap().clone();
        assert!(
            matches!(block.state, crate::buffer::block::ExecutionState::Running),
            "the query is dispatched, not served from the saved row: {:?}",
            block.state
        );
        assert!(app.running_query.is_some());
        let rq = app.running_query.as_ref().unwrap();
        assert_eq!(
            rq.cache_key.as_ref().map(|(f, h)| (f.as_str(), h.as_str())),
            Some(("note.md", hash.as_str())),
            "the fresh result still gets saved for the next reopen"
        );
        // The real query runs and reports back.
        let ev = tokio::time::timeout(std::time::Duration::from_secs(5), rx.recv())
            .await
            .expect("query finished")
            .expect("event");
        assert!(matches!(ev, crate::event::AppEvent::DbBlockResult { .. }));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn run_db_block_inner_no_doc_returns() {
        let data = TempDir::new().unwrap();
        let vault = TempDir::new().unwrap();
        let pool = init_db(data.path()).await.unwrap();
        let resolved = ResolvedVault {
            vault: vault.path().to_path_buf(),
        };
        let mut app = App::new(Config::default(), resolved, pool);
        app.tabs.tabs.clear();
        run_db_block_inner(&mut app, 0, false, None, false); // no panic
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn run_db_block_inner_segment_not_a_block_returns() {
        let (mut app, _idx, _d, _v) = app_with_block("prose\n").await;
        run_db_block_inner(&mut app, 0, false, None, false); // no panic
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn run_db_block_inner_http_block_emits_not_runnable() {
        let md = "```http alias=a\nGET /x\n```\n";
        let (mut app, idx, _d, _v) = app_with_block(md).await;
        place_cursor_in_block(&mut app, idx);
        run_db_block_inner(&mut app, idx, false, None, false);
        let s = app.status_message.expect("status");
        assert!(s.text.contains("aren't runnable"), "got {:?}", s.text);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn run_db_block_inner_no_connection_id_errors() {
        let md = "```db-sqlite alias=q\nSELECT 1;\n```\n";
        let (mut app, idx, _d, _v) = app_with_block(md).await;
        run_db_block_inner(&mut app, idx, false, None, false);
        let s = app.status_message.expect("status");
        assert!(s.text.contains("connection"), "got {:?}", s.text);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn run_db_block_inner_empty_query_errors() {
        let md = "```db-sqlite alias=q connection=c\n\n```\n";
        let (mut app, idx, _d, _v) = app_with_block(md).await;
        run_db_block_inner(&mut app, idx, false, None, false);
        let s = app.status_message.expect("status");
        assert!(s.text.contains("empty SQL"), "got {:?}", s.text);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn run_db_block_inner_unknown_connection_errors() {
        let md = "```db-sqlite alias=q connection=ghost\nSELECT 1;\n```\n";
        let (mut app, idx, _d, _v) = app_with_block(md).await;
        run_db_block_inner(&mut app, idx, false, None, false);
        {
            let s = app.status_message.as_ref().expect("status");
            assert!(
                s.text.contains("not found") || s.text.contains("connection"),
                "got {:?}",
                s.text
            );
        }
        // Block state was flipped to Error.
        let block = app.document().unwrap().block_at(idx).unwrap().clone();
        assert!(matches!(
            block.state,
            crate::buffer::block::ExecutionState::Error(_)
        ));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn run_db_block_inner_ref_resolution_failure_errors() {
        // Reference an unknown alias — resolve_block_refs errors before connection resolution.
        let md = "```db-sqlite alias=q connection=c\nSELECT {{ghost.response.body.id}};\n```\n";
        let (mut app, idx, _d, _v) = app_with_block(md).await;
        run_db_block_inner(&mut app, idx, false, None, false);
        let s = app.status_message.expect("status");
        assert!(
            s.text.contains("not found") || s.text.contains("block"),
            "got {:?}",
            s.text
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_env_ref_without_an_active_env_names_the_env_picker() {
        let md = "```db-sqlite alias=q connection=c\nSELECT {{TENANT}};\n```\n";
        let (mut app, idx, _d, _v) = app_with_block(md).await;
        app.config.editor.mode = crate::config::EditorMode::Vim;
        run_db_block_inner(&mut app, idx, false, None, false);
        assert_eq!(
            app.status_message.expect("status").text,
            "`TENANT` is not a block alias above or an env var \
             — no environment is active (Alt-E picks one)"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn apply_run_block_with_no_block_at_cursor_emits_hint() {
        let (mut app, _idx, _d, _v) = app_with_block("prose\n").await;
        apply_run_block(&mut app);
        // delegates to commands::refs::apply_run_block which sets status
        assert!(app.status_message.is_some());
    }

    async fn seed_connection(
        store: &httui_core::vault_config::ConnectionsStore,
        name: &str,
        is_readonly: bool,
    ) {
        use httui_core::vault_config::CreateConnectionInput;
        store
            .create(CreateConnectionInput {
                name: name.into(),
                driver: "sqlite".into(),
                host: None,
                port: None,
                database_name: Some(":memory:".into()),
                username: None,
                password: None,
                ssl_mode: None,
                is_readonly: Some(is_readonly),
                description: None,
            })
            .await
            .unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn run_db_block_inner_writing_query_on_readonly_conn_errors() {
        let md = "```db-sqlite alias=q connection=ro\nDELETE FROM t WHERE x=1;\n```\n";
        let (mut app, idx, _d, _v) = app_with_block(md).await;
        seed_connection(&app.connections_store, "ro", true).await;
        run_db_block_inner(&mut app, idx, /*force_unscoped=*/ true, None, false);
        let s = app.status_message.as_ref().expect("status");
        assert!(s.text.contains("read-only"), "got {:?}", s.text);
        let block = app.document().unwrap().block_at(idx).unwrap().clone();
        assert!(matches!(
            block.state,
            crate::buffer::block::ExecutionState::Error(_)
        ));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn run_db_block_inner_writing_query_opens_confirm_modal_when_not_forced() {
        let md = "```db-sqlite alias=q connection=rw\nDELETE FROM t WHERE x=1;\n```\n";
        let (mut app, idx, _d, _v) = app_with_block(md).await;
        seed_connection(&app.connections_store, "rw", false).await;
        run_db_block_inner(&mut app, idx, /*force_unscoped=*/ false, None, false);
        assert!(
            matches!(app.modal, Some(crate::modal::Modal::ConfirmPrompt(_))),
            "expected confirm modal"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn run_db_block_inner_writing_query_unscoped_destructive_uses_strong_reason() {
        // DELETE without WHERE → "{KIND} without WHERE will affect every row".
        let md = "```db-sqlite alias=q connection=rw\nDELETE FROM t;\n```\n";
        let (mut app, idx, _d, _v) = app_with_block(md).await;
        seed_connection(&app.connections_store, "rw", false).await;
        run_db_block_inner(&mut app, idx, false, None, false);
        let Some(crate::modal::Modal::ConfirmPrompt(state)) = app.modal.as_ref() else {
            panic!("expected confirm modal");
        };
        assert!(state.body.contains("WHERE"), "got {:?}", state.body);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn run_db_block_inner_explain_skips_confirm_and_sets_status() {
        let md = "```db-sqlite alias=q connection=rw\nSELECT 1;\n```\n";
        let (mut app, idx, _d, _v) = app_with_block(md).await;
        seed_connection(&app.connections_store, "rw", false).await;
        // Wire an event_sender so spawn_db_query doesn't bail.
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        app.event_sender = Some(tx);
        run_db_block_inner(
            &mut app, idx, /*force_unscoped=*/ true, None, /*as_explain=*/ true,
        );
        // Either "explaining…" status (spawn happened) or some setup error.
        assert!(app.status_message.is_some());
    }
}
