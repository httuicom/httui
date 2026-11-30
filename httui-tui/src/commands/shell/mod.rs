//! Running a shell block: check its `cwd`, ask before the first run of a
//! command, resolve `{{refs}}` (the core turns them into environment
//! variables), spawn through `httui_core::executor::shell` and fold the
//! streamed output back into the block.

mod persist;
mod result;

pub(crate) use persist::shell_cache_hash;
pub(crate) use result::summary;
pub use result::{handle_shell_block_chunk, handle_shell_block_result};

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::time::Instant;

use httui_core::executor::shell::{resolve_cwd, rewrite_refs, ShellExecutor, ShellParams};
use tokio_util::sync::CancellationToken;

use crate::app::{App, RunningKind, RunningQuery, StatusKind};
use crate::buffer::block::{BlockNode, ExecutionState};
use crate::buffer::Segment;
use crate::commands::db::load_active_env_vars;

/// Key under which a command counts as approved: where it runs and what
/// it says, before refs resolve, so an edited command asks again.
pub fn trust_key(cwd: &str, command: &str) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    cwd.hash(&mut h);
    command.hash(&mut h);
    h.finish()
}

pub fn apply_run_shell_block(app: &mut App, segment_idx: usize) {
    let Some(block) = shell_block_at(app, segment_idx) else {
        return;
    };
    let command = text_param(&block, "command");
    if command.trim().is_empty() {
        app.set_status(StatusKind::Info, "empty command");
        return;
    }
    let Some(cwd) = block
        .params
        .get("cwd")
        .and_then(|v| v.as_str())
        .map(str::to_string)
    else {
        let msg = crate::commands::hints::missing_cwd(app);
        fail(app, segment_idx, msg);
        return;
    };
    if !app.shell_trusted.contains(&trust_key(&cwd, &command)) {
        ask_to_run(app, segment_idx, &cwd, &command);
        return;
    }

    let env_vars = tokio::task::block_in_place(|| {
        tokio::runtime::Handle::current().block_on(load_active_env_vars(&app.environments_store))
    })
    .unwrap_or_default();
    let segments = upstream_segments(app, &env_vars);
    let resolve = |name: &str| {
        crate::commands::db::resolve_one_ref(&segments, segment_idx, name, &env_vars).map(|v| {
            match v {
                serde_json::Value::String(s) => s,
                other => other.to_string(),
            }
        })
    };
    let prepared = match rewrite_refs(&command, resolve) {
        Ok(p) => p,
        Err(msg) => {
            let msg = crate::commands::hints::missing_ref(app, msg);
            fail(app, segment_idx, msg);
            return;
        }
    };
    let cwd_text = match crate::commands::http::refs::resolve_text_refs(
        &cwd,
        &segments,
        segment_idx,
        &env_vars,
    ) {
        Ok(c) => c,
        Err(msg) => {
            let msg = crate::commands::hints::missing_ref(app, msg);
            fail(app, segment_idx, msg);
            return;
        }
    };
    let cache_key = persist::cache_key(app, &block, &env_vars);
    let params = ShellParams {
        script: prepared.script,
        cwd: resolve_cwd(&cwd_text, &app.vault_path),
        timeout_ms: block.params.get("timeout_ms").and_then(|v| v.as_u64()),
        env: prepared.env,
        secrets: secret_values(app, &env_vars),
        shell: test_shell(),
        interactive: test_shell().is_none(),
        output: block
            .params
            .get("output")
            .and_then(|v| v.as_str())
            .map(str::to_string),
    };
    spawn(app, segment_idx, params, cache_key);
}

/// `y` on the prompt: remember the command and run it.
pub(crate) fn apply_confirm_shell_run(app: &mut App) {
    let segment_idx = match app.modal.take() {
        Some(crate::modal::Modal::ConfirmPrompt(state)) => match state.payload {
            crate::app::ConfirmPayload::ShellSegment(idx) => Some(idx),
            payload => {
                app.modal = Some(crate::modal::Modal::ConfirmPrompt(
                    crate::app::ConfirmPromptState { payload, ..state },
                ));
                None
            }
        },
        other => {
            app.modal = other;
            None
        }
    };
    app.vim.enter_normal();
    let Some(segment_idx) = segment_idx else {
        return;
    };
    crate::input::apply::blocks_view::with_note_document(app, |app| {
        if let Some(block) = shell_block_at(app, segment_idx) {
            let cwd = text_param(&block, "cwd");
            app.shell_trusted
                .insert(trust_key(&cwd, &text_param(&block, "command")));
            crate::commands::refs::start_run_chain(app, segment_idx);
        }
    });
}

pub(crate) fn apply_cancel_shell_run(app: &mut App) {
    if matches!(app.modal, Some(crate::modal::Modal::ConfirmPrompt(_))) {
        app.modal = None;
        app.set_status(StatusKind::Info, "run cancelled");
    }
    app.vim.enter_normal();
}

