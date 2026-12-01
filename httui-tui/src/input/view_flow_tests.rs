//! Per-pane DOC / BLOCKS views driven by real keys through the scope
//! walker: `go` / `gO` (vim), `Alt+O` / `Alt+V` (standard), `Alt+M`.

use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use httui_core::db::init_db;
use ratatui::backend::TestBackend;
use ratatui::Terminal;
use tempfile::TempDir;

use crate::app::{App, AppView, BlockRef};
use crate::buffer::{Cursor, Segment};
use crate::config::{Config, EditorMode};
use crate::input::scope::dispatch;
use crate::vault::ResolvedVault;

const NOTE: &str = "# api\n\nintro prose\n\n```http alias=first\nGET https://one.example\n```\n\nmiddle prose\n\n```http alias=second\nGET https://two.example\n```\n";

async fn app_on_note(mode: EditorMode) -> (App, TempDir, TempDir) {
    let data = TempDir::new().unwrap();
    let vault = TempDir::new().unwrap();
    std::fs::write(vault.path().join("api.md"), NOTE).unwrap();
    let pool = init_db(data.path()).await.unwrap();
    let resolved = ResolvedVault {
        vault: vault.path().to_path_buf(),
    };
    let mut app = App::new(Config::default(), resolved, pool);
    app.config.editor.mode = mode;
    app.open_document(PathBuf::from("api.md"), true).unwrap();
    (app, data, vault)
}

/// Put the DOC cursor on the `n`-th block of the focused pane.
fn cursor_on_block(app: &mut App, n: usize) -> usize {
    let doc = app.document_mut().unwrap();
    let idx = doc
        .segments()
        .iter()
        .enumerate()
        .filter(|(_, s)| s.is_block())
        .nth(n)
        .map(|(i, _)| i)
        .unwrap();
    doc.set_cursor(Cursor::InBlock {
        segment_idx: idx,
        offset: 0,
    });
    idx
}

fn press(app: &mut App, code: KeyCode, mods: KeyModifiers) {
    dispatch(app, KeyEvent::new(code, mods));
}

fn keys(app: &mut App, text: &str) {
    for c in text.chars() {
        press(app, KeyCode::Char(c), KeyModifiers::NONE);
    }
}

fn views(app: &App) -> Vec<AppView> {
    app.tabs.tabs[app.tabs.active]
        .root
        .leaf_panes()
        .iter()
        .map(|p| p.view)
        .collect()
}

