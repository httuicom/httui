use super::*;
use crate::app::{AppView, BlockIndex, BlockRef, BlocksWorkspace};
use crate::buffer::Segment;
use crate::config::Config;
use crate::vault::ResolvedVault;
use httui_core::db::init_db;
use serde_json::json;
use tempfile::TempDir;

const MD: &str = "# q\n\n```db-postgres alias=q connection=c\nSELECT 1; UPDATE t SET a = 1 WHERE id = 2; SELECT 2\n```\n";

async fn app() -> (App, TempDir, TempDir) {
    let data = TempDir::new().unwrap();
    let vault = TempDir::new().unwrap();
    std::fs::write(vault.path().join("q.md"), MD).unwrap();
    let pool = init_db(data.path()).await.unwrap();
    let resolved = ResolvedVault {
        vault: vault.path().to_path_buf(),
    };
    let mut app = App::new(Config::default(), resolved, pool);
    let doc = app.document_mut().unwrap();
    let seg = block_seg(doc);
    doc.block_at_mut(seg).unwrap().cached_result = Some(json!({"results": [
        {"kind": "select", "columns": [], "rows": [{"a": 1}, {"a": 2}], "has_more": false},
        {"kind": "mutation", "rows_affected": 4},
        {"kind": "select", "columns": [], "rows": [{"b": 9}], "has_more": false}
    ], "stats": {"elapsed_ms": 3}}));
    (app, data, vault)
}

fn block_seg(doc: &crate::buffer::Document) -> usize {
    doc.segments()
        .iter()
        .position(|s| matches!(s, Segment::Block(_)))
        .unwrap()
}

fn active_idx(app: &App) -> usize {
    let doc = app.document().unwrap();
    doc.block_at(block_seg(doc)).unwrap().active_result_index()
}

#[tokio::test(flavor = "multi_thread")]
async fn doc_cycles_the_block_under_the_cursor_and_parks_the_row_cursor() {
    let (mut app, _d, _v) = app().await;
    let seg = block_seg(app.document().unwrap());
    app.document_mut()
        .unwrap()
        .set_cursor(Cursor::InBlockResult {
            segment_idx: seg,
            row: 1,
        });
    cycle_result_set(&mut app, 1);
    assert_eq!(active_idx(&app), 1);
    // Mutation has no rows → the cursor leaves the (gone) row.
    assert_eq!(
        app.document().unwrap().cursor(),
        Cursor::InBlock {
            segment_idx: seg,
            offset: 0
        }
    );
    assert!(app
        .status_message
        .as_ref()
        .is_some_and(|m| format!("{m:?}").contains("result 2/3")));
    cycle_result_set(&mut app, 1);
    cycle_result_set(&mut app, 1);
    assert_eq!(active_idx(&app), 0, "wraps around");
    cycle_result_set(&mut app, -1);
    assert_eq!(active_idx(&app), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn doc_in_prose_is_a_noop() {
    let (mut app, _d, _v) = app().await;
    app.document_mut().unwrap().set_cursor(Cursor::InProse {
        segment_idx: 0,
        offset: 0,
    });
    cycle_result_set(&mut app, 1);
    assert_eq!(active_idx(&app), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn blocks_view_cycles_the_selected_block() {
    let (mut app, _d, _v) = app().await;
    app.set_view(AppView::Blocks);
    app.blocks_workspace = Some(BlocksWorkspace::new(BlockIndex::build(&app.vault_path)));
    {
        let pane = app.active_pane_mut().unwrap();
        pane.block_selected = Some(BlockRef {
            file_idx: 0,
            block_idx: 0,
        });
        pane.block_row = 1;
    }
    cycle_result_set(&mut app, 1);
    assert_eq!(active_idx(&app), 1);
    assert_eq!(app.active_pane().unwrap().block_row, 0);
}

#[test]
fn vim_g_parens_map_to_result_set_actions() {
    use crate::input::action::Action;
    use crate::input::registry::keymap::{Hit, Keymap, Layer, Situation};
    use crate::input::registry::{Ctx, Profile};
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    let key = |c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE);
    let sit = Situation {
        layers: vec![Layer::Ctx(Ctx::EDITOR)],
        blocks_layers: 0,
        typing: false,
        global_only: false,
        insert: false,
    };
    let km = Keymap::defaults();
    let hit = |c| km.lookup(Profile::Vim, &sit, &[key('g'), key(c)]);
    assert_eq!(hit(')'), Some((0, Hit::Exact(Action::ResultSetNext))));
    assert_eq!(hit('('), Some((0, Hit::Exact(Action::ResultSetPrev))));
}