fn ask_to_run(app: &mut App, segment_idx: usize, cwd: &str, command: &str) {
    let first = command.lines().next().unwrap_or("");
    let more = if command.lines().count() > 1 {
        " …"
    } else {
        ""
    };
    app.modal = Some(crate::modal::Modal::ConfirmPrompt(
        crate::app::ConfirmPromptState {
            title: "Run shell command?".into(),
            body: format!("{first}{more}  ·  in {cwd}"),
            on_confirm: crate::input::action::Action::ConfirmShellRun,
            on_cancel: crate::input::action::Action::CancelShellRun,
            payload: crate::app::ConfirmPayload::ShellSegment(segment_idx),
        },
    ));
    app.vim.mode = crate::vim::mode::Mode::Modal;
}

/// `cache_key` is where the finished result is stored for the next
/// reopen (see `persist`).
fn spawn(
    app: &mut App,
    segment_idx: usize,
    params: ShellParams,
    cache_key: Option<(String, String)>,
) {
    let Some(sender) = app.event_sender.clone() else {
        app.set_status(
            StatusKind::Error,
            "internal: no event sender wired (spawn aborted)",
        );
        return;
    };
    if let Some(b) = app
        .tabs
        .active_document_mut()
        .and_then(|d| d.block_at_mut(segment_idx))
    {
        b.state = ExecutionState::Running;
        b.cached_result = Some(crate::buffer::shell_result::partial());
    }
    let token = CancellationToken::new();
    let task_token = token.clone();
    let chunks = sender.clone();
    tokio::spawn(async move {
        let outcome = ShellExecutor
            .execute_streamed(params, task_token, move |chunk| {
                let _ = chunks.send(crate::event::AppEvent::ShellBlockChunk { segment_idx, chunk });
            })
            .await
            .map_err(|e| e.to_string());
        let _ = sender.send(crate::event::AppEvent::ShellBlockResult {
            segment_idx,
            outcome,
        });
    });
    app.running_query = Some(RunningQuery {
        segment_idx,
        cancel: token,
        started_at: Instant::now(),
        kind: RunningKind::Run,
        cache_key,
        doc_key: app.active_doc_key(),
        bytes_received: 0,
        http_cache_meta: None,
    });
    app.record_run_anchor(segment_idx);
}

/// The user's `$SHELL`, reading its rc file; tests run plain `/bin/sh`
/// so they don't depend on (or touch) the developer's shell setup.
fn test_shell() -> Option<String> {
    cfg!(test).then(|| "/bin/sh".to_string())
}

fn shell_block_at(app: &App, segment_idx: usize) -> Option<BlockNode> {
    match app.document()?.segments().get(segment_idx)? {
        Segment::Block(b) if b.is_shell() => Some(b.clone()),
        _ => None,
    }
}

fn text_param(block: &BlockNode, key: &str) -> String {
    block
        .params
        .get(key)
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

fn fail(app: &mut App, segment_idx: usize, msg: String) {
    if let Some(b) = app
        .tabs
        .active_document_mut()
        .and_then(|d| d.block_at_mut(segment_idx))
    {
        b.state = ExecutionState::Error(msg.clone());
        b.cached_result = None;
    }
    app.set_status(StatusKind::Error, msg);
}

/// The document's segments with every upstream block's latest result
/// from SQLite, so a ref sees what a sibling pane just ran.
fn upstream_segments(app: &App, env_vars: &HashMap<String, String>) -> Vec<Segment> {
    let mut segments: Vec<Segment> = app
        .document()
        .map(|d| d.segments().to_vec())
        .unwrap_or_default();
    if let Some(abs) = app.active_pane().and_then(|p| p.document_path.clone()) {
        crate::block_hydrate::hydrate_segments_blocking(
            app.pool_manager.app_pool(),
            &mut segments,
            env_vars,
            &app.vault_path,
            &abs,
        );
    }
    segments
}

/// Values of the active environment's secret variables, masked in the
/// command's output.
fn secret_values(app: &App, env_vars: &HashMap<String, String>) -> Vec<String> {
    let store = app.environments_store.clone();
    let keys: Vec<String> = tokio::task::block_in_place(|| {
        tokio::runtime::Handle::current().block_on(async move {
            let Some(env) = store.active_env().await.ok().flatten() else {
                return Vec::new();
            };
            store
                .list_vars(&env)
                .await
                .unwrap_or_default()
                .into_iter()
                .filter(|v| v.is_secret)
                .map(|v| v.key)
                .collect()
        })
    });
    keys.iter()
        .filter_map(|k| env_vars.get(k).cloned())
        .collect()
}

#[cfg(test)]
mod tests;
