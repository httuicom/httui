//! In-flight async query bookkeeping.
//!
//! Mechanically extracted from `app.rs` (tui-v2 vertical 1, fase 2
//! p1-running) — pure code move, no behavior change. Re-exported from
//! `app/mod.rs` so `crate::app::{RunningQuery, RunningKind}` keep
//! resolving. Structural-only (no `impl`/`fn`) → coverage auto-pass.

use std::time::Instant;

use tokio_util::sync::CancellationToken;

/// In-flight async DB execution. Stores the cancel handle so a
/// `Ctrl-C` can abort the running future, plus enough context to
/// fold the result into the right block when the spawned task
/// reports back via `AppEvent::DbBlockResult`. The "unused" fields
/// (`segment_idx`, `started_at`, `kind`) are read by the renderer
/// (spinner placement / elapsed display) — `#[allow(dead_code)]`
/// keeps the warning quiet until that lands.
#[allow(dead_code)]
pub struct RunningQuery {
    pub segment_idx: usize,
    pub cancel: CancellationToken,
    pub started_at: Instant,
    pub kind: RunningKind,
    /// Cache key for save-on-success: `(file_path, hash)`. Populated
    /// when the active pane has a file path. `None` for load-more
    /// pages, EXPLAIN and DB runs under a session override — they
    /// never write a row.
    pub cache_key: Option<(String, String)>,
    /// Cumulative response bytes received so far (HTTP only). Driven
    /// by `AppEvent::HttpBlockChunk` events emitted from the
    /// streaming executor; the status bar reads this to paint a
    /// download progress hint while a request is in flight.
    pub bytes_received: u64,
    /// Pre-spawn snapshot used to persist the HTTP response cache on
    /// success. Carried on the running query (not re-derived in the
    /// completion handler) because the user may have moved focus to
    /// another pane between dispatch and completion — `app.document()`
    /// at completion time could point at a different block.
    pub http_cache_meta: Option<HttpRunCacheMeta>,
    /// Vault-relative path of the document that started the run, so
    /// the result lands there even if focus moved meanwhile.
    pub doc_key: Option<std::path::PathBuf>,
}

/// Snapshot of everything needed to store an HTTP run that's in flight:
/// where to key it (`None` for a buffer never saved), the alias to
/// attach, the canonical inputs that produce the hash, and what its
/// history row shows.
#[derive(Debug, Clone)]
pub struct HttpRunCacheMeta {
    pub file_path: Option<String>,
    pub alias: Option<String>,
    pub method: String,
    pub url: String,
    pub params: Vec<(String, String)>,
    pub headers: Vec<(String, String)>,
    pub body: String,
    pub url_canonical: String,
    pub request_size: Option<i64>,
}

/// One link of the auto-exec chain (`App::run_chain`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunStep {
    /// A block of the focused document, by segment.
    Local(usize),
    /// An aliased block of another note (vault-relative), run headless
    /// and stored under that note.
    Foreign {
        note: std::path::PathBuf,
        alias: String,
    },
}

#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
pub enum RunningKind {
    /// Initial run (`r` keypress) — replaces the block's
    /// `cached_result` on completion.
    Run,
    /// Pagination triggered by the result-table prefetch — appends
    /// rows to the existing `cached_result`.
    LoadMore,
    /// `<C-x>` (EXPLAIN) — runs the query wrapped in the dialect's
    /// EXPLAIN keyword. Lands in `cached_result["plan"]` so the
    /// original query's output stays intact; auto-switches the
    /// result tab to `Plan` so the user sees the new plan.
    Explain,
}
