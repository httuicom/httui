//! Renaming an alias in block settings carries its refs along, through
//! the server's `textDocument/rename`: in DOC as one undoable change, in
//! BLOCKS in the same write that saves the draft.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use serde_json::{json, Value};

use super::fake_server::RENAME_RANGES;
use super::harness::{app_over, Harness};
use crate::app::{App, AppView};
use crate::buffer::Cursor;
use crate::config::EditorMode;

/// The alias sits at `RENAME_RANGES[0]`, its ref at `RENAME_RANGES[1]`.
const NOTE: &str = "```http alias=old\nGET https://x.test/a\n```\n\n```http alias=use\nGET https://x.test/{{old.response.body.id}}\n```\n";

fn press(app: &mut App, code: KeyCode, mods: KeyModifiers) {
    crate::input::scope::dispatch(app, KeyEvent::new(code, mods));
}

fn keys(app: &mut App, text: &str) {
    for c in text.chars() {
        press(app, KeyCode::Char(c), KeyModifiers::NONE);
    }
}

/// Vim mode, cursor on the first block.
fn on_first_block(app: &mut App) {
    app.config.editor.mode = EditorMode::Vim;
    let doc = app.document_mut().unwrap();
    let idx = doc.segments().iter().position(|s| s.is_block()).unwrap();
    doc.set_cursor(Cursor::InBlock {
        segment_idx: idx,
        offset: 0,
    });
}

/// `gs`, replace the alias with `new`, save.
fn rename_in_settings(app: &mut App, new: &str) {
    keys(app, "gs");
    assert!(app.db_settings().is_some(), "settings open");
    for _ in 0.."old".len() {
        press(app, KeyCode::Backspace, KeyModifiers::NONE);
    }
    keys(app, new);
    press(app, KeyCode::Enter, KeyModifiers::NONE);
    assert!(app.modal.is_none(), "settings saved");
}

fn status(app: &App) -> String {
    app.status_message
        .as_ref()
        .map(|s| s.text.clone())
        .unwrap_or_default()
}

fn source(app: &App) -> String {
    app.document().unwrap().source_text()
}

fn renames(messages: &[Value]) -> Vec<&Value> {
    messages
        .iter()
        .filter(|m| m["method"] == "textDocument/rename")
        .collect()
}

/// The rename the fake read, about the note's own text under `#rename`.
async fn asked_rename(h: &Harness, new: &str) -> Value {
    let got = h
        .server
        .wait_for(|m| {
            !renames(m).is_empty()
                && m.iter().any(|m| {
                    m["method"] == "textDocument/didClose"
                        && m["params"]["textDocument"]["uri"]
                            .as_str()
                            .is_some_and(|u| u.ends_with("#rename"))
                })
        })
        .await;
    let rename = renames(&got)[0].clone();
    let (line, start, _) = RENAME_RANGES[0];
    assert_eq!(
        rename["params"]["position"],
        json!({ "line": line, "character": start })
    );
    assert_eq!(rename["params"]["newName"], new);
    assert_eq!(
        rename["params"]["textDocument"]["uri"],
        format!("{}#rename", h.uri("note.md"))
    );
    rename
}

#[tokio::test(flavor = "multi_thread")]
async fn doc_renames_the_fence_and_its_refs_in_one_undo() {
    let mut h = Harness::ready(&[("note.md", NOTE)]).await;
    on_first_block(&mut h.app);
    rename_in_settings(&mut h.app, "new");
    asked_rename(&h, "new").await;
    let renamed = NOTE.replace("old", "new");
    assert_eq!(source(&h.app), renamed);
    assert_eq!(status(&h.app), "settings saved · alias new · 1 ref renamed");
    let doc = h.app.document().unwrap();
    let b = doc
        .segments()
        .iter()
        .rev()
        .find_map(|s| s.as_block())
        .unwrap();
    assert_eq!(
        b.params["url"], "https://x.test/{{new.response.body.id}}",
        "the ref's block re-reads its fields"
    );

    keys(&mut h.app, "u");
    assert_eq!(source(&h.app), NOTE, "one undo restores fence and ref");
}

#[tokio::test(flavor = "multi_thread")]
async fn doc_renames_refs_in_prose_too() {
    // The fake's second edit (line 5, chars 21..24) lands on this prose ref.
    let note = "```http alias=old\nGET https://x.test/a\n```\n\nintro\nProse ref is here: {{old.response.id}}\n";
    let mut h = Harness::ready(&[("note.md", note)]).await;
    on_first_block(&mut h.app);
    rename_in_settings(&mut h.app, "new");
    asked_rename(&h, "new").await;
    assert_eq!(source(&h.app), note.replace("old", "new"));
    assert_eq!(status(&h.app), "settings saved · alias new · 1 ref renamed");
    keys(&mut h.app, "u");
    assert_eq!(
        source(&h.app),
        note,
        "one undo restores fence and prose ref"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn doc_without_an_answer_renames_only_the_fence_and_says_so() {
    let note = format!("{NOTE}\n__norename__\n");
    let mut h = Harness::ready(&[("note.md", note.as_str())]).await;
    on_first_block(&mut h.app);
    rename_in_settings(&mut h.app, "new");
    asked_rename(&h, "new").await;
    let text = source(&h.app);
    assert!(text.starts_with("```http alias=new\n"), "{text}");
    assert!(text.contains("{{old.response.body.id}}"), "{text}");
    assert_eq!(
        status(&h.app),
        "settings saved · alias new · refs to `old` not updated"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn doc_without_a_server_keeps_the_refs() {
    let (mut app, _data, _vault) = app_over(&[("note.md", NOTE)]).await;
    on_first_block(&mut app);
    rename_in_settings(&mut app, "new");
    assert!(source(&app).contains("{{old.response.body.id}}"));
    assert!(status(&app).ends_with("refs to `old` not updated"));
}

fn on_disk(vault: &tempfile::TempDir) -> String {
    std::fs::read_to_string(vault.path().join("note.md")).unwrap()
}

/// BLOCKS on the first block: rename it in settings, then `Ctrl+S`.
fn rename_in_blocks(app: &mut App, new: &str) {
    on_first_block(app);
    keys(app, "go");
    assert_eq!(app.view(), AppView::Blocks);
    rename_in_settings(app, new);
    let draft = app.active_pane().unwrap().block_draft.as_ref().unwrap();
    assert_eq!(draft.block.alias.as_deref(), Some(new));
    press(app, KeyCode::Char('s'), KeyModifiers::CONTROL);
}

#[tokio::test(flavor = "multi_thread")]
async fn blocks_saves_the_draft_and_its_renamed_refs_in_one_write() {
    let mut h = Harness::ready(&[("note.md", NOTE)]).await;
    rename_in_blocks(&mut h.app, "new");
    asked_rename(&h, "new").await;
    assert_eq!(on_disk(&h.vault), NOTE.replace("old", "new"));
    assert_eq!(status(&h.app), "saved · 1 ref renamed");
    assert!(h.app.active_pane().unwrap().block_draft.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn blocks_without_a_server_saves_the_fence_and_says_the_refs_stayed() {
    let (mut app, _data, vault) = app_over(&[("note.md", NOTE)]).await;
    rename_in_blocks(&mut app, "new");
    let disk = on_disk(&vault);
    assert!(disk.starts_with("```http alias=new\n"), "{disk}");
    assert!(disk.contains("{{old.response.body.id}}"), "{disk}");
    assert_eq!(status(&app), "saved · refs to `old` not updated");
}
