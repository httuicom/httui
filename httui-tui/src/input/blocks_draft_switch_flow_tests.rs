//! A BLOCKS pane keeps its unsaved draft while the selection moves to
//! another block. Edits on that other block must not read or write the
//! first block's draft: they wait until `Ctrl+S` saves it.

use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use httui_core::db::init_db;
use ratatui::backend::TestBackend;
use ratatui::Terminal;
use tempfile::TempDir;

use crate::app::{App, AppView};
use crate::buffer::Cursor;
use crate::config::{Config, EditorMode};
use crate::input::scope::dispatch;
use crate::vault::ResolvedVault;

const NOTE: &str = "# api\n\n```http alias=a\nGET https://a.test\nX-A: one\n```\n\n```http alias=b\nGET https://b.test\nX-B: two\n```\n";

async fn app_on_first_block() -> (App, TempDir, TempDir) {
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
    let doc = app.document_mut().unwrap();
    let idx = doc.segments().iter().position(|s| s.is_block()).unwrap();
    doc.set_cursor(Cursor::InBlock {
        segment_idx: idx,
        offset: 0,
    });
    keys(&mut app, "go");
    assert_eq!(app.view(), AppView::Blocks);
    (app, data, vault)
}

fn press(app: &mut App, code: KeyCode, mods: KeyModifiers) {
    dispatch(app, KeyEvent::new(code, mods));
}

fn keys(app: &mut App, text: &str) {
    for c in text.chars() {
        press(app, KeyCode::Char(c), KeyModifiers::NONE);
    }
}

fn esc(app: &mut App) {
    press(app, KeyCode::Esc, KeyModifiers::NONE);
}

fn screen(app: &mut App) -> String {
    let (w, h) = (120u16, 30u16);
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    terminal.draw(|f| crate::ui::render(f, app)).unwrap();
    let buf = terminal.backend().buffer().clone();
    (0..h)
        .map(|y| (0..w).map(|x| buf[(x, y)].symbol()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}

fn draft_alias(app: &App) -> Option<String> {
    let draft = app.active_pane()?.block_draft.as_ref()?;
    draft.block.alias.clone()
}

fn on_disk(vault: &TempDir) -> String {
    std::fs::read_to_string(vault.path().join("api.md")).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn another_block_waits_for_the_pending_draft_to_be_saved() {
    let (mut app, _d, vault) = app_on_first_block().await;
    keys(&mut app, "j");
    keys(&mut app, "iX");
    esc(&mut app);
    esc(&mut app);
    assert_eq!(draft_alias(&app).as_deref(), Some("a"));

    keys(&mut app, "]j");
    let rows = screen(&mut app);
    assert!(rows.contains("X-B") && rows.contains("two"), "{rows}");
    assert!(!rows.contains("oneX"), "b shows its own header: {rows}");

    keys(&mut app, "i");
    assert!(
        app.active_pane().unwrap().block_edit.is_none(),
        "no field opens on b"
    );
    let rows = screen(&mut app);
    assert!(
        rows.contains("unsaved edits in a: save them first (Ctrl-S)"),
        "status names the block holding the edits: {rows}"
    );
    keys(&mut app, "o");
    let draft = app.active_pane().unwrap().block_draft.as_ref().unwrap();
    assert_eq!(
        draft.block.alias.as_deref(),
        Some("a"),
        "a's draft untouched"
    );
    assert_eq!(draft.kv_count(crate::app::KvList::Headers), 1);

    press(&mut app, KeyCode::Char('s'), KeyModifiers::CONTROL);
    assert!(on_disk(&vault).contains("X-A: oneX"));
    assert!(draft_alias(&app).is_none());

    keys(&mut app, "iY");
    esc(&mut app);
    esc(&mut app);
    press(&mut app, KeyCode::Char('s'), KeyModifiers::CONTROL);
    let saved = on_disk(&vault);
    assert!(saved.contains("X-A: oneX"), "{saved}");
    assert!(saved.contains("X-B: twoY"), "{saved}");
}
