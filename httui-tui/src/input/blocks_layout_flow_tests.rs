//! BLOCKS view region layout on a real render: request and response
//! side by side in a wide pane, stacked in a narrow one with the body
//! editor growing as its text grows.

use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use httui_core::db::init_db;
use ratatui::backend::TestBackend;
use ratatui::Terminal;
use tempfile::TempDir;

use crate::app::{App, AppView, EditField, EditSubMode, RegionEdit, TextInput};
use crate::buffer::{Cursor, Document};
use crate::config::{Config, EditorMode};
use crate::input::scope::dispatch;
use crate::vault::ResolvedVault;

const NOTE: &str = "# api\n\n```http alias=create\nPOST https://one.example/users\nContent-Type: application/json\n\n{\"name\": \"ana\"}\n```\n";

const W: u16 = 200;
const H: u16 = 40;

async fn app_in_blocks(cfg: Config) -> (App, TempDir, TempDir) {
    app_in_blocks_on(cfg, NOTE).await
}

async fn app_in_blocks_on(cfg: Config, note: &str) -> (App, TempDir, TempDir) {
    let data = TempDir::new().unwrap();
    let vault = TempDir::new().unwrap();
    std::fs::write(vault.path().join("api.md"), note).unwrap();
    let pool = init_db(data.path()).await.unwrap();
    let resolved = ResolvedVault {
        vault: vault.path().to_path_buf(),
    };
    let mut app = App::new(cfg, resolved, pool);
    app.config.editor.mode = EditorMode::Vim;
    app.open_document(PathBuf::from("api.md"), true).unwrap();
    let doc = app.document_mut().unwrap();
    let idx = doc.segments().iter().position(|s| s.is_block()).unwrap();
    doc.set_cursor(Cursor::InBlock {
        segment_idx: idx,
        offset: 0,
    });
    for c in "go".chars() {
        dispatch(
            &mut app,
            KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE),
        );
    }
    assert_eq!(app.view(), AppView::Blocks);
    (app, data, vault)
}

fn screen_rows(app: &mut App) -> Vec<String> {
    let mut terminal = Terminal::new(TestBackend::new(W, H)).unwrap();
    terminal.draw(|f| crate::ui::render(f, app)).unwrap();
    let buf = terminal.backend().buffer().clone();
    (0..H)
        .map(|y| (0..W).map(|x| buf[(x, y)].symbol().to_string()).collect())
        .collect()
}

/// Row index of the first line containing `needle`.
fn row_of(rows: &[String], needle: &str) -> usize {
    rows.iter()
        .position(|r| r.contains(needle))
        .unwrap_or_else(|| panic!("{needle:?} not on screen:\n{}", rows.join("\n")))
}

fn edit_body(app: &mut App, text: &str) {
    app.active_pane_mut().unwrap().block_edit = Some(Box::new(RegionEdit {
        field: EditField::HttpBody,
        input: TextInput {
            doc: Document::from_markdown(text).unwrap(),
            sub_mode: EditSubMode::Insert,
        },
    }));
}

/// The request region's tab row (`Params · Headers · Body`).
const REQUEST: &str = "Params";
/// The response region's tab row (`Body · Headers · Cookies · …`).
const RESPONSE: &str = "Cookies";

