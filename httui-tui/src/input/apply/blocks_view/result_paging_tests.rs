use std::time::Duration;

use httui_core::db::init_db;
use tempfile::TempDir;
use tokio::sync::mpsc::UnboundedReceiver;

use crate::app::App;
use crate::config::Config;
use crate::event::AppEvent;
use crate::input::action::Action;
use crate::input::apply::blocks_view::{apply_blocks_view, with_note_document};
use crate::vault::ResolvedVault;

const WAIT: Duration = Duration::from_secs(15);

struct Fixture {
    app: App,
    rx: UnboundedReceiver<AppEvent>,
    idx: usize,
    _data: TempDir,
    _vault: TempDir,
}

/// BLOCKS view on the only block of `data.md` — `SELECT id FROM t`
/// with `limit`, over a SQLite table of ids 1..=`rows` — already run
/// and parked on its Result band.
async fn on_result(limit: u64, rows: i64) -> Fixture {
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
    let note = format!(
        "# data\n\n```db-sqlite alias=all connection=local limit={limit}\nSELECT id FROM t ORDER BY id\n```\n"
    );
    std::fs::write(vault.path().join("data.md"), &note).unwrap();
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

    apply_blocks_view(&mut app, Action::ToggleAppView);
    let sel = crate::app::BlockRef {
        file_idx: 0,
        block_idx: 0,
    };
    if let Some(ws) = app.blocks_workspace.as_mut() {
        ws.selected = Some(sel);
    }
    let doc = crate::buffer::Document::from_markdown(&note).unwrap();
    let idx = doc
        .segments()
        .iter()
        .position(crate::buffer::Segment::is_block)
        .unwrap();
    if let Some(p) = app.active_pane_mut() {
        p.block_selected = Some(sel);
        p.document = Some(doc);
        p.document_path = Some(vault.path().join("data.md"));
        p.block_region = 2;
        p.block_row = 0;
    }
    let mut f = Fixture {
        app,
        rx,
        idx,
        _data: data,
        _vault: vault,
    };
    with_note_document(&mut f.app, |app| {
        crate::commands::db::run_db_block_inner(app, idx, false, None, false)
    });
    settle(&mut f).await;
    f
}

async fn settle(f: &mut Fixture) {
    while f.app.running_query.is_some() {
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
            crate::commands::db::handle_db_block_result(&mut f.app, segment_idx, kind, outcome);
        }
    }
}

fn loaded(f: &Fixture) -> usize {
    f.app
        .active_pane()
        .and_then(|p| p.document.as_ref())
        .and_then(|d| d.block_at(f.idx))
        .map(|b| b.active_rows().len())
        .unwrap_or(0)
}

fn at(f: &Fixture) -> (usize, usize) {
    let p = f.app.active_pane().unwrap();
    (p.block_region, p.block_row)
}

#[tokio::test(flavor = "multi_thread")]
async fn scrolling_a_result_loads_its_next_pages() {
    let mut f = on_result(2, 7).await;
    assert_eq!(loaded(&f), 2);
    for _ in 0..7 {
        apply_blocks_view(&mut f.app, Action::BlocksPaneRowDown);
        settle(&mut f).await;
    }
    assert_eq!(loaded(&f), 7, "every page came in");
    assert_eq!(at(&f), (2, 6), "the cursor walked to the last row");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_last_loaded_row_waits_for_the_page_in_flight() {
    let mut f = on_result(2, 7).await;
    apply_blocks_view(&mut f.app, Action::BlocksPaneRowDown);
    assert!(f.app.running_query.is_some(), "the next page is asked for");
    assert_eq!(at(&f), (2, 1));
    apply_blocks_view(&mut f.app, Action::BlocksPaneRowDown);
    assert_eq!(at(&f), (2, 1), "stays on the result while the page loads");
    settle(&mut f).await;
    apply_blocks_view(&mut f.app, Action::BlocksPaneRowDown);
    assert_eq!(at(&f), (2, 2), "moves on into the new rows");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_result_without_more_pages_asks_for_nothing() {
    let mut f = on_result(100, 3).await;
    assert_eq!(loaded(&f), 3);
    for _ in 0..2 {
        apply_blocks_view(&mut f.app, Action::BlocksPaneRowDown);
    }
    assert_eq!(at(&f), (2, 2));
    apply_blocks_view(&mut f.app, Action::BlocksPaneRowDown);
    assert!(f.app.running_query.is_none(), "nothing more to load");
    assert_eq!(at(&f), (2, 2), "the result is a DB block's last band");
}
