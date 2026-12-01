//! A shell run outlives the session: real `/bin/sh` runs are stored,
//! a fresh app on the same data dir shows them again and resolves refs
//! to them without re-running, the history records them and the BLOCKS
//! sidebar paints their dot.

use std::path::PathBuf;
use std::time::Duration;

use httui_core::block_results::{get_latest_block_result_by_alias, CachedBlockResult};
use httui_core::db::init_db;
use httui_core::executor::shell::SECRET_MASK;
use tempfile::TempDir;
use tokio::sync::mpsc::UnboundedReceiver;

use crate::app::{App, RunDot};
use crate::buffer::block::{BlockNode, ExecutionState};
use crate::buffer::shell_result::ShellView;
use crate::buffer::{Cursor, Segment};
use crate::config::Config;
use crate::event::AppEvent;
use crate::vault::ResolvedVault;

const NOTE: &str = "# ops\n\n```shell alias=hi cwd=.\necho hello\n```\n\n```shell alias=use cwd=.\necho \"got {{hi.stdout}}\"\n```\n\n```shell alias=boom cwd=.\necho oops >&2; exit 3\n```\n";

const ENV: &str = "[vars]\nNAME = \"ana\"\n\n[secrets]\nTOKEN = \"hunter2-secret\"\n";

struct Session {
    app: App,
    rx: UnboundedReceiver<AppEvent>,
}

/// An app on `vault` + `data`, as if the TUI had just been started.
async fn start(data: &TempDir, vault: &TempDir) -> Session {
    let pool = init_db(data.path()).await.unwrap();
    let resolved = ResolvedVault {
        vault: vault.path().to_path_buf(),
    };
    let mut app = App::new(Config::default(), resolved, pool);
    app.environments_store
        .set_active_env(Some("local"))
        .await
        .unwrap();
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    app.event_sender = Some(tx);
    app.open_document(PathBuf::from("ops.md"), true).unwrap();
    Session { app, rx }
}

async fn first_session(note: &str) -> (Session, TempDir, TempDir) {
    let data = TempDir::new().unwrap();
    let vault = TempDir::new().unwrap();
    std::fs::write(vault.path().join("ops.md"), note).unwrap();
    std::fs::create_dir_all(vault.path().join("envs")).unwrap();
    std::fs::write(vault.path().join("envs/local.toml"), ENV).unwrap();
    let session = start(&data, &vault).await;
    (session, data, vault)
}

fn block_idx(app: &App, alias: &str) -> usize {
    app.document()
        .unwrap()
        .segments()
        .iter()
        .position(|s| matches!(s, Segment::Block(b) if b.alias.as_deref() == Some(alias)))
        .unwrap_or_else(|| panic!("no block `{alias}`"))
}

fn block(app: &App, alias: &str) -> BlockNode {
    match &app.document().unwrap().segments()[block_idx(app, alias)] {
        Segment::Block(b) => b.clone(),
        _ => unreachable!(),
    }
}

/// Run `alias` as a trusted command and fold its events in until the
/// result lands.
async fn run(s: &mut Session, alias: &str) {
    let b = block(&s.app, alias);
    let cwd = b.params["cwd"].as_str().unwrap().to_string();
    let command = b.params["command"].as_str().unwrap().to_string();
    s.app
        .shell_trusted
        .insert(crate::commands::shell::trust_key(&cwd, &command));
    let idx = block_idx(&s.app, alias);
    crate::commands::refs::start_run_chain(&mut s.app, idx);
    drain(s).await;
}

async fn drain(s: &mut Session) {
    loop {
        let ev = tokio::time::timeout(Duration::from_secs(10), s.rx.recv())
            .await
            .expect("run finished in time")
            .expect("channel open");
        match ev {
            AppEvent::ShellBlockChunk { segment_idx, chunk } => {
                crate::commands::shell::handle_shell_block_chunk(&mut s.app, segment_idx, chunk)
            }
            AppEvent::ShellBlockResult {
                segment_idx,
                outcome,
            } => {
                crate::commands::shell::handle_shell_block_result(&mut s.app, segment_idx, outcome);
                return;
            }
            _ => {}
        }
    }
}

