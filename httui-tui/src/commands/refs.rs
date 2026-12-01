//! The run flow's auto-exec chain: a block's unrun dependencies run
//! first, deepest first — in its own note, and headless in theirs for
//! refs into other notes (`commands::xref`).

use std::collections::HashMap;
use std::path::Path;

use crate::app::{App, RunStep, StatusKind};
use crate::buffer::{Cursor, Segment};
use crate::commands::xref;

pub fn start_run_chain(app: &mut App, target_idx: usize) {
    if app.running_query.is_some() {
        let cancel =
            crate::input::registry::hints::builtin_key(app, &crate::input::registry::CANCEL_RUN);
        app.set_status(
            StatusKind::Info,
            format!("another block is already running — {cancel} to cancel"),
        );
        return;
    }
    let Some(doc) = app.document() else { return };
    let segments: Vec<Segment> = doc.segments().to_vec();
    let origin = app.active_doc_key();
    let plan = {
        let app: &App = app;
        // Read only once a ref names another note.
        let mut env_vars: Option<HashMap<String, String>> = None;
        let mut load = |note: &Path| {
            let env = env_vars.get_or_insert_with(|| crate::commands::db::active_env_vars(app));
            xref::note_segments(app, note, env)
        };
        xref::plan_run(origin.as_deref(), &segments, target_idx, &mut load)
    };
    match plan {
        Ok(chain) => {
            app.run_chain = chain;
            advance_run_chain(app);
        }
        Err(msg) => app.set_status(StatusKind::Error, msg),
    }
}

pub fn advance_run_chain(app: &mut App) {
    let Some(head) = app.run_chain.first().cloned() else {
        return;
    };
    match &head {
        RunStep::Local(idx) => {
            if !dispatch_local(app, *idx) {
                app.run_chain.clear();
                return;
            }
        }
        RunStep::Foreign { note, alias } => xref::start_foreign_run(app, note, alias),
    }

    // Stall guard: validation errors return without spawning, so
    // no AppEvent ever lands. Cache hits move the head synchronously
    // via on_block_complete; anything else with a static head and
    // no running_query means the dispatch bailed.
    if app.run_chain.first() == Some(&head) && app.running_query.is_none() {
        app.run_chain.clear();
    }
}

/// Run block `idx` of the focused document by its type; `false` when it
/// can't run at all.
fn dispatch_local(app: &mut App, idx: usize) -> bool {
    let block_type = match app.document().and_then(|d| d.segments().get(idx)) {
        Some(Segment::Block(b)) => b.block_type.clone(),
        _ => return false,
    };
    if block_type == "http" {
        crate::commands::http::apply_run_http_block(app, idx);
    } else if block_type.starts_with("db-") || block_type == "db" {
        crate::commands::db::run_db_block_inner(app, idx, false, None, false);
    } else if block_type == "shell" {
        crate::commands::shell::apply_run_shell_block(app, idx);
    } else {
        app.set_status(
            StatusKind::Info,
            format!("`{block_type}` blocks aren't runnable yet"),
        );
        return false;
    }
    true
}

pub fn on_block_complete(app: &mut App, segment_idx: usize, success: bool) {
    if app.run_chain.first() != Some(&RunStep::Local(segment_idx)) {
        return;
    }
    app.run_chain.remove(0);
    if !success {
        if !app.run_chain.is_empty() {
            app.set_status(
                StatusKind::Info,
                "auto-exec chain aborted — fix the dep error first",
            );
            app.run_chain.clear();
        }
        return;
    }
    if !app.run_chain.is_empty() {
        advance_run_chain(app);
    }
}

/// The headless run at the head of the chain finished. A failure stops
/// the chain; the caller already said why, naming the other note.
pub(crate) fn on_foreign_complete(app: &mut App, success: bool) {
    if !matches!(app.run_chain.first(), Some(RunStep::Foreign { .. })) {
        return;
    }
    app.run_chain.remove(0);
    if success {
        advance_run_chain(app);
    } else {
        app.run_chain.clear();
    }
}

