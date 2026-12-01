//! Refs at run time, from the run key: `$prev` names the block above,
//! and a named HTTP ref without `response` fails the run with the fix.

use std::path::PathBuf;
use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use httui_core::db::init_db;
use tempfile::TempDir;
use tokio::sync::mpsc::UnboundedReceiver;

use crate::app::App;
use crate::buffer::block::ExecutionState;
use crate::buffer::shell_result::ShellView;
use crate::buffer::Cursor;
use crate::config::{Config, EditorMode};
use crate::event::AppEvent;
use crate::input::scope::dispatch;
use crate::vault::ResolvedVault;

async fn app_on(note: &str) -> (App, UnboundedReceiver<AppEvent>, TempDir, TempDir) {
    let data = TempDir::new().unwrap();
    let vault = TempDir::new().unwrap();
    std::fs::write(vault.path().join("ops.md"), note).unwrap();
    let pool = init_db(data.path()).await.unwrap();
    let resolved = ResolvedVault {
        vault: vault.path().to_path_buf(),
    };
    let mut app = App::new(Config::default(), resolved, pool);
    app.config.editor.mode = EditorMode::Vim;
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    app.event_sender = Some(tx);
    app.open_document(PathBuf::from("ops.md"), true).unwrap();
    (app, rx, data, vault)
}

fn block_idx(app: &App, alias: &str) -> usize {
    app.document()
        .unwrap()
        .segments()
        .iter()
        .position(|s| {
            s.as_block()
                .is_some_and(|b| b.alias.as_deref() == Some(alias))
        })
        .unwrap()
}

/// `Alt+R` with the cursor on `alias`.
fn run_key(app: &mut App, alias: &str) {
    let idx = block_idx(app, alias);
    app.document_mut().unwrap().set_cursor(Cursor::InBlock {
        segment_idx: idx,
        offset: 0,
    });
    dispatch(app, KeyEvent::new(KeyCode::Char('r'), KeyModifiers::ALT));
}

async fn drain_shell(app: &mut App, rx: &mut UnboundedReceiver<AppEvent>) {
    loop {
        let ev = tokio::time::timeout(Duration::from_secs(10), rx.recv())
            .await
            .expect("run finished in time")
            .expect("channel open");
        match ev {
            AppEvent::ShellBlockChunk { segment_idx, chunk } => {
                crate::commands::shell::handle_shell_block_chunk(app, segment_idx, chunk)
            }
            AppEvent::ShellBlockResult {
                segment_idx,
                outcome,
            } => {
                crate::commands::shell::handle_shell_block_result(app, segment_idx, outcome);
                return;
            }
            _ => {}
        }
    }
}

fn block(app: &App, alias: &str) -> crate::buffer::block::BlockNode {
    let idx = block_idx(app, alias);
    app.document().unwrap().block_at(idx).unwrap().clone()
}

fn status(app: &App) -> String {
    app.status_message
        .as_ref()
        .map(|s| s.text.clone())
        .unwrap_or_default()
}

const SHELL_NOTE: &str = "```shell alias=hi cwd=.\necho hello\n```\n\n```shell cwd=.\necho anonymous\n```\n\n```shell alias=use cwd=.\necho \"got {{$prev.stdout}} {{hi.response.exit_code}}\"\n```\n";

#[tokio::test(flavor = "multi_thread")]
async fn a_shell_block_reads_the_previous_aliased_block_through_prev() {
    let (mut app, mut rx, _d, _v) = app_on(SHELL_NOTE).await;
    for alias in ["hi", "use"] {
        let b = block(&app, alias);
        let cwd = b.params["cwd"].as_str().unwrap();
        let command = b.params["command"].as_str().unwrap();
        app.shell_trusted
            .insert(crate::commands::shell::trust_key(cwd, command));
    }
    run_key(&mut app, "hi");
    drain_shell(&mut app, &mut rx).await;
    run_key(&mut app, "use");
    drain_shell(&mut app, &mut rx).await;
    let b = block(&app, "use");
    assert_eq!(b.state, ExecutionState::Success, "{}", status(&app));
    let view = ShellView::of(b.cached_result.as_ref().unwrap());
    assert_eq!(view.stdout, "got hello\n 0\n");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_http_ref_without_response_fails_the_run_with_the_fix() {
    let note = "```http alias=a\nGET https://x.test/a\n```\n\n```http alias=b\nGET https://x.test/{{a.body.id}}\n```\n";
    let (mut app, _rx, _d, _v) = app_on(note).await;
    let a = block_idx(&app, "a");
    app.document_mut()
        .unwrap()
        .block_at_mut(a)
        .unwrap()
        .cached_result = Some(serde_json::json!({ "status": 200, "body": { "id": 7 } }));
    run_key(&mut app, "b");
    let want = "`{{a.body.id}}` needs `response`: use `{{a.response.body.id}}`";
    assert_eq!(status(&app), want);
    assert_eq!(block(&app, "b").state, ExecutionState::Error(want.into()));
    assert!(app.running_query.is_none(), "nothing was sent");
}
