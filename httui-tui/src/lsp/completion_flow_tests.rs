//! DOC-view completion end to end: keys through the input scopes, the
//! request to the fake server, its reply into the popup.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use serde_json::{json, Value};

use super::harness::{app_over, Harness};
use super::*;
use crate::app::{App, ConfirmPayload, ConfirmPromptState};
use crate::buffer::{Cursor, Segment};
use crate::config::EditorMode;
use crate::input::action::Action;
use crate::modal::Modal;
use crate::sql_completion::CompletionKind;

fn press(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    crate::input::scope::dispatch(app, KeyEvent::new(code, modifiers));
}

fn type_text(app: &mut App, text: &str) {
    for c in text.chars() {
        press(app, KeyCode::Char(c), KeyModifiers::NONE);
    }
}

/// Park the cursor right after `needle`, which sits in a block.
fn cursor_after(app: &mut App, needle: &str) {
    let doc = app.tabs.active_document_mut().unwrap();
    let (segment_idx, offset) = doc
        .segments()
        .iter()
        .enumerate()
        .find_map(|(i, seg)| match seg {
            Segment::Block(b) => {
                let raw = b.raw.to_string();
                let end = raw.find(needle)? + needle.len();
                Some((i, raw[..end].chars().count()))
            }
            Segment::Prose(_) => None,
        })
        .expect("needle inside a block");
    doc.set_cursor(Cursor::InBlock {
        segment_idx,
        offset,
    });
}

fn popup_labels(app: &App) -> Vec<String> {
    app.completion_popup()
        .map(|p| p.items.iter().map(|i| i.label.clone()).collect())
        .unwrap_or_default()
}

fn source(app: &App) -> String {
    app.document().unwrap().source_text()
}

/// Until the fake has read a completion request at `pos`.
async fn asked_at(h: &Harness, line: u32, character: u32) {
    let want = json!({ "line": line, "character": character });
    h.server
        .wait_for(|m| {
            m.iter().any(|m| {
                m["method"] == "textDocument/completion" && m["params"]["position"] == want
            })
        })
        .await;
}

fn completions_sent(messages: &[Value]) -> usize {
    messages
        .iter()
        .filter(|m| m["method"] == "textDocument/completion")
        .count()
}

async fn popup_open(h: &mut Harness) {
    h.pump_until(|app| app.completion_popup().is_some()).await;
}

const SQL_NOTE: &str = "__sql__\n\n```db-postgres alias=q\nSELECT 'é🎉', se\n```\n";

