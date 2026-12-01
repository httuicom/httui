//! DB results that were never cached before now reach the server: a
//! write keeps its row and shape, EXPLAIN and a session override keep
//! the shape only, and each sends `httui/refresh`. `$prev` resolves at
//! run time against the block above.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use httui_core::block_results::get_latest_block_result_by_alias;
use httui_core::block_schema::get_block_schema;
use httui_core::executor::db::types::DbResponse;
use serde_json::{json, Value};

use super::fake_server::WAIT;
use super::harness::Harness;
use crate::app::{App, RunningKind, RunningQuery};
use crate::buffer::Cursor;
use crate::config::EditorMode;
use crate::event::{AppEvent, DbBlockResultKind};

const NOTE: &str = "\
```db-sqlite alias=seed connection=local
CREATE TABLE t (id INTEGER PRIMARY KEY, name TEXT)
```

```db-sqlite alias=ins connection=local
INSERT INTO t (name) VALUES ('ana')
```

```db-sqlite alias=pick connection=local
SELECT name FROM t WHERE id = {{$prev.0.rows_affected}}
```
";

/// A ready app over `NOTE` with the sqlite connection `local`.
async fn ready() -> Harness {
    let mut h = Harness::ready(&[("note.md", NOTE)]).await;
    let db = h.vault.path().join("local.db");
    std::fs::write(&db, "").unwrap();
    h.app
        .connections_store
        .create(httui_core::vault_config::CreateConnectionInput {
            name: "local".into(),
            driver: "sqlite".into(),
            host: None,
            port: None,
            database_name: Some(db.display().to_string()),
            username: None,
            password: None,
            ssl_mode: None,
            is_readonly: None,
            description: None,
        })
        .await
        .unwrap();
    h.app.config.editor.mode = EditorMode::Vim;
    h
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

fn press(app: &mut App, code: KeyCode, mods: KeyModifiers) {
    crate::input::scope::dispatch(app, KeyEvent::new(code, mods));
}

/// Fold events until the DB result lands.
async fn drain_db(h: &mut Harness) {
    loop {
        let event = tokio::time::timeout(WAIT, h.rx.recv())
            .await
            .expect("query finished in time")
            .expect("channel open");
        match event {
            AppEvent::DbBlockResult {
                segment_idx,
                kind,
                outcome,
            } => {
                crate::commands::db::handle_db_block_result(&mut h.app, segment_idx, kind, outcome);
                return;
            }
            other => h.fold(other),
        }
    }
}

/// `Alt+R` on `alias`, `y` on the write prompt when one opens.
async fn run(h: &mut Harness, alias: &str) {
    let idx = block_idx(&h.app, alias);
    h.app.document_mut().unwrap().set_cursor(Cursor::InBlock {
        segment_idx: idx,
        offset: 0,
    });
    press(&mut h.app, KeyCode::Char('r'), KeyModifiers::ALT);
    if h.app.modal.is_some() {
        press(&mut h.app, KeyCode::Char('y'), KeyModifiers::NONE);
    }
    drain_db(h).await;
}

fn result(app: &App, alias: &str) -> Value {
    let idx = block_idx(app, alias);
    let block = app.document().unwrap().block_at(idx).unwrap();
    block.cached_result.clone().expect("ran")
}

async fn shape(app: &App, alias: &str) -> Value {
    let pool = app.pool_manager.app_pool();
    let deadline = Instant::now() + WAIT;
    loop {
        if let Some(shape) = get_block_schema(pool, "note.md", alias).await.unwrap() {
            return serde_json::from_str(&shape).unwrap();
        }
        assert!(Instant::now() < deadline, "no shape for `{alias}`");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

fn refreshes(h: &Harness) -> usize {
    h.server.received_method("httui/refresh").len()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_write_keeps_its_row_and_shape_and_prev_reads_it() {
    let mut h = ready().await;
    run(&mut h, "seed").await;
    let before = refreshes(&h);
    run(&mut h, "ins").await;
    assert_eq!(result(&h.app, "ins")["results"][0]["rows_affected"], 1);
    assert_eq!(
        shape(&h.app, "ins").await["results"][0]["rows_affected"],
        "number"
    );
    let pool = h.app.pool_manager.app_pool();
    let row = get_latest_block_result_by_alias(pool, "note.md", "ins")
        .await
        .unwrap()
        .expect("the write keeps its row");
    assert_eq!(row.status, "success");
    h.server
        .wait_for(|m| m.iter().filter(|m| m["method"] == "httui/refresh").count() > before)
        .await;

    run(&mut h, "pick").await;
    assert_eq!(
        result(&h.app, "pick")["results"][0]["rows"][0]["name"],
        "ana",
        "`{{{{$prev.0.rows_affected}}}}` bound the insert's count"
    );
}

/// Fold a finished run of `alias` started with no cache key, as EXPLAIN
/// and a session-override run start.
fn finish_without_row(h: &mut Harness, alias: &str, kind: DbBlockResultKind, response: DbResponse) {
    let segment_idx = block_idx(&h.app, alias);
    h.app.running_query = Some(RunningQuery {
        segment_idx,
        cancel: tokio_util::sync::CancellationToken::new(),
        started_at: std::time::Instant::now(),
        kind: RunningKind::Run,
        cache_key: None,
        doc_key: Some(PathBuf::from("note.md")),
        bytes_received: 0,
        http_cache_meta: None,
    });
    crate::commands::db::handle_db_block_result(&mut h.app, segment_idx, kind, Ok(response));
}

#[tokio::test(flavor = "multi_thread")]
async fn explain_and_override_runs_keep_the_shape_only() {
    let mut h = ready().await;
    let before = refreshes(&h);
    let rows = vec![json!({ "id": 1, "name": "ana" })];
    let select = DbResponse::single_select(Vec::new(), rows, false, 2);
    finish_without_row(&mut h, "pick", DbBlockResultKind::Run, select);
    assert_eq!(
        shape(&h.app, "pick").await["results"][0]["rows"][0]["name"],
        "string"
    );
    h.server
        .wait_for(|m| m.iter().filter(|m| m["method"] == "httui/refresh").count() > before)
        .await;

    let plan = DbResponse::single_select(Vec::new(), vec![json!({ "detail": "SCAN t" })], false, 1);
    finish_without_row(&mut h, "ins", DbBlockResultKind::Explain, plan);
    let deadline = Instant::now() + WAIT;
    while shape(&h.app, "ins").await.get("plan").is_none() {
        assert!(Instant::now() < deadline, "no plan in the shape");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    let pool = h.app.pool_manager.app_pool();
    for alias in ["pick", "ins"] {
        let row = get_latest_block_result_by_alias(pool, "note.md", alias)
            .await
            .unwrap();
        assert!(row.is_none(), "`{alias}` has no row");
    }
}
