//! Running another note's block headless, as a dependency of a run: the
//! same request building, executor and storage as a run in its own tab,
//! with the result stored under its note and pushed into every open
//! buffer of that note. The plan already refuses shell blocks and DB
//! writes; the checks here cover a note edited since it was planned.

use std::path::{Path, PathBuf};
use std::time::Instant;

use tokio_util::sync::CancellationToken;

use crate::app::{App, HttpRunCacheMeta, RunningKind, RunningQuery, StatusKind};
use crate::buffer::block::{BlockNode, ExecutionState};
use crate::buffer::Document;
use crate::commands::db::{
    compute_db_cache_hash, db_history_meta, db_run_params, is_writing_query, persist_db_run,
    prepare_db_run, spawn_db_task, DbFold, DbHistoryMeta,
};
use crate::commands::http::{fold_http_outcome, persist_http_run, prepare_http_run, spawn_http};
use crate::event::AppEvent;
use httui_core::executor::db::types::DbResponse;
use httui_core::executor::http::types::HttpResponse;

use super::notes::{alias_not_found, find_alias, find_block, note_segments};
use super::scope::RefInputs;

/// A headless run that finished, back on the main loop with what storing
/// it needs.
#[derive(Debug)]
pub struct ForeignOutcome {
    note: PathBuf,
    alias: String,
    finished: Finished,
}

#[derive(Debug)]
enum Finished {
    Http {
        meta: HttpRunCacheMeta,
        outcome: Result<HttpResponse, String>,
    },
    Db {
        cache_key: (String, String),
        history: Option<DbHistoryMeta>,
        outcome: Result<DbResponse, String>,
    },
}

#[cfg(test)]
impl ForeignOutcome {
    /// A failed HTTP run of `alias` in `note`, nothing to store.
    pub(crate) fn http_failure(note: &str, alias: &str, msg: &str) -> Self {
        let meta = HttpRunCacheMeta {
            file_path: None,
            alias: None,
            method: "GET".into(),
            url: String::new(),
            params: Vec::new(),
            headers: Vec::new(),
            body: String::new(),
            url_canonical: String::new(),
            request_size: None,
        };
        Self {
            note: note.into(),
            alias: alias.into(),
            finished: Finished::Http {
                meta,
                outcome: Err(msg.into()),
            },
        }
    }
}

/// Start the run of `alias` in `note` (vault-relative). When it can't
/// start, the status says why and nothing is in flight, so the chain
/// stops.
pub(crate) fn start_foreign_run(app: &mut App, note: &Path, alias: &str) {
    match try_start(app, note, alias) {
        Ok((idx, token)) => {
            app.for_each_note_copy(note, |doc| {
                if let Some(b) = block_mut(doc, alias) {
                    b.state = ExecutionState::Running;
                }
            });
            app.running_query = Some(RunningQuery {
                segment_idx: idx,
                cancel: token,
                started_at: Instant::now(),
                kind: RunningKind::Run,
                cache_key: None,
                doc_key: Some(note.to_path_buf()),
                bytes_received: 0,
                http_cache_meta: None,
            });
            app.set_status(
                StatusKind::Info,
                format!("running {alias} in {}…", note.display()),
            );
        }
        Err(msg) => app.set_status(StatusKind::Error, msg),
    }
}

