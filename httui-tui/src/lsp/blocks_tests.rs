//! BLOCKS panes against the fake server: the document each pane syncs,
//! completion and hover in an open field or on the focused one, and the
//! references behind the "used by" footer.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{backend::TestBackend, Terminal};
use serde_json::{json, Value};

use super::blocks::blocks_uri;
use super::fake_server::{HOVER_MARKDOWN, REFERENCE_RANGE};
use super::harness::{app_over, Harness};
use super::*;
use crate::app::{App, AppView, BlockIndex, BlockRef, BlocksWorkspace, StatusKind};
use crate::modal::Modal;

const REFS_NOTE: &str = "```http alias=login\nPOST https://x.test/login\n```\n\n\
```http alias=me\nGET https://x.test/users\nAccept: */*\n```\n";

/// `login` is referenced on line 8, where the fake's one reference sits.
const FOOTER_NOTE: &str = "```http alias=login\nPOST https://x.test/login\n```\n\n\
prose\n\nmore prose\n```http alias=me\nGET https://x.test/users/{{login.response.body.id}}\n```\n";

const SQL_NOTE: &str = "__sql__\n\n```db-sqlite alias=q\nSELECT se\n```\n";

fn press(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    crate::input::scope::dispatch(app, KeyEvent::new(code, modifiers));
}

fn type_text(app: &mut App, text: &str) {
    for c in text.chars() {
        press(app, KeyCode::Char(c), KeyModifiers::NONE);
    }
}

/// Show the block aliased `alias` in the focused pane, focus on
/// `region` (row 0, value column).
fn open_blocks(app: &mut App, alias: &str, region: usize) {
    app.blocks_workspace = Some(BlocksWorkspace::new(BlockIndex::build(&app.vault_path)));
    let ws = app.blocks_workspace.as_ref().unwrap();
    let (file_idx, block_idx) = ws
        .index
        .files
        .iter()
        .enumerate()
        .find_map(|(fi, f)| {
            let bi = f
                .blocks
                .iter()
                .position(|b| b.alias.as_deref() == Some(alias))?;
            Some((fi, bi))
        })
        .expect("block indexed");
    let pane = app.active_pane_mut().unwrap();
    pane.view = AppView::Blocks;
    pane.block_selected = Some(BlockRef {
        file_idx,
        block_idx,
    });
    pane.block_region = region;
    pane.block_row = 0;
    pane.block_col = 1;
}

async fn ready_on(note: &str, alias: &str, region: usize) -> Harness {
    let mut h = Harness::ready(&[("note.md", note)]).await;
    open_blocks(&mut h.app, alias, region);
    sync_documents(&mut h.app);
    h
}

fn field_text(app: &App) -> String {
    app.active_pane()
        .unwrap()
        .block_edit
        .as_ref()
        .unwrap()
        .current_text()
}

fn popup_labels(app: &App) -> Vec<String> {
    app.completion_popup()
        .map(|p| p.items.iter().map(|i| i.label.clone()).collect())
        .unwrap_or_default()
}

fn last_with<'a>(log: &'a [Value], method: &str) -> &'a Value {
    log.iter().rev().find(|m| m["method"] == method).unwrap()
}