#[tokio::test(flavor = "multi_thread")]
async fn a_wide_pane_shows_request_and_response_side_by_side() {
    let (mut app, _d, _v) = app_in_blocks(Config::default()).await;
    let rows = screen_rows(&mut app);
    let req = row_of(&rows, REQUEST);
    let resp = row_of(&rows, RESPONSE);
    assert_eq!(req, resp, "same row:\n{}", rows.join("\n"));
    let line = &rows[req];
    assert!(
        line.find(REQUEST).unwrap() < line.find(RESPONSE).unwrap(),
        "request on the left: {line}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_narrow_pane_stacks_and_the_body_editor_grows_with_its_text() {
    let mut cfg = Config::default();
    cfg.blocks.side_by_side_min_width = 0;
    let (mut app, _d, _v) = app_in_blocks(cfg).await;
    let rows = screen_rows(&mut app);
    let req = row_of(&rows, REQUEST);
    let resp = row_of(&rows, RESPONSE);
    assert_eq!(resp - req, 7, "tab row + rule + 5-line minimum");

    edit_body(&mut app, "{\n}");
    let rows = screen_rows(&mut app);
    assert_eq!(
        row_of(&rows, RESPONSE) - req,
        7,
        "2 lines + 3 spare fit the minimum"
    );

    edit_body(&mut app, "{\n  \"name\": \"ana\"\n}");
    let rows = screen_rows(&mut app);
    assert_eq!(
        row_of(&rows, RESPONSE) - req,
        8,
        "a 3rd line grows the editor"
    );

    let ten: Vec<String> = (0..10).map(|i| format!("line {i}")).collect();
    edit_body(&mut app, &ten.join("\n"));
    let rows = screen_rows(&mut app);
    assert_eq!(
        row_of(&rows, RESPONSE) - req,
        15,
        "10 lines + 3 spare + tab row + rule"
    );

    let many: Vec<String> = (0..60).map(|i| format!("line {i}")).collect();
    edit_body(&mut app, &many.join("\n"));
    let rows = screen_rows(&mut app);
    let body_h = row_of(&rows, RESPONSE) - req;
    assert!(
        body_h <= (H as usize) / 2,
        "capped at half the pane: {body_h}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_settings_values_drive_the_layout() {
    let mut cfg = Config::default();
    cfg.blocks.side_by_side_min_width = 0;
    cfg.blocks.input_min_rows = 10;
    let (mut app, _d, _v) = app_in_blocks(cfg).await;
    let rows = screen_rows(&mut app);
    assert_eq!(row_of(&rows, RESPONSE) - row_of(&rows, REQUEST), 12);

    app.config.blocks.side_by_side_min_width = 100;
    let rows = screen_rows(&mut app);
    assert_eq!(row_of(&rows, RESPONSE), row_of(&rows, REQUEST));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_query_editor_grows_the_same_way_in_a_db_block() {
    let mut cfg = Config::default();
    cfg.blocks.side_by_side_min_width = 0;
    let note = "# db\n\n```db-sqlite alias=q connection=local\nSELECT 1\n```\n";
    let (mut app, _d, _v) = app_in_blocks_on(cfg, note).await;
    let rows = screen_rows(&mut app);
    let query = row_of(&rows, "Query");
    assert_eq!(
        row_of(&rows, "Messages") - query,
        7,
        "tab row + rule + 5-line minimum"
    );

    let ten: Vec<String> = (0..10).map(|i| format!("AND c{i} = 1")).collect();
    app.active_pane_mut().unwrap().block_edit = Some(Box::new(RegionEdit {
        field: EditField::DbQuery,
        input: TextInput {
            doc: Document::from_markdown(&ten.join("\n")).unwrap(),
            sub_mode: EditSubMode::Insert,
        },
    }));
    let rows = screen_rows(&mut app);
    assert_eq!(row_of(&rows, "Messages") - query, 15);
}

const PARAMS_NOTE: &str = "# api\n\n```http alias=get_user\nGET https://one.example/users/42?expand=plan&limit=5\nAccept: application/json\n```\n";

#[tokio::test(flavor = "multi_thread")]
async fn query_params_show_in_the_request_card_while_the_url_is_focused() {
    let (mut app, _d, _v) = app_in_blocks_on(Config::default(), PARAMS_NOTE).await;
    app.active_pane_mut().unwrap().block_region = 0;
    let rows = screen_rows(&mut app);
    let tabs = row_of(&rows, "Params");
    assert!(rows[tabs].contains("Headers"), "{}", rows[tabs]);
    let expand = row_of(&rows, "expand");
    assert!(rows[expand].contains("plan"), "{}", rows[expand]);
    assert!(rows[row_of(&rows, "limit")].contains('5'));
    assert!(expand > tabs, "params under the tab row");
    assert!(
        !rows[row_of(&rows, "get_user")].contains("expand"),
        "the header URL stays without the query"
    );

    app.active_pane_mut().unwrap().block_region = 1;
    let rows = screen_rows(&mut app);
    assert!(rows.iter().any(|r| r.contains("Accept")));
    assert!(
        !rows.iter().any(|r| r.contains("expand")),
        "Headers replace Params"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn without_params_the_url_focus_keeps_the_last_visited_tab() {
    let (mut app, _d, _v) = app_in_blocks(Config::default()).await;
    app.active_pane_mut().unwrap().block_region = 0;
    let rows = screen_rows(&mut app);
    assert!(rows.iter().any(|r| r.contains("Content-Type")), "Headers");
    assert!(!rows.iter().any(|r| r.contains("(no query params)")));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_db_result_summary_sits_in_the_card_footer() {
    let note = "# db\n\n```db-sqlite alias=q connection=local\nSELECT 1\n```\n";
    let (mut app, _d, _v) = app_in_blocks_on(Config::default(), note).await;
    screen_rows(&mut app);
    let doc = app.active_pane_mut().unwrap().document.as_mut().unwrap();
    let idx = crate::app::block_segment(doc, 0, "db-sqlite").unwrap();
    doc.block_at_mut(idx).unwrap().cached_result = Some(serde_json::json!({
        "results": [{"kind": "select", "rows": [{"a": 1}, {"a": 2}]}],
        "stats": {"elapsed_ms": 7}
    }));
    let rows = screen_rows(&mut app);
    let footer = &rows[row_of(&rows, "connected")];
    assert!(footer.contains("2 rows · 7ms"), "{footer}");
    assert!(!rows[row_of(&rows, "Messages")].contains("rows"));
}

#[tokio::test(flavor = "multi_thread")]
async fn block_settings_change_the_method_in_blocks_view() {
    let (mut app, _d, _v) = app_in_blocks(Config::default()).await;
    let header = |app: &mut App| {
        let rows = screen_rows(app);
        rows[row_of(&rows, "HTTP")].clone()
    };
    assert!(header(&mut app).contains("POST"));
    dispatch(
        &mut app,
        KeyEvent::new(KeyCode::Char(','), KeyModifiers::ALT),
    );
    assert!(matches!(
        app.modal,
        Some(crate::modal::Modal::DbSettings(_))
    ));
    let rows = screen_rows(&mut app);
    assert_eq!(
        row_of(&rows, "Block settings"),
        row_of(&rows, "create  ·") + 1,
        "the popup opens right under the block's header"
    );
    // The alias comes first: rename it, then Tab to the method.
    dispatch(
        &mut app,
        KeyEvent::new(KeyCode::Char('2'), KeyModifiers::NONE),
    );
    dispatch(&mut app, KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
    let rows = screen_rows(&mut app).join("\n");
    assert!(
        rows.contains("Method") && rows.contains("◂ POST ▸"),
        "{rows}"
    );
    for code in [KeyCode::Right, KeyCode::Char(' '), KeyCode::Left] {
        dispatch(&mut app, KeyEvent::new(code, KeyModifiers::NONE));
    }
    dispatch(&mut app, KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(app.modal.is_none());
    let line = header(&mut app);
    assert!(line.contains("create2") && line.contains("PUT"), "{line}");
    assert!(line.contains('•'), "the unsaved draft is marked: {line}");
    let draft = app.active_pane().unwrap().block_draft.as_ref().unwrap();
    assert_eq!(draft.block.params["method"], "PUT");
    assert_eq!(draft.block.alias.as_deref(), Some("create2"));
    assert_eq!(
        app.status_message.as_ref().map(|s| s.text.as_str()),
        Some("settings saved · alias create2 · method PUT"),
        "only the fields that changed are reported"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn block_settings_open_under_the_focused_split() {
    let (mut app, _d, _v) = app_in_blocks(Config::default()).await;
    dispatch(
        &mut app,
        KeyEvent::new(KeyCode::Char('w'), KeyModifiers::CONTROL),
    );
    dispatch(
        &mut app,
        KeyEvent::new(KeyCode::Char('s'), KeyModifiers::NONE),
    );
    let rows = screen_rows(&mut app);
    let headers: Vec<usize> = (0..rows.len())
        .filter(|&i| rows[i].contains("create  ·"))
        .collect();
    assert_eq!(headers.len(), 2, "both panes show the block");
    dispatch(
        &mut app,
        KeyEvent::new(KeyCode::Char(','), KeyModifiers::ALT),
    );
    let rows = screen_rows(&mut app);
    let title = row_of(&rows, "Block settings");
    assert!(
        title == headers[0] + 1 || title == headers[1] + 1,
        "under one of the headers: {title} vs {headers:?}"
    );
    // Focus moves to the other pane: the popup follows it. (vim: the
    // first Esc leaves the field's INSERT, the second closes.)
    dispatch(&mut app, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    dispatch(&mut app, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert!(app.modal.is_none());
    dispatch(
        &mut app,
        KeyEvent::new(KeyCode::Char('w'), KeyModifiers::CONTROL),
    );
    dispatch(
        &mut app,
        KeyEvent::new(KeyCode::Char('w'), KeyModifiers::NONE),
    );
    dispatch(
        &mut app,
        KeyEvent::new(KeyCode::Char(','), KeyModifiers::ALT),
    );
    let rows = screen_rows(&mut app);
    let other = row_of(&rows, "Block settings");
    assert_ne!(other, title, "the popup follows the focused pane");
    assert!(other == headers[0] + 1 || other == headers[1] + 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn block_settings_open_in_the_focused_doc_split() {
    let data = TempDir::new().unwrap();
    let vault = TempDir::new().unwrap();
    std::fs::write(vault.path().join("api.md"), NOTE).unwrap();
    let pool = init_db(data.path()).await.unwrap();
    let resolved = ResolvedVault {
        vault: vault.path().to_path_buf(),
    };
    let mut app = App::new(Config::default(), resolved, pool);
    app.config.editor.mode = EditorMode::Vim;
    app.open_document(PathBuf::from("api.md"), true).unwrap();
    let ctrl_w = |app: &mut App, c: char| {
        dispatch(
            app,
            KeyEvent::new(KeyCode::Char('w'), KeyModifiers::CONTROL),
        );
        dispatch(app, KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
    };
    let popup_col = |app: &mut App| {
        let doc = app.document_mut().unwrap();
        let idx = doc.segments().iter().position(|s| s.is_block()).unwrap();
        doc.set_cursor(Cursor::InBlock {
            segment_idx: idx,
            offset: 0,
        });
        dispatch(app, KeyEvent::new(KeyCode::Char(','), KeyModifiers::ALT));
        assert!(matches!(
            app.modal,
            Some(crate::modal::Modal::DbSettings(_))
        ));
        let rows = screen_rows(app);
        let col = rows[row_of(&rows, "Block settings")].find("Block settings");
        dispatch(app, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        dispatch(app, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(app.modal.is_none());
        col.unwrap()
    };
    ctrl_w(&mut app, 'v');
    ctrl_w(&mut app, 'l');
    let right = popup_col(&mut app);
    ctrl_w(&mut app, 'h');
    let left = popup_col(&mut app);
    assert!(
        right > left + (W as usize) / 4,
        "the popup opens in the focused pane: right {right}, left {left}"
    );
}