/// Build and spawn the run; its segment in the note and cancel token.
fn try_start(app: &App, note: &Path, alias: &str) -> Result<(usize, CancellationToken), String> {
    let env_vars = crate::commands::db::active_env_vars(app);
    let segments = note_segments(app, note, &env_vars)?;
    let (idx, block) = find_block(&segments, alias)
        .map(|(idx, b)| (idx, b.clone()))
        .ok_or_else(|| alias_not_found(alias, note))?;
    let inputs = RefInputs::for_note(app, Some(note.to_path_buf()), segments, idx, env_vars);
    let scope = inputs.scope(idx);
    let in_note = |msg: String| format!("`{alias}` in {}: {msg}", note.display());
    let file_path = note.to_string_lossy().into_owned();
    let event = Done {
        note: note.to_path_buf(),
        alias: alias.to_string(),
    };
    let token = CancellationToken::new();
    if block.is_http() {
        let run = prepare_http_run(&block, &scope, Some(file_path))
            .map_err(|msg| in_note(crate::commands::hints::missing_ref(app, msg)))?;
        let meta = run.meta;
        spawn_http(app, run.resolved, token.clone(), None, move |outcome| {
            event.with(Finished::Http { meta, outcome })
        })?;
        return Ok((idx, token));
    }
    if !block.is_db() {
        return Err(in_note("only HTTP and DB blocks run on their own".into()));
    }
    let run = prepare_db_run(app, &block, &scope, None)
        .map_err(|e| in_note(crate::commands::hints::missing_ref(app, e.msg)))?;
    if is_writing_query(&run.raw_query) {
        return Err(first(alias, note, "it writes to the database"));
    }
    if app.session_overrides.is_active(&run.connection_id) {
        return Err(first(alias, note, "its connection has a session override"));
    }
    let hash = compute_db_cache_hash(&run.raw_query, Some(&run.connection_id), &inputs.env_vars);
    let history = db_history_meta(file_path.clone(), &block);
    let cache_key = (file_path, hash);
    let params = db_run_params(app, &run, 0);
    spawn_db_task(app, params, token.clone(), move |outcome| {
        event.with(Finished::Db {
            cache_key,
            history,
            outcome,
        })
    })?;
    Ok((idx, token))
}

/// `run `x` in notes/a.md first: <why>` — a block the chain won't run
/// for the user.
fn first(alias: &str, note: &Path, why: &str) -> String {
    format!("run `{alias}` in {} first: {why}", note.display())
}

/// Which block a spawned run reports for.
struct Done {
    note: PathBuf,
    alias: String,
}

impl Done {
    fn with(self, finished: Finished) -> AppEvent {
        AppEvent::ForeignRunResult(Box::new(ForeignOutcome {
            note: self.note,
            alias: self.alias,
            finished,
        }))
    }
}

/// Store the result under its note — waited for, so the next link of
/// the chain reads it — refresh every open buffer of the note, and go
/// on with the chain.
pub(crate) fn handle_foreign_result(app: &mut App, done: ForeignOutcome) {
    app.running_query = None;
    let ForeignOutcome {
        note,
        alias,
        finished,
    } = done;
    let summary = match finished {
        Finished::Http { meta, outcome } => {
            wait(persist_http_run(app, &meta, &outcome));
            app.for_each_note_copy(&note, |doc| {
                if let Some(b) = block_mut(doc, &alias) {
                    fold_http_outcome(b, &outcome);
                }
            });
            outcome.map(|r| format!("{} {} · {}ms", r.status_code, r.status_text, r.elapsed_ms))
        }
        Finished::Db {
            cache_key,
            history,
            outcome,
        } => {
            let folded = DbFold::of(&outcome);
            let saved = persist_db_run(
                app,
                Some(cache_key),
                Some(&note),
                history.as_ref(),
                &outcome,
                folded.value.as_ref(),
            );
            if wait(saved) {
                app.lsp.refresh_handle().notify();
            }
            app.for_each_note_copy(&note, |doc| {
                if let Some(b) = block_mut(doc, &alias) {
                    b.state = folded.state.clone();
                    b.cached_result = folded.value.clone();
                }
            });
            if folded.success {
                Ok(folded.summary)
            } else {
                Err(folded.summary)
            }
        }
    };
    let place = format!("{alias} in {}", note.display());
    let success = summary.is_ok();
    match summary {
        Ok(summary) => app.set_status(StatusKind::Info, format!("{place}: {summary}")),
        Err(msg) if msg.to_lowercase().contains("cancel") => {
            app.set_status(StatusKind::Info, format!("cancelled {place}"))
        }
        Err(msg) => app.set_status(StatusKind::Error, format!("{place} failed: {msg}")),
    }
    crate::commands::refs::on_foreign_complete(app, success);
}

/// Wait for a save on the dispatch thread; whether it landed.
fn wait(save: Option<tokio::task::JoinHandle<bool>>) -> bool {
    let Some(save) = save else {
        return false;
    };
    tokio::task::block_in_place(|| tokio::runtime::Handle::current().block_on(save))
        .unwrap_or(false)
}

fn block_mut<'a>(doc: &'a mut Document, alias: &str) -> Option<&'a mut BlockNode> {
    let idx = find_alias(doc.segments(), alias)?;
    doc.block_at_mut(idx)
}

#[cfg(test)]
#[path = "run_tests.rs"]
mod tests;
