use std::path::PathBuf;
use std::time::Duration;

use httui_core::db::init_db;
use tempfile::TempDir;
use tokio::sync::mpsc::UnboundedReceiver;

use super::*;
use crate::buffer::{Cursor, Segment};
use crate::config::Config;
use crate::event::AppEvent;
use crate::modal::Modal;
use crate::vault::ResolvedVault;

const WAIT: Duration = Duration::from_secs(15);

struct Fixture {
    app: App,
    rx: UnboundedReceiver<AppEvent>,
    _data: TempDir,
    _vault: TempDir,
}

/// `note.md` holding `note`, over a SQLite `local` whose table `t` has
/// ids 1..=`rows`.
async fn fixture(note: &str, rows: i64) -> Fixture {
    let data = TempDir::new().unwrap();
    let vault = TempDir::new().unwrap();
    let db = vault.path().join("data.db");
    let seed = sqlx::SqlitePool::connect(&format!("sqlite://{}?mode=rwc", db.display()))
        .await
        .unwrap();
    sqlx::query("CREATE TABLE t (id INTEGER PRIMARY KEY)")
        .execute(&seed)
        .await
        .unwrap();
    for id in 1..=rows {
        sqlx::query("INSERT INTO t (id) VALUES (?)")
            .bind(id)
            .execute(&seed)
            .await
            .unwrap();
    }
    seed.close().await;
    std::fs::write(
        vault.path().join("connections.toml"),
        format!(
            "version = \"1\"\n\n[connections.local]\ntype = \"sqlite\"\npath = \"{}\"\nread_only = false\n",
            db.display()
        ),
    )
    .unwrap();
    std::fs::write(vault.path().join("note.md"), note).unwrap();
    let pool = init_db(data.path()).await.unwrap();
    let mut app = App::new(
        Config::default(),
        ResolvedVault {
            vault: vault.path().to_path_buf(),
        },
        pool,
    );
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    app.event_sender = Some(tx);
    app.open_document(PathBuf::from("note.md"), true).unwrap();
    Fixture {
        app,
        rx,
        _data: data,
        _vault: vault,
    }
}

fn first_block(app: &App) -> usize {
    app.document()
        .unwrap()
        .segments()
        .iter()
        .position(Segment::is_block)
        .unwrap()
}

/// Fold DB results until nothing runs and no export waits.
async fn settle(f: &mut Fixture) {
    while f.app.running_query.is_some() || f.app.pending_db_export.is_some() {
        let event = tokio::time::timeout(WAIT, f.rx.recv())
            .await
            .expect("query finished in time")
            .expect("channel open");
        if let AppEvent::DbBlockResult {
            segment_idx,
            kind,
            outcome,
        } = event
        {
            super::super::handle_db_block_result(&mut f.app, segment_idx, kind, outcome);
        }
    }
}

fn rows_of(app: &App, idx: usize) -> usize {
    app.document()
        .unwrap()
        .block_at(idx)
        .unwrap()
        .active_rows()
        .len()
}

fn status(app: &App) -> String {
    app.status_message
        .as_ref()
        .map(|s| s.text.clone())
        .unwrap_or_default()
}

fn export_csv(app: &mut App, idx: usize) {
    app.document_mut().unwrap().set_cursor(Cursor::InBlock {
        segment_idx: idx,
        offset: 0,
    });
    super::super::open_export_picker(app).unwrap();
    let Some(Modal::DbExportPicker(state)) = app.modal.as_mut() else {
        panic!("picker not open: {:?}", app.modal);
    };
    state.selected = state
        .formats
        .iter()
        .position(|f| *f == BlockExportFormat::Csv)
        .unwrap();
    super::super::confirm_export_picker(app);
}

const PAGED: &str =
    "```db-sqlite alias=all connection=local limit=2\nSELECT id FROM t ORDER BY id\n```\n";

