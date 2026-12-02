use super::*;
use crate::app::BlockRef;
use crate::config::Config;
use crate::input::dispatch::apply_action;
use crate::vault::ResolvedVault;
use httui_core::db::init_db;
use tempfile::TempDir;

const API: &str = "# api\n\n```http alias=a\nGET https://a.test\n```\n\n```http alias=b\nPOST https://b.test\n```\n";

async fn app() -> (App, TempDir, TempDir) {
    let data = TempDir::new().unwrap();
    let vault = TempDir::new().unwrap();
    std::fs::write(vault.path().join("api.md"), API).unwrap();
    std::fs::write(vault.path().join("note.md"), "# note\n").unwrap();
    let pool = init_db(data.path()).await.unwrap();
    let resolved = ResolvedVault {
        vault: vault.path().to_path_buf(),
    };
    (App::new(Config::default(), resolved, pool), data, vault)
}

/// BLOCKS view, the one pane on block `a`.
async fn blocks_app() -> (App, TempDir, TempDir) {
    let (mut app, data, vault) = app().await;
    apply_action(&mut app, Action::ToggleAppView, false);
    let pane = app.active_pane_mut().unwrap();
    pane.block_selected = Some(block(0));
    pane.block_region = 0;
    app.vim.enter_normal();
    (app, data, vault)
}

fn block(block_idx: usize) -> BlockRef {
    BlockRef {
        file_idx: 0,
        block_idx,
    }
}

/// Edit the focused block's URL and leave the edit unsaved.
fn make_draft(app: &mut App) {
    apply_action(app, Action::BlocksRegionEnterEdit, false);
    let doc = app.document_mut().expect("edit open");
    for c in "/x".chars() {
        doc.insert_char_at_cursor(c);
    }
    apply_action(app, Action::BlocksRegionCommitEdit, false);
    assert!(app.active_pane().unwrap().block_draft.is_some());
}

fn prompt_then(app: &App) -> Option<UnsavedThen> {
    match app.modal.as_ref() {
        Some(Modal::BlocksUnsavedPrompt(s)) => Some(s.then),
        _ => None,
    }
}

