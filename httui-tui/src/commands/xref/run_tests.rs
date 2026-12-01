//! Headless runs of another note's blocks: the run chain dispatches them
//! first, stores their results under their note and goes on.

use std::path::{Path, PathBuf};
use std::time::Duration;

use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::mpsc::UnboundedReceiver;

use super::*;
use crate::app::RunStep;
use crate::config::Config;
use crate::pane::{Pane, TabState};
use crate::vault::ResolvedVault;

/// A local server answering `times` requests, each with the JSON
/// `{"line": <request line>}`; its base URL.
async fn echo_server(times: usize) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        for _ in 0..times {
            let Ok((mut sock, _)) = listener.accept().await else {
                return;
            };
            let mut buf = [0u8; 4096];
            let n = sock.read(&mut buf).await.unwrap_or(0);
            let head = String::from_utf8_lossy(&buf[..n]);
            let line = head.lines().next().unwrap_or("").to_string();
            let body = serde_json::json!({ "line": line, "token": "tok-1" }).to_string();
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = sock.write_all(resp.as_bytes()).await;
        }
    });
    format!("http://{addr}")
}

/// A server that accepts and never answers: the run stays in flight.
async fn silent_server() -> (String, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let held = tokio::spawn(async move {
        let mut open = Vec::new();
        while let Ok((sock, _)) = listener.accept().await {
            open.push(sock);
        }
    });
    (format!("http://{addr}"), held)
}

struct Vault {
    app: App,
    rx: UnboundedReceiver<AppEvent>,
    _vault: TempDir,
    _data: TempDir,
}

/// `files` written into a fresh vault, `main.md` open and focused, the
/// event channel wired.
async fn vault(files: &[(&str, &str)], main: &str) -> Vault {
    let vault = TempDir::new().unwrap();
    for (rel, md) in files {
        std::fs::write(vault.path().join(rel), md).unwrap();
    }
    std::fs::write(vault.path().join("main.md"), main).unwrap();
    let data = TempDir::new().unwrap();
    let pool = httui_core::db::init_db(data.path()).await.unwrap();
    let resolved = ResolvedVault {
        vault: vault.path().to_path_buf(),
    };
    let mut app = App::new(Config::default(), resolved, pool);
    app.tabs.tabs.clear();
    open(&mut app, "main.md", main);
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    app.event_sender = Some(tx);
    Vault {
        app,
        rx,
        _vault: vault,
        _data: data,
    }
}

fn open(app: &mut App, rel: &str, md: &str) {
    let doc = Document::from_markdown(md).unwrap();
    app.tabs
        .tabs
        .push(TabState::new(Pane::new(doc, PathBuf::from(rel))));
    app.tabs.active = app.tabs.tabs.len() - 1;
}

fn idx_of(doc: &Document, alias: &str) -> usize {
    find_alias(doc.segments(), alias).unwrap()
}

/// Fold events into the app until nothing runs.
async fn settle(v: &mut Vault) {
    while v.app.running_query.is_some() {
        let ev = tokio::time::timeout(Duration::from_secs(10), v.rx.recv())
            .await
            .expect("an event")
            .expect("open channel");
        match ev {
            AppEvent::ForeignRunResult(done) => handle_foreign_result(&mut v.app, *done),
            AppEvent::HttpBlockResult {
                segment_idx,
                outcome,
            } => crate::commands::http::handle_http_block_result(&mut v.app, segment_idx, outcome),
            AppEvent::DbBlockResult {
                segment_idx,
                kind,
                outcome,
            } => {
                crate::commands::db::handle_db_block_result(&mut v.app, segment_idx, kind, outcome)
            }
            _ => {}
        }
    }
}

fn status(app: &App) -> String {
    app.status_message
        .as_ref()
        .map(|s| s.text.clone())
        .unwrap_or_default()
}

