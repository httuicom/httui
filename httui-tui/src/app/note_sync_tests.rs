use std::path::{Path, PathBuf};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use httui_core::db::init_db;
use tempfile::TempDir;

use crate::app::event_loop::handle_app_event;
use crate::app::{App, StatusKind};
use crate::buffer::{Cursor, Document};
use crate::config::Config;
use crate::event::AppEvent;
use crate::pane::{BlockTab, Pane, PaneNode, SplitDir, TabState};
use crate::vault::ResolvedVault;

const OLD: &str = "# n\n\nfirst line";
const NEW: &str = "# n\n\nfirst line\nadded on disk";

/// `files[0]` sorts first, so `App::new` opens it in tab 0.
async fn vault_app(files: &[(&str, &str)]) -> (App, TempDir, TempDir) {
    let data = TempDir::new().unwrap();
    let vault = TempDir::new().unwrap();
    for (rel, body) in files {
        std::fs::write(vault.path().join(rel), body).unwrap();
    }
    let pool = init_db(data.path()).await.unwrap();
    let resolved = ResolvedVault {
        vault: vault.path().to_path_buf(),
    };
    let app = App::new(Config::default(), resolved, pool);
    (app, data, vault)
}

fn load(app: &App, rel: &str) -> Document {
    crate::document_loader::load_and_hydrate(
        &app.vault_path,
        Path::new(rel),
        app.pool_manager.app_pool(),
        &app.environments_store,
    )
    .unwrap()
}

fn pane_on(app: &App, rel: &str) -> Pane {
    Pane::new(load(app, rel), PathBuf::from(rel))
}

fn write(app: &App, rel: &str, body: &str) {
    std::fs::write(app.vault_path.join(rel), body).unwrap();
}

fn changed(app: &mut App, rel: &str) {
    let path = app.vault_path.join(rel);
    assert!(handle_app_event(
        app,
        AppEvent::FileChangedExternally { path }
    ));
}

fn next_tab_key(app: &mut App) {
    let key = KeyEvent::new(KeyCode::PageDown, KeyModifiers::CONTROL);
    assert!(handle_app_event(app, AppEvent::Key(key)));
}

fn text_of(pane: &Pane) -> String {
    pane.document.as_ref().unwrap().to_markdown()
}

fn tab_leaf(app: &App, tab: usize) -> &Pane {
    app.tabs.tabs[tab].active_leaf()
}

/// Tab 0 shows `a.md`; tab 1 (in the background) shows `b.md`.
async fn two_tabs() -> (App, TempDir, TempDir) {
    let (mut app, d, v) = vault_app(&[("a.md", "alpha\n"), ("b.md", OLD)]).await;
    let pane = pane_on(&app, "b.md");
    app.tabs.tabs.push(TabState::new(pane));
    app.tabs.active = 0;
    (app, d, v)
}

/// One tab split in two: focused `a.md` on the left, `b.md` right.
async fn split_tab() -> (App, TempDir, TempDir) {
    let (mut app, d, v) = vault_app(&[("a.md", "alpha\n"), ("b.md", OLD)]).await;
    let mut tab = TabState::new(Pane::empty());
    tab.root = PaneNode::Split {
        direction: SplitDir::Vertical,
        ratio: 0.5,
        first: Box::new(PaneNode::Leaf(pane_on(&app, "a.md"))),
        second: Box::new(PaneNode::Leaf(pane_on(&app, "b.md"))),
    };
    tab.focused = vec![0];
    app.tabs.tabs = vec![tab];
    app.tabs.active = 0;
    (app, d, v)
}

fn second_leaf(app: &App) -> &Pane {
    app.tabs.tabs[0].root.leaf_panes()[1]
}

// ----- external change reaches every copy -----------------------------