fn on_disk(vault: &TempDir) -> String {
    std::fs::read_to_string(vault.path().join("api.md")).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn new_block_tab_opens_the_empty_blocks_state_from_doc_view() {
    let (mut app, _d, _v) = app().await;
    assert_eq!(app.view(), AppView::Doc);
    apply_action(&mut app, Action::NewBlockTab, false);
    assert_eq!(app.tabs.len(), 2);
    assert_eq!(app.tabs.active, 1);
    let pane = app.active_pane().unwrap();
    assert_eq!(pane.view, AppView::Blocks);
    assert!(pane.block_selected.is_none());
    assert!(app.tree.visible);
    assert!(app.tree.block_index.is_some(), "the sidebar lists blocks");
    assert_eq!(app.vim.mode, Mode::Tree);
}

#[tokio::test(flavor = "multi_thread")]
async fn sidebar_enter_fills_an_empty_pane_then_opens_tabs_and_reuses_them() {
    let (mut app, _d, _v) = blocks_app().await;
    app.active_pane_mut().unwrap().block_selected = None;
    open_block(&mut app, block(0));
    assert_eq!(app.tabs.len(), 1, "the empty pane took it");
    assert_eq!(app.active_pane().unwrap().block_selected, Some(block(0)));

    app.active_pane_mut().unwrap().block_region = 2;
    open_block(&mut app, block(1));
    assert_eq!(app.tabs.len(), 2, "a busy pane leaves it to a new tab");
    assert_eq!(app.tabs.active, 1);
    assert_eq!(app.active_pane().unwrap().block_selected, Some(block(1)));

    open_block(&mut app, block(0));
    assert_eq!(app.tabs.len(), 2, "no duplicate");
    assert_eq!(app.tabs.active, 0, "its tab comes forward");
    assert_eq!(app.active_pane().unwrap().block_region, 2, "place kept");
}

#[tokio::test(flavor = "multi_thread")]
async fn sidebar_enter_with_a_split_asks_which_pane() {
    let (mut app, _d, _v) = blocks_app().await;
    apply_action(
        &mut app,
        Action::Window(crate::input::types::WindowCmd::SplitVertical),
        false,
    );
    open_block(&mut app, block(1));
    let intent = app.blocks_workspace.as_ref().unwrap().pane_picker.unwrap();
    assert_eq!(intent.target, block(1));
    assert_eq!(app.tabs.len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn picking_a_busy_pane_shows_the_block_there_instead_of_a_tab() {
    let (mut app, _d, _v) = blocks_app().await;
    apply_action(
        &mut app,
        Action::Window(crate::input::types::WindowCmd::SplitVertical),
        false,
    );
    make_draft(&mut app);
    open_block(&mut app, block(1));
    apply_action(&mut app, Action::BlocksPanePickerChoose(2), false);
    assert_eq!(app.tabs.len(), 1);
    let leaves = app.active_tab().unwrap().root.leaf_panes();
    assert_eq!(leaves[0].block_selected, Some(block(0)));
    assert_eq!(leaves[1].block_selected, Some(block(1)));
    assert!(
        leaves[1].block_draft.is_some(),
        "its draft waits for a save"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn ctrl_enter_always_opens_a_new_tab() {
    let (mut app, _d, _v) = blocks_app().await;
    open_block_in_new_tab(&mut app, block(0));
    open_block_in_new_tab(&mut app, block(0));
    assert_eq!(app.tabs.len(), 3);
    assert_eq!(app.tabs.active, 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn tab_keys_cycle_over_note_and_block_tabs() {
    let (mut app, _d, _v) = app().await;
    app.open_in_new_tab("note.md".into()).unwrap();
    app.tabs.open_block_tab(Some(block(1)));
    assert_eq!(app.tabs.active, 2);
    apply_action(&mut app, Action::TabNext, false);
    assert_eq!(app.tabs.active, 0, "wraps from the block tab to a note");
    apply_action(&mut app, Action::TabPrev, false);
    assert_eq!(app.tabs.active, 2, "and back");
    apply_action(&mut app, Action::TabPrev, false);
    assert_eq!(app.tabs.active, 1);
    apply_action(&mut app, Action::TabGoto(3), false);
    assert_eq!(app.tabs.active, 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn tab_keys_on_a_block_result_cycle_its_result_tabs() {
    let (mut app, _d, _v) = blocks_app().await;
    app.tabs.open_block_tab(Some(block(1)));
    app.active_pane_mut().unwrap().block_region = 3;
    apply_action(&mut app, Action::TabNext, false);
    assert_eq!(app.tabs.active, 1, "the result band keeps the tab");
    assert!(!app.result_tabs.is_empty());

    app.active_pane_mut().unwrap().block_region = 0;
    apply_action(&mut app, Action::TabNext, false);
    assert_eq!(app.tabs.active, 0);

    // DOC view: the cursor on a block cycles its result tabs too.
    app.active_pane_mut().unwrap().view = AppView::Doc;
    let doc = app.document_mut().unwrap();
    let seg = doc.segments().iter().position(|s| s.is_block()).unwrap();
    doc.set_cursor(Cursor::InBlock {
        segment_idx: seg,
        offset: 0,
    });
    apply_action(&mut app, Action::TabPrev, false);
    assert_eq!(app.tabs.active, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn switching_tabs_commits_an_open_field() {
    let (mut app, _d, _v) = blocks_app().await;
    app.tabs.open_block_tab(Some(block(1)));
    app.tabs.active = 0;
    apply_action(&mut app, Action::BlocksRegionEnterEdit, false);
    apply_action(&mut app, Action::TabNext, false);
    assert_eq!(app.tabs.active, 1);
    let first = app.tabs.tabs[0].active_leaf();
    assert!(
        first.block_edit.is_none(),
        "the field closed into the draft"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn closing_a_tab_with_a_draft_asks_and_discard_closes_it() {
    let (mut app, _d, vault) = blocks_app().await;
    app.tabs.open_block_tab(Some(block(1)));
    make_draft(&mut app);
    apply_action(&mut app, Action::TabClose, false);
    assert_eq!(prompt_then(&app), Some(UnsavedThen::CloseTab));
    assert_eq!(app.tabs.len(), 2, "nothing closed yet");

    apply_action(&mut app, Action::BlocksUnsavedPromptCancel, false);
    assert!(app.modal.is_none());
    assert_eq!(app.tabs.len(), 2);

    apply_action(&mut app, Action::TabClose, false);
    apply_action(&mut app, Action::BlocksUnsavedPromptDiscard, false);
    assert!(app.modal.is_none());
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(on_disk(&vault), API, "the draft went unsaved");
}

#[tokio::test(flavor = "multi_thread")]
async fn closing_a_tab_with_a_draft_and_saving_writes_it_first() {
    let (mut app, _d, vault) = blocks_app().await;
    make_draft(&mut app);
    app.open_in_new_tab("note.md".into()).unwrap();
    app.tabs.active = 0;
    apply_action(&mut app, Action::TabClose, false);
    apply_action(&mut app, Action::BlocksUnsavedPromptSave, false);
    assert!(on_disk(&vault).contains("https://a.test/x"));
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(
        app.active_pane().unwrap().document_path.as_deref(),
        Some(std::path::Path::new("note.md"))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_save_keeps_the_tab_and_its_draft() {
    let (mut app, _d, vault) = blocks_app().await;
    make_draft(&mut app);
    app.tabs.open_block_tab(None);
    app.tabs.active = 0;
    std::fs::write(vault.path().join("api.md"), "# moved\n").unwrap();
    apply_action(&mut app, Action::TabClose, false);
    apply_action(&mut app, Action::BlocksUnsavedPromptSave, false);
    assert_eq!(app.tabs.len(), 2, "still open");
    assert!(app.active_pane().unwrap().block_draft.is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn close_tab_refuses_a_note_with_unsaved_edits() {
    let (mut app, _d, _v) = app().await;
    app.document_mut().unwrap().insert_char_at_cursor('!');
    apply_action(&mut app, Action::TabClose, false);
    assert_eq!(app.tabs.len(), 1);
    assert!(!app.should_quit);
    assert!(app
        .status_message
        .as_ref()
        .is_some_and(|m| m.text.contains("no write since last change")));
}

#[tokio::test(flavor = "multi_thread")]
async fn closing_the_last_tab_quits() {
    let (mut app, _d, _v) = app().await;
    app.open_in_new_tab("note.md".into()).unwrap();
    apply_action(&mut app, Action::TabClose, false);
    assert_eq!(app.tabs.len(), 1);
    assert!(app
        .status_message
        .as_ref()
        .is_some_and(|m| m.text.contains("note.md")));
    apply_action(&mut app, Action::TabClose, false);
    assert!(app.tabs.is_empty());
    assert!(app.should_quit);
    assert_eq!(
        close_active_tab(&mut app, false, false),
        CloseOutcome::Refused("no tab to close".into())
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn closing_a_split_with_a_draft_asks_then_closes_the_pane() {
    let (mut app, _d, vault) = blocks_app().await;
    apply_action(
        &mut app,
        Action::Window(crate::input::types::WindowCmd::SplitVertical),
        false,
    );
    make_draft(&mut app);
    apply_action(
        &mut app,
        Action::Window(crate::input::types::WindowCmd::Close),
        false,
    );
    assert_eq!(prompt_then(&app), Some(UnsavedThen::ClosePane));
    apply_action(&mut app, Action::BlocksUnsavedPromptDiscard, false);
    assert_eq!(app.active_tab().unwrap().leaf_count(), 1);
    assert_eq!(app.tabs.len(), 1);

    apply_action(
        &mut app,
        Action::Window(crate::input::types::WindowCmd::SplitVertical),
        false,
    );
    make_draft(&mut app);
    assert_eq!(close_focused(&mut app, false, false), CloseOutcome::Asked);
    apply_action(&mut app, Action::BlocksUnsavedPromptSave, false);
    assert_eq!(app.active_tab().unwrap().leaf_count(), 1);
    assert!(on_disk(&vault).contains("https://a.test/x"));
}

#[tokio::test(flavor = "multi_thread")]
async fn closing_a_split_with_an_unsaved_note_refuses() {
    let (mut app, _d, _v) = app().await;
    apply_action(
        &mut app,
        Action::Window(crate::input::types::WindowCmd::SplitVertical),
        false,
    );
    app.document_mut().unwrap().insert_char_at_cursor('!');
    assert!(matches!(
        close_focused(&mut app, false, false),
        CloseOutcome::Refused(_)
    ));
    assert_eq!(close_focused(&mut app, true, false), CloseOutcome::Pane);
    assert_eq!(app.active_tab().unwrap().leaf_count(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn quitting_with_drafts_asks_and_saves_every_tab() {
    let (mut app, _d, vault) = blocks_app().await;
    make_draft(&mut app);
    app.open_in_new_tab("note.md".into()).unwrap();
    apply_action(&mut app, Action::Quit, false);
    assert_eq!(prompt_then(&app), Some(UnsavedThen::Quit));
    assert!(!app.should_quit);
    apply_action(&mut app, Action::BlocksUnsavedPromptSave, false);
    assert!(app.should_quit);
    assert_eq!(app.tabs.active, 1, "focus left where it was");
    assert!(on_disk(&vault).contains("https://a.test/x"));
}

#[tokio::test(flavor = "multi_thread")]
async fn quitting_discards_drafts_on_request_and_needs_no_prompt_without_them() {
    let (mut drafty, _d, vault) = blocks_app().await;
    make_draft(&mut drafty);
    apply_action(&mut drafty, Action::Quit, false);
    apply_action(&mut drafty, Action::BlocksUnsavedPromptDiscard, false);
    assert!(drafty.should_quit);
    assert_eq!(on_disk(&vault), API);

    let (mut clean, _d2, _v2) = app().await;
    apply_action(&mut clean, Action::Quit, false);
    assert!(clean.should_quit);
    assert!(clean.modal.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_quit_whose_save_fails_stays_open() {
    let (mut app, _d, vault) = blocks_app().await;
    make_draft(&mut app);
    std::fs::write(vault.path().join("api.md"), "# moved\n").unwrap();
    request_quit(&mut app);
    save_then(&mut app, UnsavedThen::Quit);
    assert!(!app.should_quit);
}

#[tokio::test(flavor = "multi_thread")]
async fn ex_quit_asks_for_drafts_unless_forced() {
    let (mut app, _d, _v) = blocks_app().await;
    app.tabs.open_block_tab(Some(block(1)));
    make_draft(&mut app);
    crate::input::apply::misc::run_cmdline(&mut app, "q");
    assert_eq!(prompt_then(&app), Some(UnsavedThen::CloseTab));
    app.modal = None;
    crate::input::apply::misc::run_cmdline(&mut app, "q!");
    assert_eq!(app.tabs.len(), 1, "forced: closed, draft dropped");
    crate::input::apply::misc::run_cmdline(&mut app, "q");
    assert!(app.should_quit);
}
