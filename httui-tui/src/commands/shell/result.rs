//! Folding a shell run back into its block: chunks grow the partial
//! result while it streams, the final response replaces it and is
//! written out (see `persist`).

use httui_core::executor::shell::{ShellChunk, ShellResponse};

use crate::app::{App, StatusKind};
use crate::buffer::block::ExecutionState;
use crate::buffer::shell_result::{self, ShellView};

use super::persist;

pub fn handle_shell_block_chunk(app: &mut App, segment_idx: usize, chunk: ShellChunk) {
    let doc_key = match app.running_query.as_ref() {
        Some(rq) if rq.segment_idx == segment_idx => rq.doc_key.clone(),
        _ => return,
    };
    let Some(b) = app
        .run_target_document_mut(doc_key.as_deref())
        .and_then(|d| d.block_at_mut(segment_idx))
    else {
        return;
    };
    let result = b.cached_result.get_or_insert_with(shell_result::partial);
    shell_result::append_chunk(result, chunk.stream, &chunk.text);
}

pub fn handle_shell_block_result(
    app: &mut App,
    segment_idx: usize,
    outcome: Result<ShellResponse, String>,
) {
    let (doc_key, cache_key) = match app.running_query.take() {
        Some(rq) => (rq.doc_key, rq.cache_key),
        None => (None, None),
    };
    let secrets = persist::active_secrets(app);
    let in_blocks = matches!(app.view(), crate::app::AppView::Blocks);
    let Some(b) = app
        .run_target_document_mut(doc_key.as_deref())
        .and_then(|d| d.block_at_mut(segment_idx))
    else {
        return;
    };
    let (status, success) = match outcome {
        Ok(response) => {
            let result = shell_result::from_response(&response);
            let view = ShellView::of(&result);
            let summary = summary(&view);
            b.state = if view.succeeded() {
                ExecutionState::Success
            } else {
                ExecutionState::Error(summary.clone())
            };
            let success = view.succeeded();
            b.cached_result = Some(result);
            let kind = if success {
                StatusKind::Info
            } else {
                StatusKind::Error
            };
            ((!in_blocks).then_some((kind, summary)), success)
        }
        Err(msg) if msg.contains("cancelled") => {
            if let Some(result) = b.cached_result.as_mut() {
                shell_result::mark_cancelled(result);
            }
            b.state = ExecutionState::Error("cancelled".into());
            (Some((StatusKind::Info, "command cancelled".into())), false)
        }
        Err(msg) => {
            b.state = ExecutionState::Error(msg.clone());
            b.cached_result = None;
            (Some((StatusKind::Error, msg)), false)
        }
    };
    if let Some(result) = b.cached_result.as_mut() {
        persist::mask_secrets(result, &secrets);
    }
    let run = persist::FinishedRun::of(b);
    if let Some((kind, msg)) = status {
        app.set_status(kind, msg);
    }
    persist::save_shell_result_async(app, cache_key, &run);
    persist::record_shell_history_async(app, doc_key, &run);
    crate::commands::refs::on_block_complete(app, segment_idx, success);
}

/// `exit 0 · 1400ms`, `timed out · 30000ms`, `killed · 20ms`.
pub(crate) fn summary(view: &ShellView<'_>) -> String {
    let outcome = if view.timed_out {
        "timed out".to_string()
    } else if view.cancelled {
        "cancelled".to_string()
    } else {
        match view.exit_code {
            Some(code) => format!("exit {code}"),
            None => "killed".to_string(),
        }
    };
    match view.duration_ms {
        Some(ms) => format!("{outcome} · {ms}ms"),
        None => outcome,
    }
}