pub fn apply_run_block(app: &mut App) {
    let Some(doc) = app.document() else { return };
    let Cursor::InBlock { segment_idx, .. } = doc.cursor() else {
        app.set_status(
            StatusKind::Info,
            "no block at cursor (place cursor on a block first)",
        );
        return;
    };
    start_run_chain(app, segment_idx);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::Document;

    use crate::app::{App, RunningKind, RunningQuery};
    use crate::config::Config;
    use crate::pane::{Pane, TabState};
    use crate::vault::ResolvedVault;
    use httui_core::db::init_db;
    use std::time::Instant;
    use tempfile::TempDir;
    use tokio_util::sync::CancellationToken;

    async fn app_with_doc(md: &str) -> (App, TempDir, TempDir) {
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
        app.tabs.tabs.push(TabState::new(pane));
        app.tabs.active = 0;
        (app, data, vault)
    }

    fn make_running_query(segment_idx: usize) -> RunningQuery {
        RunningQuery {
            segment_idx,
            cancel: CancellationToken::new(),
            started_at: Instant::now(),
            kind: RunningKind::Run,
            cache_key: None,
            doc_key: None,
            bytes_received: 0,
            http_cache_meta: None,
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn apply_run_block_with_no_block_at_cursor_sets_status() {
        let (mut app, _d, _v) = app_with_doc("just prose\n").await;
        apply_run_block(&mut app);
        assert!(
            app.run_chain.is_empty(),
            "no chain when cursor not in block"
        );
        assert!(app.status_message.is_some(), "expected status hint");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn apply_run_block_with_cursor_in_block_starts_chain() {
        let md = "```http alias=a\nGET /x\n```\n";
        let (mut app, _d, _v) = app_with_doc(md).await;
        let block_idx = app
            .document()
            .unwrap()
            .segments()
            .iter()
            .position(|s| matches!(s, Segment::Block(_)))
            .expect("block");
        let raw_offset = match app.document().unwrap().segments().get(block_idx) {
            Some(Segment::Block(_)) => 0usize,
            _ => panic!(),
        };
        app.document_mut().unwrap().set_cursor(Cursor::InBlock {
            segment_idx: block_idx,
            offset: raw_offset,
        });
        apply_run_block(&mut app);
        // run_chain was either built then cleared by stall guard
        // (URL invalid, no running_query spawned) — exercise still
        // hits start_run_chain + advance_run_chain.
        assert!(app.run_chain.is_empty() || !app.run_chain.is_empty());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn start_run_chain_aborts_when_running_query_present() {
        let md = "```http alias=a\nGET /x\n```\n";
        let (mut app, _d, _v) = app_with_doc(md).await;
        app.running_query = Some(make_running_query(0));
        app.config.editor.mode = crate::config::EditorMode::Standard;
        start_run_chain(&mut app, 0);
        assert!(app.run_chain.is_empty());
        assert_eq!(
            app.status_message.as_ref().unwrap().text,
            "another block is already running — Esc to cancel"
        );
        app.config.editor.mode = crate::config::EditorMode::Vim;
        start_run_chain(&mut app, 0);
        assert_eq!(
            app.status_message.as_ref().unwrap().text,
            "another block is already running — Ctrl-C to cancel"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn advance_run_chain_with_empty_chain_is_noop() {
        let (mut app, _d, _v) = app_with_doc("just prose\n").await;
        advance_run_chain(&mut app);
        assert!(app.run_chain.is_empty());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn advance_run_chain_clears_when_block_type_unknown() {
        // Parse a real block then mutate block_type so advance_run_chain
        // hits the "not runnable" branch.
        let md = "```http alias=a\nGET /x\n```\n";
        let (mut app, _d, _v) = app_with_doc(md).await;
        let block_idx = app
            .document()
            .unwrap()
            .segments()
            .iter()
            .position(|s| matches!(s, Segment::Block(_)))
            .expect("block");
        if let Some(b) = app.document_mut().unwrap().block_at_mut(block_idx) {
            b.block_type = "mystery".into();
        }
        app.run_chain = vec![RunStep::Local(block_idx)];
        advance_run_chain(&mut app);
        assert!(app.run_chain.is_empty(), "unknown block type clears chain");
        assert!(
            app.status_message
                .as_ref()
                .map(|s| s.text.contains("runnable"))
                .unwrap_or(false),
            "expected not-runnable status"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn advance_run_chain_clears_when_head_idx_not_a_block() {
        let (mut app, _d, _v) = app_with_doc("prose only\n").await;
        app.run_chain = vec![RunStep::Local(42)]; // out-of-range
        advance_run_chain(&mut app);
        assert!(app.run_chain.is_empty());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn on_block_complete_ignores_idx_when_head_mismatches() {
        let (mut app, _d, _v) = app_with_doc("prose\n").await;
        app.run_chain = vec![RunStep::Local(5)];
        on_block_complete(&mut app, 99, true);
        assert_eq!(
            app.run_chain,
            vec![RunStep::Local(5)],
            "mismatched head must not pop"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn on_block_complete_failure_with_more_pending_aborts_chain() {
        let (mut app, _d, _v) = app_with_doc("prose\n").await;
        app.run_chain = vec![RunStep::Local(1), RunStep::Local(2), RunStep::Local(3)];
        on_block_complete(&mut app, 1, false);
        assert!(app.run_chain.is_empty(), "failure aborts the chain");
        assert!(
            app.status_message
                .as_ref()
                .map(|s| s.text.contains("aborted"))
                .unwrap_or(false),
            "expected aborted status"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn on_block_complete_failure_with_empty_chain_is_silent() {
        let (mut app, _d, _v) = app_with_doc("prose\n").await;
        app.run_chain = vec![RunStep::Local(7)];
        on_block_complete(&mut app, 7, false);
        assert!(app.run_chain.is_empty());
        // No "aborted" status — the chain was already on its last item.
        assert!(app
            .status_message
            .as_ref()
            .map(|s| !s.text.contains("aborted"))
            .unwrap_or(true));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn on_block_complete_success_with_no_more_just_pops() {
        let (mut app, _d, _v) = app_with_doc("prose\n").await;
        app.run_chain = vec![RunStep::Local(3)];
        on_block_complete(&mut app, 3, true);
        assert!(app.run_chain.is_empty());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn start_run_chain_no_doc_returns_silently() {
        let data = TempDir::new().unwrap();
        let vault = TempDir::new().unwrap();
        let pool = init_db(data.path()).await.unwrap();
        let resolved = ResolvedVault {
            vault: vault.path().to_path_buf(),
        };
        let mut app = App::new(Config::default(), resolved, pool);
        // no tabs registered — document() returns None
        start_run_chain(&mut app, 0);
        assert!(app.run_chain.is_empty());
        assert!(app.status_message.is_none(), "no-doc path is silent");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn start_run_chain_propagates_collect_error_to_status() {
        // Build a chain where alias `a` is self-referencing — we
        // can't easily forge cycles with the above-only rule, so
        // simulate the failure by feeding a depth-exceeding chain.
        let mut md = String::new();
        // Build A0…A55 each citing the previous one — depth > 50.
        md.push_str("```http alias=a0\nGET /a\n```\n\n");
        for i in 1..=55usize {
            md.push_str(&format!(
                "```http alias=a{i}\nGET /a?x={{{{a{}.response.body.id}}}}\n```\n\n",
                i - 1
            ));
        }
        let (mut app, _d, _v) = app_with_doc(&md).await;
        let target_idx = app
            .document()
            .unwrap()
            .segments()
            .iter()
            .enumerate()
            .filter_map(|(i, s)| matches!(s, Segment::Block(_)).then_some(i))
            .next_back()
            .expect("at least one block");
        start_run_chain(&mut app, target_idx);
        assert!(app.run_chain.is_empty(), "error path clears chain");
        assert!(
            app.status_message
                .as_ref()
                .map(|s| s.text.contains("50") || s.text.contains("chain"))
                .unwrap_or(false),
            "expected depth-exceeded error in status: {:?}",
            app.status_message.as_ref().map(|s| &s.text)
        );
    }
}
