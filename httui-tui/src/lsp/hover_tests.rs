//! `K` / `Alt+K` in DOC view, driven through the scope walker against
//! the fake server: the key asks for the hover at the cursor, and the
//! reply opens the popup only while it still describes the cursor.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use httui_core::lsp::LspCommand;
use ratatui::{backend::TestBackend, Terminal};
use serde_json::json;

use super::fake_server::HOVER_MARKDOWN;
use super::hover::HoverWait;
use super::test_harness::{app_over, Harness};
use super::*;
use crate::app::{App, AppView, StatusKind};
use crate::buffer::{Cursor, Segment};
use crate::config::EditorMode;
use crate::input::action::Action;
use crate::input::scope::dispatch;
use crate::modal::Modal;

const NOTE: &str =
    "# héllo 🎉\n\nintro\n\n```http alias=a\nGET https://ñ.test/🎉/{{req1.response.body}}\n```\n";
/// Line of `NOTE` holding the ref.
const REF_LINE: u32 = 5;

async fn ready(file: &str, mode: EditorMode) -> Harness {
    let mut h = Harness::ready(&[(file, NOTE)]).await;
    h.app.config.editor.mode = mode;
    h
}

fn block_segment(h: &mut Harness) -> usize {
    h.doc_mut()
        .segments()
        .iter()
        .position(Segment::is_block)
        .unwrap()
}

/// Park the cursor on the `s` of `response` and return the LSP position
/// of that spot (UTF-16 columns, so `ñ` counts one and `🎉` two).
fn cursor_in_ref(h: &mut Harness) -> Position {
    let seg = block_segment(h);
    let doc = h.doc_mut();
    let Segment::Block(block) = &doc.segments()[seg] else {
        unreachable!()
    };
    let raw = block.raw.to_string();
    let byte = raw.find("response").unwrap() + 2;
    let offset = raw[..byte].chars().count();
    doc.set_cursor(Cursor::InBlock {
        segment_idx: seg,
        offset,
    });
    let before = raw[..byte].rsplit('\n').next().unwrap();
    Position::new(REF_LINE, before.encode_utf16().count() as u32)
}

fn press(app: &mut App, code: KeyCode, mods: KeyModifiers) {
    dispatch(app, KeyEvent::new(code, mods));
}

fn trigger(h: &mut Harness) {
    match h.app.config.editor.mode {
        EditorMode::Standard => press(&mut h.app, KeyCode::Char('k'), KeyModifiers::ALT),
        EditorMode::Vim => press(&mut h.app, KeyCode::Char('K'), KeyModifiers::SHIFT),
    }
}

fn popup(app: &App) -> Option<&HoverPopup> {
    match &app.modal {
        Some(Modal::Hover(p)) => Some(p),
        _ => None,
    }
}

fn screen(app: &mut App) -> Vec<String> {
    let (w, h) = (90, 30);
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    terminal.draw(|f| crate::ui::render(f, app)).unwrap();
    let buf = terminal.backend().buffer().clone();
    (0..h)
        .map(|y| (0..w).map(|x| buf[(x, y)].symbol()).collect())
        .collect()
}

fn row_of(rows: &[String], needle: &str) -> usize {
    rows.iter()
        .position(|r| r.contains(needle))
        .unwrap_or_else(|| panic!("{needle:?} not on screen:\n{}", rows.join("\n")))
}

fn status(app: &App) -> (StatusKind, String) {
    let m = app.status_message.clone().expect("a status message");
    (m.kind, m.text)
}

/// The key sent one hover request for `expected`, and its reply opened
/// the popup with the server's markdown rendered under the caret.
async fn hover_opens_for(h: &mut Harness, expected: Position) {
    let got = h
        .server
        .wait_for(|m| m.iter().any(|m| m["method"] == "textDocument/hover"))
        .await;
    let request = got
        .iter()
        .find(|m| m["method"] == "textDocument/hover")
        .unwrap();
    assert_eq!(
        request["params"]["position"],
        json!({"line": expected.line, "character": expected.character})
    );
    assert_eq!(request["params"]["textDocument"]["uri"], h.uri("note.md"));
    h.pump_until(|app| popup(app).is_some()).await;
    assert_eq!(popup(&h.app).unwrap().markdown, HOVER_MARKDOWN);

    let rows = screen(&mut h.app);
    let request_row = row_of(&rows, "{{req1.response.body}}");
    // Border right under the caret line.
    let border = &rows[request_row + 1];
    assert!(border.contains("╭ hover "), "{}", rows.join("\n"));
    let body = popup_body(&rows, request_row + 1);
    assert_eq!(
        body,
        [
            "req1.response.body — object",
            "",
            "• id: number",
            "• name: string",
            "",
            "last value: {\"id\":42}",
            "",
            "  {\"id\": 42}",
            "",
            "inferred from the last successful run",
        ]
    );
}