#[tokio::test(flavor = "multi_thread")]
async fn a_background_tab_reloads_and_shows_the_new_text_on_switch() {
    let (mut app, _d, _v) = two_tabs().await;
    write(&app, "b.md", NEW);
    changed(&mut app, "b.md");
    assert_eq!(text_of(tab_leaf(&app, 1)), NEW);
    assert!(app.status_message.is_none(), "background reload is silent");
    next_tab_key(&mut app);
    assert_eq!(app.tabs.active, 1);
    assert_eq!(app.document().unwrap().to_markdown(), NEW);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_non_focused_split_pane_reloads() {
    let (mut app, _d, _v) = split_tab().await;
    write(&app, "b.md", NEW);
    changed(&mut app, "b.md");
    assert_eq!(text_of(second_leaf(&app)), NEW);
    let msg = app.status_message.as_ref().expect("visible pane reloaded");
    assert_eq!(msg.kind, StatusKind::Info);
    assert!(msg.text.contains("reloaded b.md"), "{}", msg.text);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_parked_blocks_tab_reloads() {
    let (mut app, _d, _v) = vault_app(&[("a.md", "alpha\n"), ("b.md", OLD)]).await;
    let parked = BlockTab {
        document: Some(load(&app, "b.md")),
        document_path: Some(PathBuf::from("b.md")),
        ..BlockTab::empty()
    };
    app.active_pane_mut().unwrap().block_tabs.push(parked);
    write(&app, "b.md", NEW);
    changed(&mut app, "b.md");
    let tab = app.active_pane().unwrap().inactive_tab(1).unwrap();
    assert_eq!(tab.document.as_ref().unwrap().to_markdown(), NEW);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_dirty_background_tab_keeps_its_edits_and_warns_on_switch() {
    let (mut app, _d, _v) = two_tabs().await;
    app.tabs.tabs[1]
        .active_leaf_mut()
        .document
        .as_mut()
        .unwrap()
        .insert_char_at_cursor('!');
    write(&app, "b.md", NEW);
    changed(&mut app, "b.md");
    assert!(text_of(tab_leaf(&app, 1)).starts_with('!'));
    assert!(app.status_message.is_none(), "not shown yet");
    next_tab_key(&mut app);
    let msg = app.status_message.as_ref().expect("conflict surfaced");
    assert_eq!(msg.kind, StatusKind::Error);
    assert!(msg.text.contains("unsaved edits"), "{}", msg.text);
    assert!(
        conflict_prompt_open(&app),
        "the switch asks which side wins"
    );
    assert!(app.document().unwrap().to_markdown().starts_with('!'));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_focused_dirty_buffer_warns_and_is_kept() {
    let (mut app, _d, _v) = vault_app(&[("a.md", "original\n")]).await;
    app.document_mut().unwrap().insert_char_at_cursor('!');
    write(&app, "a.md", "external rewrite\n");
    changed(&mut app, "a.md");
    let msg = app.status_message.as_ref().expect("status surfaced");
    assert_eq!(msg.kind, StatusKind::Error);
    assert!(msg.text.contains("changed on disk"), "{}", msg.text);
    assert!(conflict_prompt_open(&app));
    assert!(app.document().unwrap().to_markdown().contains("original"));
}

fn conflict_prompt_open(app: &App) -> bool {
    matches!(
        &app.modal,
        Some(crate::modal::Modal::ConfirmPrompt(s))
            if matches!(s.payload, crate::app::ConfirmPayload::NoteConflict)
    )
}

fn press_char(app: &mut App, c: char) {
    let key = KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE);
    assert!(handle_app_event(app, AppEvent::Key(key)));
}

async fn focused_conflict() -> (App, TempDir, TempDir) {
    let (mut app, d, v) = vault_app(&[("a.md", "original\n")]).await;
    app.document_mut().unwrap().insert_char_at_cursor('!');
    write(&app, "a.md", "external rewrite\n");
    changed(&mut app, "a.md");
    assert!(conflict_prompt_open(&app));
    (app, d, v)
}

#[tokio::test(flavor = "multi_thread")]
async fn yes_on_the_conflict_reloads_and_drops_the_edits() {
    let (mut app, _d, _v) = focused_conflict().await;
    press_char(&mut app, 'y');
    assert!(app.modal.is_none());
    assert_eq!(app.document().unwrap().to_markdown(), "external rewrite\n");
    assert!(!app.document().unwrap().is_dirty());
}

#[tokio::test(flavor = "multi_thread")]
async fn no_on_the_conflict_keeps_the_edits() {
    let (mut app, _d, _v) = focused_conflict().await;
    press_char(&mut app, 'n');
    assert!(app.modal.is_none());
    assert!(app.document().unwrap().to_markdown().starts_with('!'));
    let msg = app.status_message.as_ref().unwrap();
    assert!(msg.text.contains("kept your edits"), "{}", msg.text);
    // The same disk version doesn't ask again; a newer one does.
    app.check_shown_document();
    app.ask_pending_conflict();
    assert!(app.modal.is_none());
    write(&app, "a.md", "a second rewrite\n");
    changed(&mut app, "a.md");
    assert!(conflict_prompt_open(&app));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_conflict_waits_for_an_open_modal_to_close() {
    let (mut app, _d, _v) = vault_app(&[("a.md", "original\n")]).await;
    app.document_mut().unwrap().insert_char_at_cursor('!');
    app.modal = Some(crate::modal::Modal::Help(Default::default()));
    write(&app, "a.md", "external rewrite\n");
    changed(&mut app, "a.md");
    assert!(matches!(app.modal, Some(crate::modal::Modal::Help(_))));
    app.modal = None;
    app.ask_pending_conflict();
    assert!(conflict_prompt_open(&app));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_conflict_on_a_note_left_behind_is_dropped() {
    let (mut app, _d, _v) = vault_app(&[("a.md", "original\n")]).await;
    app.document_mut().unwrap().insert_char_at_cursor('!');
    app.pending_conflict = Some(PathBuf::from("other.md"));
    app.ask_pending_conflict();
    assert!(app.modal.is_none());
    assert!(app.pending_conflict.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reload_re_attaches_an_executable_fence() {
    let (mut app, _d, _v) = vault_app(&[("a.md", "before\n")]).await;
    write(&app, "a.md", "intro\n\n```db-conn\nSELECT 1\n```\n");
    changed(&mut app, "a.md");
    assert_eq!(app.status_message.as_ref().unwrap().kind, StatusKind::Info);
    assert!(app.document().unwrap().to_markdown().contains("SELECT 1"));
}

// ----- activation check -------------------------------------------------

#[tokio::test(flavor = "multi_thread")]
async fn switching_to_a_stale_clean_tab_reloads_it_without_an_event() {
    let (mut app, _d, _v) = two_tabs().await;
    write(&app, "b.md", NEW);
    next_tab_key(&mut app);
    assert_eq!(app.document().unwrap().to_markdown(), NEW);
    let msg = app.status_message.as_ref().expect("reload reported");
    assert_eq!(msg.kind, StatusKind::Info);
    assert!(msg.text.contains("reloaded b.md"), "{}", msg.text);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_check_runs_only_when_the_shown_document_changes() {
    let (mut app, _d, _v) = vault_app(&[("a.md", OLD)]).await;
    app.check_shown_document();
    write(&app, "a.md", NEW);
    app.check_shown_document();
    assert_eq!(
        app.document().unwrap().to_markdown(),
        OLD,
        "same doc: no recheck"
    );
    app.tabs.tabs.clear();
    app.check_shown_document();
    assert!(app.shown_doc.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_that_does_not_round_trip_is_not_reloaded_on_every_switch() {
    let (mut app, _d, _v) = vault_app(&[("a.md", "alpha\n"), ("b.md", "one\r\ntwo\r\n")]).await;
    let pane = pane_on(&app, "b.md");
    app.tabs.tabs.push(TabState::new(pane));
    next_tab_key(&mut app);
    assert_eq!(app.tabs.active, 1);
    assert!(app.status_message.is_none());
}

// ----- cursor and viewport survive a reload ------------------------------

fn numbered(lines: usize) -> String {
    (0..lines).map(|i| format!("line {i}\n")).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reload_keeps_the_cursor_and_the_viewport() {
    let body = numbered(12);
    let (mut app, _d, _v) = vault_app(&[("a.md", &body)]).await;
    let offset = body.find("line 5").unwrap() + 2;
    {
        let pane = app.active_pane_mut().unwrap();
        pane.viewport_height = 10;
        pane.viewport_top = 1;
        pane.document.as_mut().unwrap().set_cursor(Cursor::InProse {
            segment_idx: 0,
            offset,
        });
    }
    write(&app, "a.md", &format!("{body}appended\n"));
    changed(&mut app, "a.md");
    let pane = app.active_pane().unwrap();
    assert!(text_of(pane).contains("appended"));
    assert_eq!(
        pane.document.as_ref().unwrap().cursor(),
        Cursor::InProse {
            segment_idx: 0,
            offset
        }
    );
    assert_eq!(pane.viewport_top, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_shrunk_file_clamps_the_cursor_and_scrolls_to_it() {
    let body = numbered(40);
    let (mut app, _d, _v) = vault_app(&[("a.md", &body)]).await;
    {
        let pane = app.active_pane_mut().unwrap();
        pane.viewport_height = 10;
        pane.viewport_top = 30;
        pane.document.as_mut().unwrap().set_cursor(Cursor::InProse {
            segment_idx: 0,
            offset: body.len() - 2,
        });
    }
    write(&app, "a.md", "short\n");
    changed(&mut app, "a.md");
    let pane = app.active_pane().unwrap();
    assert_eq!(
        pane.document.as_ref().unwrap().cursor(),
        Cursor::InProse {
            segment_idx: 0,
            offset: 5
        }
    );
    assert_eq!(pane.viewport_top, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_result_row_cursor_comes_back_on_its_block() {
    let md = "intro\n\n```http alias=a\nGET https://x.test\n```\n";
    let (mut app, _d, _v) = vault_app(&[("a.md", md)]).await;
    let block = app
        .document()
        .unwrap()
        .segments()
        .iter()
        .position(|s| s.is_block())
        .unwrap();
    app.document_mut()
        .unwrap()
        .set_cursor(Cursor::InBlockResult {
            segment_idx: block,
            row: 3,
        });
    write(&app, "a.md", &format!("{md}\ntail\n"));
    changed(&mut app, "a.md");
    assert_eq!(
        app.document().unwrap().cursor(),
        Cursor::InBlock {
            segment_idx: block,
            offset: 0
        }
    );
}

// ----- our own writes ----------------------------------------------------

#[tokio::test(flavor = "multi_thread")]
async fn our_own_save_is_silent_and_keeps_the_response_card() {
    let md = "intro\n\n```http alias=a\nGET https://x.test\n```\n";
    let (mut app, _d, _v) = vault_app(&[("a.md", md)]).await;
    let block = app
        .document()
        .unwrap()
        .segments()
        .iter()
        .position(|s| s.is_block())
        .unwrap();
    let card = serde_json::json!({"status": 200});
    app.document_mut()
        .unwrap()
        .block_at_mut(block)
        .unwrap()
        .cached_result = Some(card.clone());
    app.document_mut().unwrap().insert_char_at_cursor('x');
    let _ = crate::vim::ex::run(&mut app, "w");
    app.clear_status();
    changed(&mut app, "a.md");
    assert!(app.status_message.is_none(), "own write: no message");
    let doc = app.document().unwrap();
    assert_eq!(
        doc.block_at(block).unwrap().cached_result.as_ref(),
        Some(&card)
    );
    // Typing before the watcher's event lands is not a conflict.
    app.document_mut().unwrap().insert_char_at_cursor('y');
    changed(&mut app, "a.md");
    assert!(
        app.status_message.is_none(),
        "own write + new edit: no conflict"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn note_written_reloads_clean_panes_and_keeps_their_cursor() {
    let (mut app, _d, _v) = split_tab().await;
    if let PaneNode::Split { second, .. } = &mut app.tabs.tabs[0].root {
        if let PaneNode::Leaf(p) = second.as_mut() {
            p.document.as_mut().unwrap().set_cursor(Cursor::InProse {
                segment_idx: 0,
                offset: 3,
            });
        }
    }
    write(&app, "b.md", NEW);
    app.note_written(Path::new("b.md"));
    let pane = second_leaf(&app);
    assert_eq!(text_of(pane), NEW);
    let cursor = pane.document.as_ref().unwrap().cursor();
    assert!(
        matches!(cursor, Cursor::InProse { offset: 3, .. }),
        "{cursor:?}"
    );
    assert!(app.status_message.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn note_written_keeps_unsaved_edits_and_warns() {
    let (mut app, _d, _v) = split_tab().await;
    if let PaneNode::Split { second, .. } = &mut app.tabs.tabs[0].root {
        if let PaneNode::Leaf(p) = second.as_mut() {
            p.document.as_mut().unwrap().insert_char_at_cursor('!');
        }
    }
    write(&app, "b.md", NEW);
    app.note_written(Path::new("b.md"));
    assert!(text_of(second_leaf(&app)).starts_with('!'));
    let msg = app.status_message.as_ref().expect("warning");
    assert!(msg.text.contains("unsaved"), "{}", msg.text);
}

#[tokio::test(flavor = "multi_thread")]
async fn note_written_refreshes_an_open_blocks_index() {
    let (mut app, _d, _v) = vault_app(&[("a.md", OLD)]).await;
    app.refresh_blocks_index();
    write(&app, "a.md", "```http alias=z\nGET https://z.test\n```\n");
    app.note_written(Path::new("a.md"));
    let ws = app.blocks_workspace.as_ref().unwrap();
    assert!(ws.index.files.iter().any(|f| !f.blocks.is_empty()));
}

// ----- nothing to do -----------------------------------------------------

#[tokio::test(flavor = "multi_thread")]
async fn unreadable_or_unopened_files_change_nothing() {
    let (mut app, _d, _v) = vault_app(&[("a.md", OLD)]).await;
    app.note_written(Path::new("gone.md"));
    changed(&mut app, "gone.md");
    write(&app, "other.md", NEW);
    changed(&mut app, "other.md");
    assert_eq!(app.document().unwrap().to_markdown(), OLD);
    assert!(app.status_message.is_none());
    app.active_pane_mut().unwrap().document = None;
    changed(&mut app, "a.md");
    assert!(app.status_message.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_change_matching_the_buffer_is_silent() {
    let (mut app, _d, _v) = vault_app(&[("a.md", "hello world\n")]).await;
    let canonical = app.document().unwrap().to_markdown();
    write(&app, "a.md", &canonical);
    changed(&mut app, "a.md");
    assert!(app.status_message.is_none());
}

// ----- `:e` / `:e!` -------------------------------------------------------

#[tokio::test(flavor = "multi_thread")]
async fn bang_edit_discards_unsaved_edits_for_the_file_on_disk() {
    let (mut app, _d, _v) = vault_app(&[("a.md", OLD)]).await;
    app.document_mut().unwrap().insert_char_at_cursor('!');
    write(&app, "a.md", NEW);
    let refused = crate::vim::ex::run(&mut app, "e");
    assert!(
        matches!(refused, crate::vim::ex::ExResult::Err(_)),
        "{refused:?}"
    );
    assert!(app.document().unwrap().to_markdown().starts_with('!'));
    let done = crate::vim::ex::run(&mut app, "e!");
    assert!(matches!(done, crate::vim::ex::ExResult::Ok(_)), "{done:?}");
    assert_eq!(app.document().unwrap().to_markdown(), NEW);
    assert!(!app.document().unwrap().is_dirty());
}

#[tokio::test(flavor = "multi_thread")]
async fn edit_without_a_file_name_errors() {
    let (mut app, _d, _v) = vault_app(&[("a.md", OLD)]).await;
    app.active_pane_mut().unwrap().document_path = None;
    assert_eq!(app.reload_document(true), Err("no file name".into()));
    write(&app, "a.md", NEW);
    app.active_pane_mut().unwrap().document_path = Some(PathBuf::from("gone.md"));
    assert!(app.reload_document(true).is_err());
}

// ----- watcher target set -------------------------------------------------

#[tokio::test(flavor = "multi_thread")]
async fn open_note_paths_lists_every_copy_once() {
    let (mut app, _d, _v) = split_tab().await;
    let parked = BlockTab {
        document_path: Some(PathBuf::from("c.md")),
        ..BlockTab::empty()
    };
    app.tabs.tabs[0].active_leaf_mut().block_tabs.push(parked);
    let pane = pane_on(&app, "b.md");
    app.tabs.tabs.push(TabState::new(pane));
    let vault = app.vault_path.clone();
    assert_eq!(
        app.open_note_paths(),
        vec![vault.join("a.md"), vault.join("b.md"), vault.join("c.md")]
    );
}