/// The stored row for `alias`, once the background save has landed.
async fn stored(app: &App, alias: &str) -> CachedBlockResult {
    let pool = app.pool_manager.app_pool();
    for _ in 0..200 {
        if let Some(row) = get_latest_block_result_by_alias(pool, "ops.md", alias)
            .await
            .unwrap()
        {
            return row;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("`{alias}` was never stored");
}

async fn history(app: &App, alias: &str) -> Vec<httui_core::block_history::HistoryEntry> {
    let pool = app.pool_manager.app_pool();
    for _ in 0..200 {
        let rows = httui_core::block_history::list_history(pool, "ops.md", alias)
            .await
            .unwrap();
        if !rows.is_empty() {
            return rows;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("`{alias}` has no history");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stored_run_is_back_after_a_restart_and_feeds_refs_without_rerunning() {
    let (mut s, data, vault) = first_session(NOTE).await;
    run(&mut s, "hi").await;
    let row = stored(&s.app, "hi").await;
    assert_eq!(row.status, "success");
    assert!(row.response.contains("hello"), "{}", row.response);

    let mut s = start(&data, &vault).await;
    let hi = block(&s.app, "hi");
    assert_eq!(hi.state, ExecutionState::Idle, "nothing ran yet");
    let result = hi.cached_result.expect("hydrated on open");
    let view = ShellView::of(&result);
    assert_eq!((view.stdout, view.exit_code), ("hello\n", Some(0)));

    run(&mut s, "use").await;
    let used = block(&s.app, "use");
    assert_eq!(used.state, ExecutionState::Success);
    let stdout = ShellView::of(used.cached_result.as_ref().unwrap())
        .stdout
        .to_string();
    assert!(stdout.starts_with("got hello"), "{stdout}");
    assert_eq!(
        block(&s.app, "hi").state,
        ExecutionState::Idle,
        "the stored result was used, `hi` did not run again"
    );
    assert!(s.app.run_chain.is_empty() && s.app.running_query.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn an_edited_command_or_cwd_brings_no_stored_result_back() {
    let (mut s, data, vault) = first_session(NOTE).await;
    run(&mut s, "hi").await;
    stored(&s.app, "hi").await;

    for edited in [
        NOTE.replace("echo hello", "echo bye"),
        NOTE.replace("alias=hi cwd=.", "alias=hi cwd=/"),
    ] {
        std::fs::write(vault.path().join("ops.md"), &edited).unwrap();
        let mut s = start(&data, &vault).await;
        assert!(block(&s.app, "hi").cached_result.is_none(), "{edited}");
        let use_idx = block_idx(&s.app, "use");
        crate::commands::refs::start_run_chain(&mut s.app, use_idx);
        assert!(s.app.running_query.is_none());
        let status = s.app.status_message.as_ref().unwrap().text.clone();
        assert!(status.contains("run `hi` first"), "{status}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failing_run_is_stored_with_its_exit_code_and_output() {
    let (mut s, data, vault) = first_session(NOTE).await;
    run(&mut s, "boom").await;
    let row = stored(&s.app, "boom").await;
    assert_eq!(row.status, "error");
    let saved: serde_json::Value = serde_json::from_str(&row.response).unwrap();
    assert_eq!(saved["exit_code"], 3);
    assert_eq!(saved["stderr"], "oops\n");

    let s = start(&data, &vault).await;
    let result = block(&s.app, "boom").cached_result.expect("hydrated");
    let view = ShellView::of(&result);
    assert_eq!((view.exit_code, view.stderr), (Some(3), "oops\n"));
    assert!(!view.succeeded());
}

#[tokio::test(flavor = "multi_thread")]
async fn secrets_stay_masked_in_the_stored_result() {
    let note = "```shell alias=tok cwd=.\necho token={{TOKEN}}\n```\n\n```shell alias=split cwd=.\nprintf hunt; sleep 1; printf er2-secret; sleep 30\n```\n";
    let (mut s, _data, _vault) = first_session(note).await;
    run(&mut s, "tok").await;
    let row = stored(&s.app, "tok").await;
    assert!(row.response.contains(SECRET_MASK), "{}", row.response);
    assert!(!row.response.contains("hunter2"), "{}", row.response);

    // The secret reaches the output in two reads, past the per-chunk
    // mask; cancelling keeps the streamed text.
    let b = block(&s.app, "split");
    s.app
        .shell_trusted
        .insert(crate::commands::shell::trust_key(
            ".",
            b.params["command"].as_str().unwrap(),
        ));
    let idx = block_idx(&s.app, "split");
    crate::commands::refs::start_run_chain(&mut s.app, idx);
    loop {
        match tokio::time::timeout(Duration::from_secs(10), s.rx.recv())
            .await
            .unwrap()
            .unwrap()
        {
            AppEvent::ShellBlockChunk { segment_idx, chunk } => {
                crate::commands::shell::handle_shell_block_chunk(&mut s.app, segment_idx, chunk)
            }
            other => panic!("unexpected {other:?}"),
        }
        let partial = block(&s.app, "split").cached_result.unwrap();
        if ShellView::of(&partial).stdout.ends_with("er2-secret") {
            break;
        }
    }
    crate::commands::db::cancel_running_query(&mut s.app);
    drain(&mut s).await;
    let result = block(&s.app, "split").cached_result.unwrap();
    assert_eq!(ShellView::of(&result).stdout, SECRET_MASK);
    let row = stored(&s.app, "split").await;
    assert!(!row.response.contains("hunter2"), "{}", row.response);
    assert!(
        row.response.contains("\"cancelled\":true"),
        "{}",
        row.response
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_history_and_the_sidebar_dot_follow_shell_runs() {
    let (mut s, data, vault) = first_session(NOTE).await;
    run(&mut s, "hi").await;
    run(&mut s, "boom").await;

    let rows = history(&s.app, "hi").await;
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (rows[0].method.as_str(), rows[0].outcome.as_str()),
        ("shell", "success")
    );
    assert_eq!(rows[0].status, Some(0));
    assert_eq!(rows[0].url_canonical, "echo hello");
    let rows = history(&s.app, "boom").await;
    assert_eq!(
        (rows[0].outcome.as_str(), rows[0].status),
        ("error", Some(3))
    );

    let hi = block_idx(&s.app, "hi");
    s.app.document_mut().unwrap().set_cursor(Cursor::InBlock {
        segment_idx: hi,
        offset: 0,
    });
    crate::commands::http::open_block_history(&mut s.app).unwrap();
    let Some(crate::modal::Modal::BlockHistory(state)) = s.app.modal.as_ref() else {
        panic!("history modal expected, got {:?}", s.app.modal);
    };
    assert_eq!(state.title, "SH hi");

    // Live results of the open note.
    s.app.refresh_blocks_index();
    let dots = s.app.run_dots();
    assert_eq!(dots.get(&(0, 0)), Some(&RunDot::Ok), "hi");
    assert_eq!(dots.get(&(0, 1)), None, "`use` never ran");
    assert_eq!(dots.get(&(0, 2)), Some(&RunDot::Fail), "boom");

    // The run history, read for every note in the index.
    let mut s = start(&data, &vault).await;
    s.app.refresh_blocks_index();
    let note = PathBuf::from("ops.md");
    assert_eq!(
        s.app.history_dots.get(&(note.clone(), "hi".to_string())),
        Some(&RunDot::Ok)
    );
    assert_eq!(
        s.app.history_dots.get(&(note, "boom".to_string())),
        Some(&RunDot::Fail)
    );
}