/// The popup's text rows, right-trimmed, from its top border down.
fn popup_body(rows: &[String], border_row: usize) -> Vec<String> {
    let cells = |r: &String| r.chars().collect::<Vec<_>>();
    let top = cells(&rows[border_row]);
    let left = top.iter().position(|c| *c == '╭').unwrap();
    let right = top.iter().position(|c| *c == '╮').unwrap();
    rows[border_row + 1..]
        .iter()
        .map(cells)
        .take_while(|r| r[left] != '╰')
        .map(|r| {
            r[left + 1..right]
                .iter()
                .collect::<String>()
                .trim_end()
                .to_string()
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn alt_k_in_standard_mode_opens_the_server_hover_under_the_caret() {
    let mut h = ready("note.md", EditorMode::Standard).await;
    let pos = cursor_in_ref(&mut h);
    trigger(&mut h);
    hover_opens_for(&mut h, pos).await;
    press(&mut h.app, KeyCode::Esc, KeyModifiers::NONE);
    assert!(h.app.modal.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn k_in_vim_mode_opens_the_server_hover_and_a_motion_dismisses_it() {
    let mut h = ready("note.md", EditorMode::Vim).await;
    let pos = cursor_in_ref(&mut h);
    trigger(&mut h);
    hover_opens_for(&mut h, pos).await;
    let before = h.doc_mut().cursor();
    press(&mut h.app, KeyCode::Char('h'), KeyModifiers::NONE);
    assert!(h.app.modal.is_none(), "a motion closes the popup");
    assert_ne!(h.doc_mut().cursor(), before, "and still moves the cursor");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reply_for_an_edited_note_opens_nothing() {
    let mut h = ready("note.md", EditorMode::Standard).await;
    cursor_in_ref(&mut h);
    trigger(&mut h);
    assert!(h.app.lsp.hover_wait.is_some());
    h.edit("X");
    h.pump_reply().await;
    assert!(h.app.lsp.results().hover.is_none(), "stale reply dropped");
    assert!(h.app.lsp.hover_wait.is_none());
    assert!(h.app.modal.is_none());
    assert!(h.app.status_message.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reply_after_the_cursor_moved_or_a_modal_opened_opens_nothing() {
    let mut h = ready("note.md", EditorMode::Vim).await;
    cursor_in_ref(&mut h);
    trigger(&mut h);
    h.doc_mut().set_cursor(Cursor::InProse {
        segment_idx: 0,
        offset: 1,
    });
    h.pump_reply().await;
    assert!(
        h.app.lsp.results().hover.is_some(),
        "the note didn't change"
    );
    assert!(h.app.modal.is_none());

    cursor_in_ref(&mut h);
    trigger(&mut h);
    h.app.modal = Some(Modal::Help);
    h.pump_reply().await;
    assert!(matches!(h.app.modal, Some(Modal::Help)));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_null_hover_only_says_so_in_the_status_bar() {
    let mut h = ready("nohover.md", EditorMode::Vim).await;
    cursor_in_ref(&mut h);
    trigger(&mut h);
    h.pump_reply().await;
    assert!(h.app.modal.is_none());
    assert_eq!(
        status(&h.app),
        (StatusKind::Info, "No hover information here".into())
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_request_reports_the_error() {
    let mut h = ready("note.md", EditorMode::Standard).await;
    let uri = h.uri("note.md");
    h.app.lsp.hover_wait = Some(HoverWait {
        ticket: 900,
        uri: uri.clone(),
        pos: Position::new(0, 0),
    });
    let reply = |ticket| {
        LspEvent::Reply(Reply {
            generation: h.app.lsp.generation(),
            ticket,
            kind: RequestKind::Hover,
            uri: uri.clone(),
            version: 1,
            outcome: Err("boom".into()),
        })
    };
    let (other, awaited) = (reply(899), reply(900));
    handle_event(&mut h.app, other);
    assert!(h.app.status_message.is_none(), "not the awaited ticket");
    handle_event(&mut h.app, awaited);
    assert_eq!(
        status(&h.app),
        (StatusKind::Error, "Hover failed: boom".into())
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn no_request_without_source_text_under_the_cursor() {
    let mut h = ready("note.md", EditorMode::Standard).await;
    let seg = block_segment(&mut h);
    h.doc_mut().set_cursor(Cursor::InBlockResult {
        segment_idx: seg,
        row: 0,
    });
    trigger(&mut h);
    assert_eq!(status(&h.app), (StatusKind::Info, "No hover here".into()));
    assert!(h.app.lsp.hover_wait.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_isnt_ready_gets_no_request_and_says_why() {
    let mut h = Harness::start(&[("note.md", NOTE)], "normal", 3).await;
    h.app.config.editor.mode = EditorMode::Standard;
    cursor_in_ref(&mut h);
    trigger(&mut h);
    assert_eq!(
        status(&h.app),
        (
            StatusKind::Info,
            "Hover unavailable: language server is starting".into()
        )
    );

    let (mut app, _data, _vault) = app_over(&[("note.md", NOTE)]).await;
    app.config.editor.mode = EditorMode::Vim;
    press(&mut app, KeyCode::Char('K'), KeyModifiers::SHIFT);
    assert!(status(&app).1.ends_with("language server is off"));
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let launch = Launch {
        command: LspCommand::new("/nonexistent/httui-lsp"),
        root_uri: None,
        backoff: Backoff::default(),
    };
    start_with(&mut app, launch, tx);
    press(&mut app, KeyCode::Char('K'), KeyModifiers::SHIFT);
    assert_eq!(
        status(&app),
        (
            StatusKind::Info,
            "Hover unavailable: httui-lsp not found".into()
        )
    );
    assert!(app.modal.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn blocks_view_keeps_its_own_preview_and_asks_nothing() {
    let mut h = ready("note.md", EditorMode::Standard).await;
    cursor_in_ref(&mut h);
    h.app.set_view(AppView::Blocks);
    crate::input::dispatch::apply_action(&mut h.app, Action::ShowRefPreview, false);
    let Some(Modal::RefPreview(state)) = &h.app.modal else {
        panic!("expected the BLOCKS preview, got {:?}", h.app.modal);
    };
    assert_eq!(state.name, "req1.response.body");
    assert!(h.app.lsp.hover_wait.is_none());
    assert!(h.server.received_method("textDocument/hover").is_empty());
}