#[tokio::test(flavor = "multi_thread")]
async fn typing_in_a_db_block_asks_at_the_cursor_and_ranks_the_reply() {
    let mut h = Harness::ready(&[("note.md", SQL_NOTE)]).await;
    cursor_after(&mut h.app, "', se");
    type_text(&mut h.app, "tt");
    popup_open(&mut h).await;
    // 17 chars but 18 UTF-16 units: the emoji counts twice.
    asked_at(&h, 3, 18).await;
    let popup = h.app.completion_popup().unwrap();
    assert_eq!(popup.prefix, "sett");
    assert_eq!((popup.anchor_line, popup.anchor_offset), (0, 13));
    assert_eq!(popup_labels(&h.app), ["settings", "user_settings"]);
    assert_eq!(popup.items[0].kind, CompletionKind::Table);
    assert_eq!(popup.items[0].detail.as_deref(), Some("public"));

    press(&mut h.app, KeyCode::Down, KeyModifiers::NONE);
    press(&mut h.app, KeyCode::Enter, KeyModifiers::NONE);
    assert!(h.app.completion_popup().is_none());
    assert!(
        source(&h.app).contains("\nSELECT 'é🎉', user_settings\n"),
        "{}",
        source(&h.app)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_misspelled_name_still_ranks_and_enter_accepts_the_best() {
    let src = "__sql__\n\n```db-postgres alias=q\nSELECT * FROM setitng\n```\n";
    let mut h = Harness::ready(&[("note.md", src)]).await;
    cursor_after(&mut h.app, "setitng");
    type_text(&mut h.app, "s");
    popup_open(&mut h).await;
    assert_eq!(popup_labels(&h.app), ["settings", "user_settings"]);
    press(&mut h.app, KeyCode::Enter, KeyModifiers::NONE);
    assert!(source(&h.app).contains("\nSELECT * FROM settings\n"));
}

#[tokio::test(flavor = "multi_thread")]
async fn double_brace_offers_refs_and_accepting_keeps_the_braces() {
    let src =
        "```http alias=a\nGET https://x.test/\n```\n\n```http alias=b\nGET https://y.test/\n```\n";
    let mut h = Harness::ready(&[("note.md", src)]).await;
    cursor_after(&mut h.app, "https://y.test/");
    type_text(&mut h.app, "{{");
    popup_open(&mut h).await;
    asked_at(&h, 5, 21).await;
    let popup = h.app.completion_popup().unwrap();
    assert_eq!(popup.prefix, "");
    assert_eq!(popup_labels(&h.app), ["API_TOKEN", "req1"]);
    assert!(popup
        .items
        .iter()
        .all(|i| i.kind == CompletionKind::Reference));
    assert_eq!(popup.items[1].detail.as_deref(), Some("block alias - http"));

    // The open popup narrows at once, before the next reply lands.
    type_text(&mut h.app, "r");
    assert_eq!(popup_labels(&h.app), ["req1"]);
    assert_eq!(h.app.completion_popup().unwrap().prefix, "r");
    press(&mut h.app, KeyCode::Enter, KeyModifiers::NONE);
    assert!(source(&h.app).contains("\nGET https://y.test/{{req1}}\n"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_dot_after_an_alias_asks_for_its_fields() {
    let src = "__fields__\n\n```http alias=a\nGET https://x.test/\n```\n\n```shell alias=b\necho {{req1\n```\n";
    let mut h = Harness::ready(&[("note.md", src)]).await;
    cursor_after(&mut h.app, "{{req1");
    type_text(&mut h.app, ".");
    popup_open(&mut h).await;
    asked_at(&h, 7, 12).await;
    assert_eq!(h.app.completion_popup().unwrap().prefix, "");
    assert_eq!(popup_labels(&h.app), ["body", "headers", "status"]);
}

/// In `mode`: `/` after `{{notes` asks for the folder's entries, typing
/// narrows them by the step after the `/`, and accepting a note keeps
/// the path going — its aliases are asked for at once.
async fn a_slash_walks_a_note_path(mode: EditorMode) {
    let src = "__paths__\n\n```http alias=a\nGET https://x.test/?t={{notes\n```\n";
    let mut h = Harness::ready(&[("note.md", src)]).await;
    h.app.config.editor.mode = mode;
    if mode == EditorMode::Vim {
        h.app.vim.mode = crate::vim::mode::Mode::Insert;
    }
    cursor_after(&mut h.app, "{{notes");
    type_text(&mut h.app, "/");
    popup_open(&mut h).await;
    asked_at(&h, 3, 30).await;
    let popup = h.app.completion_popup().unwrap();
    assert_eq!(popup.prefix, "");
    assert_eq!(popup_labels(&h.app), ["api/", "auth.md/"]);
    assert_eq!(popup.items[0].kind, CompletionKind::Folder);
    assert_eq!(popup.items[1].kind, CompletionKind::Note);

    type_text(&mut h.app, "au");
    assert_eq!(popup_labels(&h.app), ["auth.md/"]);
    assert_eq!(h.app.completion_popup().unwrap().prefix, "au");
    press(&mut h.app, KeyCode::Enter, KeyModifiers::NONE);
    assert!(
        source(&h.app).contains("?t={{notes/auth.md/\n"),
        "{}",
        source(&h.app)
    );
    asked_at(&h, 3, 38).await;
}

/// In `mode`, over an autopaired `{{notes}}`: with no popup a typed `/`
/// asks for the folder's entries; with the popup open on `api`, a typed
/// `/` drops the stale popup and asks for the next level; accepting a
/// folder opens the level after it.
async fn the_open_popup_follows_a_note_path(mode: EditorMode) {
    let src = "__paths__\n\n```http alias=a\nGET https://x.test/\nX-C: {{notes}}\n```\n";
    let mut h = Harness::ready(&[("note.md", src)]).await;
    h.app.config.editor.mode = mode;
    if mode == EditorMode::Vim {
        h.app.vim.mode = crate::vim::mode::Mode::Insert;
    }
    cursor_after(&mut h.app, "{{notes");
    type_text(&mut h.app, "/");
    asked_at(&h, 4, 13).await;
    popup_open(&mut h).await;
    type_text(&mut h.app, "api");
    assert_eq!(popup_labels(&h.app), ["api/"]);
    assert_eq!(h.app.completion_popup().unwrap().prefix, "api");

    type_text(&mut h.app, "/");
    assert!(
        source(&h.app).contains("X-C: {{notes/api/}}\n"),
        "{}",
        source(&h.app)
    );
    asked_at(&h, 4, 17).await;
    h.pump_until(|app| app.completion_popup().is_some_and(|p| p.prefix.is_empty()))
        .await;
    assert_eq!(h.app.completion_popup().unwrap().anchor_offset, 17);

    // Accept `api/` again: the level after it is asked for and shown.
    press(&mut h.app, KeyCode::Enter, KeyModifiers::NONE);
    assert!(source(&h.app).contains("X-C: {{notes/api/api/}}\n"));
    asked_at(&h, 4, 21).await;
    h.pump_until(|app| {
        app.completion_popup()
            .is_some_and(|p| p.anchor_offset == 21 && p.prefix.is_empty())
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_open_popup_follows_a_note_path_in_standard() {
    the_open_popup_follows_a_note_path(EditorMode::Standard).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_open_popup_follows_a_note_path_in_vim_insert() {
    the_open_popup_follows_a_note_path(EditorMode::Vim).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_slash_walks_a_note_path_in_standard() {
    a_slash_walks_a_note_path(EditorMode::Standard).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_slash_walks_a_note_path_in_vim_insert() {
    a_slash_walks_a_note_path(EditorMode::Vim).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_dot_after_a_table_asks_with_nothing_typed() {
    let src = "__sql__\n\n```db-postgres alias=q\nSELECT users\n```\n";
    let mut h = Harness::ready(&[("note.md", src)]).await;
    cursor_after(&mut h.app, "SELECT users");
    type_text(&mut h.app, ".");
    popup_open(&mut h).await;
    asked_at(&h, 3, 13).await;
    let popup = h.app.completion_popup().unwrap();
    assert_eq!((popup.prefix.as_str(), popup.anchor_offset), ("", 13));
    assert_eq!(popup.items.len(), 9, "every candidate for the slot");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reply_for_a_word_already_left_opens_nothing() {
    let src = "__sql__\n\n```db-postgres alias=q\nSELECT \n```\n";
    let mut h = Harness::ready(&[("note.md", src)]).await;
    cursor_after(&mut h.app, "SELECT ");
    type_text(&mut h.app, "s ");
    h.pump_reply().await;
    assert!(h.app.lsp.results().completion.is_some(), "the reply landed");
    assert!(h.app.completion_popup().is_none());

    type_text(&mut h.app, "s");
    press(&mut h.app, KeyCode::Left, KeyModifiers::NONE);
    h.pump_reply().await;
    assert!(h.app.completion_popup().is_none(), "the cursor moved away");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reply_to_an_older_request_never_shows_its_items() {
    let src = "__sql__\n\n```db-postgres alias=q\nSELECT \n```\n";
    let mut h = Harness::ready(&[("note.md", src)]).await;
    cursor_after(&mut h.app, "SELECT ");
    type_text(&mut h.app, "se");
    let uri = h.uri("note.md");
    let stale = LspEvent::Reply(Reply {
        generation: h.app.lsp.generation(),
        ticket: 0,
        kind: RequestKind::Completion,
        uri: uri.clone(),
        version: h.app.lsp.doc(&uri).unwrap().version,
        outcome: Ok(json!([{ "label": "stale_select", "kind": 14 }])),
    });
    handle_event(&mut h.app, stale);
    assert!(h.app.completion_popup().is_none());

    popup_open(&mut h).await;
    assert_eq!(h.app.completion_popup().unwrap().prefix, "se");
    assert_eq!(
        popup_labels(&h.app),
        [
            "SELECT",
            "SET",
            "settings",
            "user_settings",
            "reset_tokens",
            "users"
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reply_never_covers_another_modal() {
    let mut h = Harness::ready(&[("note.md", SQL_NOTE)]).await;
    cursor_after(&mut h.app, "', se");
    type_text(&mut h.app, "t");
    h.app.modal = Some(Modal::ConfirmPrompt(ConfirmPromptState {
        title: "Confirm".into(),
        body: "run it?".into(),
        on_confirm: Action::ConfirmDbRun,
        on_cancel: Action::CancelDbRun,
        payload: ConfirmPayload::DbSegment(0),
    }));
    h.pump_reply().await;
    assert!(matches!(h.app.modal, Some(Modal::ConfirmPrompt(_))));
}

#[tokio::test(flavor = "multi_thread")]
async fn without_a_ready_server_no_popup_and_one_hint_on_request() {
    let note = "```db-postgres alias=q\nSELECT s\n```\n";
    let (mut app, _data, _vault) = app_over(&[("note.md", note)]).await;
    cursor_after(&mut app, "SELECT s");
    type_text(&mut app, "e");
    assert!(app.completion_popup().is_none());
    assert!(app.status_message.is_none(), "typing stays quiet");

    app.config.editor.mode = EditorMode::Vim;
    app.vim.mode = crate::vim::mode::Mode::Insert;
    press(&mut app, KeyCode::Char(' '), KeyModifiers::CONTROL);
    assert!(app.completion_popup().is_none());
    let hint = app.status_message.clone().unwrap().text;
    assert!(hint.contains("language server"), "{hint}");
}

#[tokio::test(flavor = "multi_thread")]
async fn standard_ctrl_space_lists_the_slot_before_anything_is_typed() {
    let src = "__sql__\n\n```db-postgres alias=q\nSELECT \n```\n";
    let mut h = Harness::ready(&[("note.md", src)]).await;
    assert_eq!(h.app.config.editor.mode, EditorMode::Standard);
    cursor_after(&mut h.app, "SELECT ");
    press(&mut h.app, KeyCode::Char(' '), KeyModifiers::CONTROL);
    popup_open(&mut h).await;
    let popup = h.app.completion_popup().unwrap();
    assert_eq!(popup.prefix, "");
    assert!(popup_labels(&h.app).contains(&"settings".to_string()));
    assert!(source(&h.app).contains("\nSELECT \n"), "nothing typed");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_standard_trigger_follows_its_keymap_binding() {
    let src = "__sql__\n\n```db-postgres alias=q\nSELECT \n```\n";
    let mut h = Harness::ready(&[("note.md", src)]).await;
    h.app
        .config
        .keymap
        .set("trigger_completion", "alt+c".into());
    h.app.keymap = crate::input::registry::keymap::Keymap::from_config(&h.app.config);
    cursor_after(&mut h.app, "SELECT ");
    press(&mut h.app, KeyCode::Char(' '), KeyModifiers::CONTROL);
    assert!(h.app.completion_popup().is_none(), "the old chord is free");
    press(&mut h.app, KeyCode::Char('c'), KeyModifiers::ALT);
    popup_open(&mut h).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_db_block_loads_its_schema_and_a_loaded_schema_refreshes_the_server() {
    let src = "__sql__\n\n```db-postgres alias=q connection=pg\nSELECT s\n```\n";
    let mut h = Harness::ready(&[("note.md", src)]).await;
    cursor_after(&mut h.app, "SELECT s");
    type_text(&mut h.app, "e");
    assert!(h.app.schema_cache.is_pending("pg"));
    popup_open(&mut h).await;
    let asked = completions_sent(&h.server.received());

    let column = httui_core::db::schema_cache::SchemaEntry {
        schema_name: None,
        table_name: "users".into(),
        column_name: "id".into(),
        data_type: Some("int4".into()),
    };
    h.app.on_schema_loaded("pg".into(), Ok(vec![column]));
    let got = h
        .server
        .wait_for(|m| {
            m.iter().any(|m| m["method"] == "httui/refresh") && completions_sent(m) > asked
        })
        .await;
    let refresh = got.iter().position(|m| m["method"] == "httui/refresh");
    let last_ask = got
        .iter()
        .rposition(|m| m["method"] == "textDocument/completion");
    assert!(refresh < last_ask, "the server re-reads before answering");
}