async fn asked(h: &Harness, method: &str, uri: &str, line: u32, character: u32) {
    let want = json!({ "line": line, "character": character });
    h.server
        .wait_for(|log| {
            log.iter().any(|m| {
                m["method"] == method
                    && m["params"]["textDocument"]["uri"] == uri
                    && m["params"]["position"] == want
            })
        })
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_blocks_pane_syncs_its_own_document_until_it_leaves() {
    let mut h = ready_on(REFS_NOTE, "me", 1).await;
    let uri = blocks_uri(&h.uri("note.md"));
    let log = h
        .server
        .wait_for(|log| {
            log.iter()
                .any(|m| m["params"]["textDocument"]["uri"] == uri.as_str())
        })
        .await;
    let open = last_with(&log, "textDocument/didOpen");
    assert_eq!(open["params"]["textDocument"]["uri"], uri.as_str());
    assert_eq!(open["params"]["textDocument"]["text"], REFS_NOTE);
    assert!(h.app.lsp.doc(&h.uri("note.md")).is_some(), "the note stays");

    h.app.active_pane_mut().unwrap().view = AppView::Doc;
    sync_documents(&mut h.app);
    let log = h
        .server
        .wait_for(|log| log.iter().any(|m| m["method"] == "textDocument/didClose"))
        .await;
    let close = last_with(&log, "textDocument/didClose");
    assert_eq!(close["params"]["textDocument"]["uri"], uri.as_str());
    assert!(h.app.lsp.doc(&uri).is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_header_value_completes_refs_at_its_place_in_the_note() {
    let mut h = ready_on(REFS_NOTE, "me", 1).await;
    let uri = blocks_uri(&h.uri("note.md"));
    press(&mut h.app, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(field_text(&h.app), "*/*");
    type_text(&mut h.app, "{{");
    h.pump_until(|app| app.completion_popup().is_some()).await;
    asked(&h, "textDocument/completion", &uri, 6, 13).await;
    let log = h.server.received();
    let change = last_with(&log, "textDocument/didChange");
    assert!(change["params"]["contentChanges"][0]["text"]
        .as_str()
        .unwrap()
        .contains("\nAccept: */*{{"));
    assert_eq!(popup_labels(&h.app), ["API_TOKEN", "req1"]);

    type_text(&mut h.app, "r");
    assert_eq!(popup_labels(&h.app), ["req1"]);
    press(&mut h.app, KeyCode::Enter, KeyModifiers::NONE);
    assert!(h.app.completion_popup().is_none());
    assert!(
        field_text(&h.app).starts_with("*/*{{req1"),
        "{}",
        field_text(&h.app)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_db_query_completes_sql_from_the_server() {
    let mut h = ready_on(SQL_NOTE, "q", 1).await;
    let uri = blocks_uri(&h.uri("note.md"));
    press(&mut h.app, KeyCode::Enter, KeyModifiers::NONE);
    type_text(&mut h.app, "tt");
    h.pump_until(|app| app.completion_popup().is_some()).await;
    asked(&h, "textDocument/completion", &uri, 3, 11).await;
    let popup = h.app.completion_popup().unwrap();
    assert_eq!((popup.segment_idx, popup.anchor_line), (0, 0));
    assert_eq!((popup.anchor_offset, popup.prefix.as_str()), (7, "sett"));
    assert_eq!(popup_labels(&h.app), ["settings", "user_settings"]);
    press(&mut h.app, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(field_text(&h.app), "SELECT settings");
}

#[tokio::test(flavor = "multi_thread")]
async fn standard_ctrl_space_in_an_open_field_asks_without_typing() {
    let mut h = ready_on(SQL_NOTE, "q", 1).await;
    assert_eq!(
        h.app.config.editor.mode,
        crate::config::EditorMode::Standard
    );
    press(&mut h.app, KeyCode::Enter, KeyModifiers::NONE);
    press(&mut h.app, KeyCode::Char(' '), KeyModifiers::CONTROL);
    h.pump_until(|app| app.completion_popup().is_some()).await;
    assert_eq!(h.app.completion_popup().unwrap().prefix, "se");
    assert!(popup_labels(&h.app).contains(&"settings".to_string()));
    assert_eq!(field_text(&h.app), "SELECT se", "the chord typed nothing");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reply_for_a_caret_that_moved_opens_nothing() {
    let mut h = ready_on(REFS_NOTE, "me", 1).await;
    press(&mut h.app, KeyCode::Enter, KeyModifiers::NONE);
    type_text(&mut h.app, "{{");
    press(&mut h.app, KeyCode::Left, KeyModifiers::NONE);
    h.pump_reply().await;
    assert!(h.app.completion_popup().is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn hover_asks_about_the_caret_of_an_open_field() {
    let mut h = ready_on(FOOTER_NOTE, "me", 0).await;
    let uri = blocks_uri(&h.uri("note.md"));
    press(&mut h.app, KeyCode::Enter, KeyModifiers::NONE);
    press(&mut h.app, KeyCode::Char('k'), KeyModifiers::ALT);
    let end = "GET https://x.test/users/{{login.response.body.id}}".len() as u32;
    asked(&h, "textDocument/hover", &uri, 8, end).await;
    h.pump_until(|app| matches!(app.modal, Some(Modal::Hover(_))))
        .await;
    let Some(Modal::Hover(popup)) = &h.app.modal else {
        unreachable!()
    };
    assert_eq!(popup.markdown, HOVER_MARKDOWN);
    assert_eq!(popup.segment_idx, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn hover_on_a_focused_field_asks_about_its_first_ref() {
    let mut h = ready_on(FOOTER_NOTE, "me", 0).await;
    let uri = blocks_uri(&h.uri("note.md"));
    press(&mut h.app, KeyCode::Char('k'), KeyModifiers::ALT);
    asked(&h, "textDocument/hover", &uri, 8, 27).await;
    h.pump_until(|app| matches!(app.modal, Some(Modal::Hover(_))))
        .await;
    let screen = screen(&mut h.app);
    assert!(screen.contains("hover"), "{screen}");
    assert_opens_below(&screen, "{{login.response.body.id}}");
}

#[tokio::test(flavor = "multi_thread")]
async fn hover_on_a_focused_header_opens_under_its_row() {
    let note = "```http alias=login\nPOST https://x.test/login\n```\n\n\
```http alias=me\nGET https://x.test/users\nX-Ref: {{login.response.body.id}}\n```\n";
    let mut h = ready_on(note, "me", 1).await;
    let uri = blocks_uri(&h.uri("note.md"));
    press(&mut h.app, KeyCode::Char('k'), KeyModifiers::ALT);
    asked(&h, "textDocument/hover", &uri, 6, 9).await;
    h.pump_until(|app| matches!(app.modal, Some(Modal::Hover(_))))
        .await;
    assert_opens_below(&screen(&mut h.app), "{{login.response.body.id}}");
}

/// The hover popup leaves the focused field's text readable and opens
/// on a later row.
fn assert_opens_below(screen: &str, field_text: &str) {
    let rows: Vec<&str> = screen.lines().collect();
    let field = rows
        .iter()
        .position(|r| r.contains(field_text))
        .unwrap_or_else(|| panic!("field text covered:\n{screen}"));
    let border = rows
        .iter()
        .position(|r| r.contains(" hover "))
        .unwrap_or_else(|| panic!("no hover popup:\n{screen}"));
    assert!(border > field, "popup over the field:\n{screen}");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_footer_lists_where_the_alias_is_referenced() {
    let mut h = ready_on(FOOTER_NOTE, "login", 0).await;
    let uri = blocks_uri(&h.uri("note.md"));
    h.pump_until(|app| app.lsp.results().references.contains_key(&uri))
        .await;
    asked(&h, "textDocument/references", &uri, 0, 14).await;
    let log = h.server.received();
    let request = last_with(&log, "textDocument/references");
    assert_eq!(request["params"]["context"]["includeDeclaration"], false);
    let (line, start, end) = REFERENCE_RANGE;
    let stored = &h.app.lsp.results().references[&uri].1.value;
    assert_eq!(
        (stored[0].start, stored[0].end),
        (Position::new(line, start), Position::new(line, end))
    );
    let screen = screen(&mut h.app);
    assert!(screen.contains("↓ response.body.id used by L9"), "{screen}");

    let asked_once = log
        .iter()
        .filter(|m| m["method"] == "textDocument/references")
        .count();
    h.idle(std::time::Duration::from_millis(60)).await;
    let again = h
        .server
        .received()
        .iter()
        .filter(|m| m["method"] == "textDocument/references")
        .count();
    assert_eq!(
        asked_once, again,
        "an unchanged document is not asked again"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn moving_to_another_block_of_the_note_asks_about_its_alias() {
    let mut h = ready_on(FOOTER_NOTE, "login", 0).await;
    let uri = blocks_uri(&h.uri("note.md"));
    h.pump_until(|app| app.lsp.references_for(&uri).is_some())
        .await;
    open_blocks(&mut h.app, "me", 0);
    sync_documents(&mut h.app);
    assert!(
        h.app.lsp.references_for(&uri).is_none(),
        "login's references never show under me"
    );
    h.pump_until(|app| app.lsp.references_for(&uri).is_some())
        .await;
    asked(&h, "textDocument/references", &uri, 7, 14).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn without_a_server_fields_stay_plain_and_say_why() {
    let (mut app, _data, _vault) = app_over(&[("note.md", REFS_NOTE)]).await;
    open_blocks(&mut app, "me", 1);
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    type_text(&mut app, "{{");
    assert!(app.completion_popup().is_none());
    assert!(app.status_message.is_none(), "typing stays quiet");
    app.config.editor.mode = crate::config::EditorMode::Vim;
    app.vim.mode = crate::vim::mode::Mode::Insert;
    press(&mut app, KeyCode::Char(' '), KeyModifiers::CONTROL);
    assert!(app.completion_popup().is_none());
    let status = app.status_message.clone().unwrap();
    assert_eq!(status.kind, StatusKind::Info);
    assert_eq!(
        status.text,
        "completion needs the language server, which isn't ready"
    );
    app.config.editor.mode = crate::config::EditorMode::Standard;
    press(&mut app, KeyCode::Char('k'), KeyModifiers::ALT);
    assert!(app
        .status_message
        .clone()
        .unwrap()
        .text
        .ends_with("language server is off"));
    assert!(crate::lsp::cursor_target(&app).is_none());
    let screen = screen(&mut app);
    assert!(screen.contains("Accept"), "{screen}");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_open_field_types_the_run_and_cancel_letters() {
    let (mut app, _data, _vault) = app_over(&[("note.md", REFS_NOTE)]).await;
    open_blocks(&mut app, "me", 1);
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    type_text(&mut app, "{{r.b");
    assert_eq!(field_text(&app), "*/*{{r.b}}", "the braces auto-close");
}

fn screen(app: &mut App) -> String {
    let (w, h) = (120, 30);
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    terminal.draw(|f| crate::ui::render(f, app)).unwrap();
    let buf = terminal.backend().buffer().clone();
    (0..h)
        .map(|y| (0..w).map(|x| buf[(x, y)].symbol()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}