async fn saved(app: &App, note: &str, alias: &str) -> Option<serde_json::Value> {
    httui_core::block_results::get_latest_block_result_by_alias(
        app.pool_manager.app_pool(),
        note,
        alias,
    )
    .await
    .unwrap()
    .map(|row| serde_json::from_str(&row.response).unwrap())
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unrun_http_block_in_another_note_runs_first_and_is_stored_there() {
    let login_url = echo_server(1).await;
    let me_url = echo_server(1).await;
    let auth = format!("```http alias=login\nPOST {login_url}/login\n```\n");
    let main = format!(
        "```http alias=use\nGET {me_url}/me?t={{{{notes/auth.md/login.response.body.token}}}}\n```\n"
    );
    let mut v = vault(&[], &main).await;
    std::fs::create_dir(v.app.vault_path.join("notes")).unwrap();
    std::fs::write(v.app.vault_path.join("notes/auth.md"), &auth).unwrap();
    let target = idx_of(v.app.document().unwrap(), "use");

    crate::commands::refs::start_run_chain(&mut v.app, target);
    assert_eq!(
        v.app.run_chain,
        vec![
            RunStep::Foreign {
                note: "notes/auth.md".into(),
                alias: "login".into()
            },
            RunStep::Local(target),
        ]
    );
    assert_eq!(status(&v.app), "running login in notes/auth.md…");
    let chip = crate::ui::running_chip_label(&v.app).unwrap();
    assert!(chip.starts_with("▶ login · "), "{chip}");

    settle(&mut v).await;
    assert!(v.app.run_chain.is_empty());
    let stored = saved(&v.app, "notes/auth.md", "login")
        .await
        .expect("stored");
    assert_eq!(stored["body"]["token"], "tok-1");
    let block = v.app.document().unwrap().block_at(target).unwrap();
    let line = block.cached_result.as_ref().unwrap()["body"]["line"].clone();
    assert!(
        line.as_str().unwrap().contains("/me?t=tok-1"),
        "the target sent the foreign token: {line}"
    );

    let pool = v.app.pool_manager.app_pool().clone();
    let mut history = Vec::new();
    for _ in 0..100 {
        history = httui_core::block_history::list_history_for_file(&pool, "notes/auth.md", 10)
            .await
            .unwrap();
        if !history.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(history.len(), 1, "the foreign run has its history row");
    assert_eq!(history[0].block_alias, "login");

    // Ran once: the saved result is what the next run reads.
    let again = echo_server(1).await;
    let main = v.app.document_mut().unwrap();
    let target_block = main.block_at_mut(target).unwrap();
    target_block.params["url"] = serde_json::json!(format!(
        "{again}/me?t={{{{notes/auth.md/login.response.body.token}}}}"
    ));
    crate::commands::refs::start_run_chain(&mut v.app, target);
    assert_eq!(v.app.run_chain, vec![RunStep::Local(target)]);
    settle(&mut v).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_open_note_runs_from_its_buffer_and_every_copy_gets_the_result() {
    let login_url = echo_server(1).await;
    let me_url = echo_server(1).await;
    let on_disk = "```http alias=login\nPOST http://127.0.0.1:1/never\n```\n";
    let buffer = format!("```http alias=login\nPOST {login_url}/login\n```\n");
    let main = format!(
        "```http alias=use\nGET {me_url}/me?t={{{{auth.md/login.response.body.token}}}}\n```\n"
    );
    let mut v = vault(&[("auth.md", on_disk)], &main).await;
    open(&mut v.app, "auth.md", &buffer);
    v.app.tabs.tabs[1].split(crate::pane::SplitDir::Vertical, {
        Pane::new(Document::from_markdown(&buffer).unwrap(), "auth.md".into())
    });
    v.app.tabs.active = 0;
    let target = idx_of(v.app.document().unwrap(), "use");

    crate::commands::refs::start_run_chain(&mut v.app, target);
    let copies_running = copies_of(&mut v.app, "auth.md")
        .iter()
        .all(|b| b.state == ExecutionState::Running);
    assert!(copies_running, "every open copy shows the foreign run");
    settle(&mut v).await;

    let copies = copies_of(&mut v.app, "auth.md");
    assert_eq!(copies.len(), 2);
    for b in copies {
        assert_eq!(b.state, ExecutionState::Success);
        assert_eq!(b.cached_result.unwrap()["body"]["token"], "tok-1");
    }
    let line = v
        .app
        .document()
        .unwrap()
        .block_at(target)
        .unwrap()
        .cached_result
        .clone();
    assert!(line.unwrap()["body"]["line"]
        .as_str()
        .unwrap()
        .contains("t=tok-1"));
}

/// The `login` block of every open copy of `note`.
fn copies_of(app: &mut App, note: &str) -> Vec<BlockNode> {
    let mut out = Vec::new();
    app.for_each_note_copy(Path::new(note), |doc| {
        if let Some(b) = block_mut(doc, "login") {
            out.push(b.clone());
        }
    });
    out
}

/// `connections.toml` naming a writable SQLite database `local` in `dir`.
fn sqlite_connection(dir: &TempDir) -> String {
    let db = dir.path().join("data.db");
    std::fs::write(&db, "").unwrap();
    format!(
        "version = \"1\"\n\n[connections.local]\ntype = \"sqlite\"\npath = \"{}\"\nread_only = false\n",
        db.display()
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn a_db_block_in_another_note_runs_first() {
    let db_note = "```db-sqlite alias=q connection=local\nSELECT 42 AS n\n```\n";
    let main = "```db-sqlite alias=use connection=local\nSELECT {{db.md/q.response.n}} AS m\n```\n";
    let dir = TempDir::new().unwrap();
    let conns = sqlite_connection(&dir);
    let mut v = vault(&[("db.md", db_note), ("connections.toml", &conns)], main).await;
    let target = idx_of(v.app.document().unwrap(), "use");

    crate::commands::refs::start_run_chain(&mut v.app, target);
    assert_eq!(status(&v.app), "running q in db.md…");
    settle(&mut v).await;

    let stored = saved(&v.app, "db.md", "q").await;
    let stored = stored.unwrap_or_else(|| panic!("not stored: {}", status(&v.app)));
    assert_eq!(stored["results"][0]["rows"][0]["n"], 42);
    let result = v.app.document().unwrap().block_at(target).unwrap();
    let rows = &result.cached_result.as_ref().unwrap()["results"][0]["rows"];
    assert_eq!(rows[0]["m"], 42, "{rows}");
}

#[tokio::test(flavor = "multi_thread")]
async fn cancelling_a_foreign_run_stops_the_chain() {
    let (url, held) = silent_server().await;
    let auth = format!("```http alias=login\nPOST {url}/login\n```\n");
    let main = "```http alias=use\nGET http://x/me?t={{auth.md/login.response.body.token}}\n```\n";
    let mut v = vault(&[("auth.md", &auth)], main).await;
    open(&mut v.app, "auth.md", &auth);
    v.app.tabs.active = 0;
    let target = idx_of(v.app.document().unwrap(), "use");
    crate::commands::refs::start_run_chain(&mut v.app, target);
    assert!(crate::commands::db::cancel_running_query(&mut v.app));
    settle(&mut v).await;
    held.abort();
    assert!(v.app.run_chain.is_empty());
    assert_eq!(status(&v.app), "cancelled login in auth.md");
    let copies = copies_of(&mut v.app, "auth.md");
    assert!(matches!(copies[0].state, ExecutionState::Error(_)));
    assert!(saved(&v.app, "auth.md", "login").await.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_foreign_run_names_its_note_and_stops_the_chain() {
    let auth = "```http alias=login\nPOST http://127.0.0.1:1/login\n```\n";
    let main = "```http alias=use\nGET http://x/me?t={{auth.md/login.response.body.token}}\n```\n";
    let mut v = vault(&[("auth.md", auth)], main).await;
    let target = idx_of(v.app.document().unwrap(), "use");
    crate::commands::refs::start_run_chain(&mut v.app, target);
    settle(&mut v).await;
    assert!(v.app.run_chain.is_empty());
    assert!(
        status(&v.app).starts_with("login in auth.md failed: "),
        "{}",
        status(&v.app)
    );
    let unrun = v.app.document().unwrap().block_at(target).unwrap();
    assert_eq!(unrun.state, ExecutionState::Idle, "the target never ran");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_foreign_run_that_cannot_start_says_why() {
    let dir = TempDir::new().unwrap();
    let conns = sqlite_connection(&dir);
    let files = [
        ("connections.toml", conns.as_str()),
        ("a.md", "```http alias=env\nGET {{BASE}}/x\n```\n\n```http alias=empty\n\n```\n"),
        ("db.md", "```db-sqlite alias=seed connection=local\nINSERT INTO t VALUES (1)\n```\n\n```db-sqlite alias=read connection=local\nSELECT 1\n```\n\n```db-sqlite alias=bad\nSELECT 1\n```\n"),
        ("ops.md", "```shell alias=build cwd=.\nmake\n```\n"),
    ];
    let mut v = vault(&files, "prose\n").await;
    let v = &mut v;
    assert_eq!(
        start(v, "a.md", "env"),
        "`env` in a.md: `BASE` is not a block alias above or an env var \
         — no environment is active (Alt-E picks one)"
    );
    assert_eq!(start(v, "a.md", "empty"), "`empty` in a.md: empty URL");
    assert_eq!(
        start(v, "a.md", "gone"),
        "unknown block alias `gone` — a.md declares no alias=gone"
    );
    assert_eq!(
        start(v, "nope.md", "x"),
        "unknown note `nope.md` — no such note in the vault"
    );
    assert_eq!(
        start(v, "db.md", "seed"),
        "run `seed` in db.md first: it writes to the database"
    );
    assert_eq!(
        start(v, "db.md", "bad"),
        "`bad` in db.md: no connection set on this block (add `connection=<id>` to the fence)"
    );
    assert_eq!(
        start(v, "ops.md", "build"),
        "`build` in ops.md: only HTTP and DB blocks run on their own"
    );
    v.app.session_overrides.set(
        "local",
        crate::session_overrides::ConnectionOverride {
            host: Some("h".into()),
            port: None,
        },
    );
    assert_eq!(
        start(v, "db.md", "read"),
        "run `read` in db.md first: its connection has a session override"
    );
    v.app.session_overrides.clear("local");
    v.app.event_sender = None;
    assert_eq!(start(v, "db.md", "read"), crate::commands::NO_EVENT_SENDER);
}

/// Put the run of `alias` in `note` at the head of the chain and
/// dispatch it; what the status says.
fn start(v: &mut Vault, note: &str, alias: &str) -> String {
    v.app.run_chain = vec![RunStep::Foreign {
        note: note.into(),
        alias: alias.into(),
    }];
    crate::commands::refs::advance_run_chain(&mut v.app);
    assert!(
        v.app.run_chain.is_empty(),
        "the stall guard stops the chain"
    );
    assert!(v.app.running_query.is_none());
    status(&v.app)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_result_for_a_finished_chain_only_refreshes_the_note() {
    let auth = "```http alias=login\nPOST http://x/login\n```\n";
    let mut v = vault(&[("auth.md", auth)], "prose\n").await;
    open(&mut v.app, "auth.md", auth);
    handle_foreign_result(
        &mut v.app,
        ForeignOutcome::http_failure("auth.md", "login", "boom"),
    );
    assert_eq!(status(&v.app), "login in auth.md failed: boom");
    let copies = copies_of(&mut v.app, "auth.md");
    assert_eq!(copies[0].state, ExecutionState::Error("boom".into()));
}