#[tokio::test(flavor = "multi_thread")]
async fn export_fetches_the_rows_a_scroll_has_not_loaded() {
    let mut f = fixture(PAGED, 7).await;
    let idx = first_block(&f.app);
    crate::commands::db::run_db_block_inner(&mut f.app, idx, false, None, false);
    settle(&mut f).await;
    assert_eq!(
        rows_of(&f.app, idx),
        2,
        "one display page: {}",
        status(&f.app)
    );

    export_csv(&mut f.app, idx);
    assert!(
        f.app.pending_db_export.is_some(),
        "waits for the rest: {}",
        status(&f.app)
    );
    assert_eq!(status(&f.app), "export: fetching rows after 2…");
    settle(&mut f).await;

    let csv = crate::clipboard::test_text();
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(lines.len(), 8, "header + 7 rows: {csv}");
    assert_eq!(lines[7], "7");
    assert_eq!(
        status(&f.app),
        format!("copied CSV (7 rows, {} bytes) to clipboard", csv.len())
    );
    assert_eq!(rows_of(&f.app, idx), 7, "the pages land in the result too");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_fully_loaded_result_exports_right_away() {
    let mut f = fixture(PAGED, 2).await;
    let idx = first_block(&f.app);
    crate::commands::db::run_db_block_inner(&mut f.app, idx, false, None, false);
    settle(&mut f).await;

    export_csv(&mut f.app, idx);
    assert!(f.app.pending_db_export.is_none());
    assert!(f.app.running_query.is_none(), "no extra query");
    assert_eq!(crate::clipboard::test_text().lines().count(), 3);
}

/// A seeded paged result on the first block, no query run.
async fn with_pending(rows: usize) -> (Fixture, usize) {
    let mut f = fixture(PAGED, 0).await;
    let idx = first_block(&f.app);
    let rows: Vec<serde_json::Value> = (0..rows).map(|i| serde_json::json!({"id": i})).collect();
    if let Some(b) = f.app.document_mut().unwrap().block_at_mut(idx) {
        b.cached_result = Some(serde_json::json!({
            "results": [{"kind": "select", "columns": [{"name": "id", "type": "INTEGER"}],
                         "rows": rows, "has_more": true}]
        }));
    }
    f.app.pending_db_export = Some(PendingDbExport {
        segment_idx: idx,
        doc_key: f.app.active_doc_key(),
        format: BlockExportFormat::Json,
    });
    (f, idx)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_page_stops_the_export() {
    let (mut f, idx) = with_pending(2).await;
    let key = f.app.active_doc_key();
    on_page(
        &mut f.app,
        idx,
        key.as_deref(),
        Err("Request cancelled".into()),
    );
    assert!(f.app.pending_db_export.is_none());
    assert_eq!(status(&f.app), "export stopped: Request cancelled");
}

#[tokio::test(flavor = "multi_thread")]
async fn pages_of_other_blocks_leave_the_export_waiting() {
    let (mut f, idx) = with_pending(2).await;
    let key = f.app.active_doc_key();
    on_page(&mut f.app, idx + 1, key.as_deref(), Ok(false));
    on_page(
        &mut f.app,
        idx,
        Some(std::path::Path::new("/elsewhere.md")),
        Ok(false),
    );
    assert!(f.app.pending_db_export.is_some());
    assert_eq!(crate::clipboard::test_text(), "");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_last_page_completes_the_export() {
    let (mut f, idx) = with_pending(3).await;
    let key = f.app.active_doc_key();
    on_page(&mut f.app, idx, key.as_deref(), Ok(false));
    assert!(f.app.pending_db_export.is_none());
    let json: serde_json::Value = serde_json::from_str(&crate::clipboard::test_text()).unwrap();
    assert_eq!(json.as_array().map(Vec::len), Some(3));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_vanished_block_stops_the_export() {
    let (mut f, idx) = with_pending(2).await;
    let key = f.app.active_doc_key();
    if let Some(p) = f.app.pending_db_export.as_mut() {
        p.segment_idx = idx + 40;
    }
    on_page(&mut f.app, idx + 40, key.as_deref(), Ok(true));
    assert!(f.app.pending_db_export.is_none());
    assert_eq!(status(&f.app), "export stopped: the block is gone");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_page_that_cannot_be_asked_for_stops_the_export() {
    let (mut f, idx) = with_pending(2).await;
    if let Some(b) = f.app.document_mut().unwrap().block_at_mut(idx) {
        b.params["query"] = serde_json::Value::String(String::new());
    }
    let key = f.app.active_doc_key();
    on_page(&mut f.app, idx, key.as_deref(), Ok(true));
    assert!(f.app.pending_db_export.is_none());
    assert_eq!(status(&f.app), "export: empty SQL");
}