fn screen(app: &mut App) -> String {
    let (w, h) = (140, 30);
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    terminal.draw(|f| crate::ui::render(f, app)).unwrap();
    let buf = terminal.backend().buffer().clone();
    (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .map(|(x, y)| buf[(x, y)].symbol().to_string())
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn go_flips_the_pane_to_the_block_and_back_to_its_place_in_the_note() {
    let (mut app, _d, _v) = app_on_note(EditorMode::Vim).await;
    let seg = cursor_on_block(&mut app, 1);
    keys(&mut app, "go");
    assert_eq!(app.view(), AppView::Blocks);
    let target = BlockRef {
        file_idx: 0,
        block_idx: 1,
    };
    assert_eq!(app.active_pane().unwrap().block_selected, Some(target));
    let row = app
        .tree
        .current()
        .and_then(|n| n.block.clone())
        .expect("sidebar on the block");
    assert_eq!((row.file_idx, row.block_idx), (0, 1));
    assert!(
        screen(&mut app).contains("two.example"),
        "the card shows the block"
    );

    keys(&mut app, "go");
    assert_eq!(app.view(), AppView::Doc);
    assert!(app.tree.block_index.is_none(), "sidebar back to files");
    assert!(matches!(
        app.document().unwrap().cursor(),
        Cursor::InBlock { segment_idx, .. } if segment_idx == seg
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn g_shift_o_opens_the_block_beside_the_note_and_the_sidebar_follows_focus() {
    let (mut app, _d, _v) = app_on_note(EditorMode::Vim).await;
    cursor_on_block(&mut app, 0);
    keys(&mut app, "gO");
    assert_eq!(views(&app), vec![AppView::Doc, AppView::Blocks]);
    assert_eq!(app.view(), AppView::Blocks, "focus on the new BLOCKS pane");
    let text = screen(&mut app);
    assert!(
        text.contains("intro prose"),
        "the note stays on the left: {text}"
    );
    assert!(
        text.contains("one.example"),
        "the block on the right: {text}"
    );

    press(&mut app, KeyCode::Char('w'), KeyModifiers::CONTROL);
    keys(&mut app, "h");
    assert_eq!(app.view(), AppView::Doc);
    assert!(
        app.tree.block_index.is_none(),
        "file tree beside the DOC pane"
    );
    press(&mut app, KeyCode::Char('w'), KeyModifiers::CONTROL);
    keys(&mut app, "l");
    assert!(
        app.tree.block_index.is_some(),
        "block tree beside the BLOCKS pane"
    );

    keys(&mut app, "gO");
    assert_eq!(
        views(&app),
        vec![AppView::Doc, AppView::Blocks, AppView::Doc]
    );
    let Some(Segment::Block(b)) = app
        .document()
        .and_then(|d| d.segments().get(d.cursor().segment_idx()))
    else {
        panic!("cursor on the block in the new DOC pane");
    };
    assert_eq!(b.alias.as_deref(), Some("first"));
}

#[tokio::test(flavor = "multi_thread")]
async fn standard_alt_o_and_alt_v_do_the_same() {
    let (mut app, _d, _v) = app_on_note(EditorMode::Standard).await;
    cursor_on_block(&mut app, 1);
    press(&mut app, KeyCode::Char('v'), KeyModifiers::ALT);
    assert_eq!(views(&app), vec![AppView::Doc, AppView::Blocks]);
    press(&mut app, KeyCode::Char('o'), KeyModifiers::ALT);
    assert_eq!(views(&app), vec![AppView::Doc, AppView::Doc]);
}

#[tokio::test(flavor = "multi_thread")]
async fn alt_m_flips_only_the_focused_pane() {
    let (mut app, _d, _v) = app_on_note(EditorMode::Standard).await;
    cursor_on_block(&mut app, 0);
    press(&mut app, KeyCode::Char('v'), KeyModifiers::ALT);
    press(&mut app, KeyCode::Char('m'), KeyModifiers::ALT);
    assert_eq!(views(&app), vec![AppView::Doc, AppView::Doc]);
    press(&mut app, KeyCode::Char('m'), KeyModifiers::ALT);
    assert_eq!(views(&app), vec![AppView::Doc, AppView::Blocks]);
}

#[tokio::test(flavor = "multi_thread")]
async fn refuses_without_a_block_or_with_unsaved_text() {
    let (mut app, _d, _v) = app_on_note(EditorMode::Vim).await;
    keys(&mut app, "go");
    assert_eq!(app.view(), AppView::Doc);
    let msg = app.status_message.as_ref().expect("hint").text.clone();
    assert!(msg.contains("cursor on a block"), "{msg}");

    cursor_on_block(&mut app, 0);
    app.document_mut().unwrap().insert_char_at_cursor('x');
    cursor_on_block(&mut app, 0);
    keys(&mut app, "go");
    assert_eq!(app.view(), AppView::Doc);
    let msg = app.status_message.as_ref().expect("hint").text.clone();
    assert!(msg.contains("save the note first"), "{msg}");
}

#[tokio::test(flavor = "multi_thread")]
async fn blocks_side_refuses_an_unsaved_block_edit_and_an_empty_pane() {
    let (mut app, _d, _v) = app_on_note(EditorMode::Vim).await;
    press(&mut app, KeyCode::Char('m'), KeyModifiers::ALT);
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    app.vim.enter_normal();
    app.active_pane_mut().unwrap().block_selected = None;
    keys(&mut app, "go");
    assert_eq!(app.view(), AppView::Blocks);
    assert!(app
        .status_message
        .as_ref()
        .unwrap()
        .text
        .contains("no block selected"));

    let block = httui_core::blocks::parse_blocks(NOTE).remove(0);
    let pane = app.active_pane_mut().unwrap();
    pane.block_selected = Some(BlockRef {
        file_idx: 0,
        block_idx: 0,
    });
    pane.block_draft = Some(Box::new(crate::app::BlockDraft {
        file_path: PathBuf::from("api.md"),
        block_line_start: block.line_start,
        block,
    }));
    keys(&mut app, "go");
    assert_eq!(
        app.view(),
        AppView::Blocks,
        "an unsaved block edit stays put"
    );
    assert_eq!(
        app.status_message.as_ref().unwrap().text,
        "save the block first (Ctrl-S)"
    );

    // The hint follows a remap, and drops the key when it is unbound.
    let profile = crate::input::registry::Profile::Vim;
    app.config
        .keymap
        .set_bindings(profile, "blocks_save_draft", vec!["alt+w".into()]);
    app.keymap = crate::input::registry::keymap::Keymap::from_config(&app.config);
    keys(&mut app, "go");
    assert_eq!(
        app.status_message.as_ref().unwrap().text,
        "save the block first (Alt-W)"
    );
    app.config
        .keymap
        .set_bindings(profile, "blocks_save_draft", vec![]);
    app.keymap = crate::input::registry::keymap::Keymap::from_config(&app.config);
    keys(&mut app, "go");
    assert_eq!(
        app.status_message.as_ref().unwrap().text,
        "save the block first"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn each_pane_keeps_its_view_across_a_restart() {
    let (mut app, _d, _v) = app_on_note(EditorMode::Vim).await;
    cursor_on_block(&mut app, 1);
    keys(&mut app, "gO");
    let snap = crate::persist::capture(&app);
    let data = TempDir::new().unwrap();
    let pool = init_db(data.path()).await.unwrap();
    let resolved = ResolvedVault {
        vault: app.vault_path.clone(),
    };
    let mut app2 = App::new(Config::default(), resolved, pool);
    crate::persist::restore(&mut app2, &snap);
    assert_eq!(views(&app2), vec![AppView::Doc, AppView::Blocks]);
    assert!(
        app2.tree.block_index.is_some(),
        "sidebar matches the focused BLOCKS pane"
    );

    // A session written before per-pane views: every pane takes the
    // saved global view.
    let mut old = snap.clone();
    if let crate::persist::schema::PaneSnapshot::Split(s) = &mut old.tabs[0].root {
        for leaf in [&mut s.first, &mut s.second] {
            if let crate::persist::schema::PaneSnapshot::Leaf(l) = leaf.as_mut() {
                l.view = None;
            }
        }
    }
    old.last_view = "doc".into();
    let data3 = TempDir::new().unwrap();
    let pool3 = init_db(data3.path()).await.unwrap();
    let mut app3 = App::new(
        Config::default(),
        ResolvedVault {
            vault: app.vault_path.clone(),
        },
        pool3,
    );
    crate::persist::restore(&mut app3, &old);
    assert_eq!(views(&app3), vec![AppView::Doc, AppView::Doc]);
}

#[tokio::test(flavor = "multi_thread")]
async fn saving_the_block_refreshes_the_note_beside_it() {
    let (mut app, _d, vault) = app_on_note(EditorMode::Vim).await;
    cursor_on_block(&mut app, 0);
    keys(&mut app, "gO");
    let mut block = httui_core::blocks::parse_blocks(NOTE).remove(0);
    block.alias = Some("renamed".into());
    app.active_pane_mut().unwrap().block_draft = Some(Box::new(crate::app::BlockDraft {
        file_path: PathBuf::from("api.md"),
        block_line_start: block.line_start,
        block,
    }));
    press(&mut app, KeyCode::Char('s'), KeyModifiers::CONTROL);
    let disk = std::fs::read_to_string(vault.path().join("api.md")).unwrap();
    assert!(disk.contains("alias=renamed"), "{disk}");
    let left = app.tabs.tabs[app.tabs.active].root.leaf_panes()[0]
        .document
        .as_ref()
        .unwrap()
        .to_markdown();
    assert!(
        left.contains("alias=renamed"),
        "the DOC pane reloaded: {left}"
    );
}
