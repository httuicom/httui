//! The HTTP Request card's Params tab in BLOCKS view, driven by keys:
//! reached with Tab like Headers and Body, and edited like Headers —
//! values, new rows, on/off, delete — down to the saved fence.

use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use httui_core::db::init_db;
use ratatui::backend::TestBackend;
use ratatui::Terminal;
use tempfile::TempDir;

use crate::app::{App, AppView, HTTP_PARAMS_REGION};
use crate::buffer::Cursor;
use crate::config::{Config, EditorMode};
use crate::input::scope::dispatch;
use crate::vault::ResolvedVault;

async fn app_on(note: &str) -> (App, TempDir, TempDir) {
    let data = TempDir::new().unwrap();
    let vault = TempDir::new().unwrap();
    std::fs::write(vault.path().join("api.md"), note).unwrap();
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

fn screen(app: &mut App) -> String {
    let (w, h) = (160u16, 40u16);
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    terminal.draw(|f| crate::ui::render(f, app)).unwrap();
    let buf = terminal.backend().buffer().clone();
    (0..h)
        .map(|y| (0..w).map(|x| buf[(x, y)].symbol()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}

fn region(app: &App) -> usize {
    app.active_pane().unwrap().block_region
}

fn note_on_disk(vault: &TempDir) -> String {
    std::fs::read_to_string(vault.path().join("api.md")).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn tab_reaches_params_and_its_rows_edit_like_headers() {
    let note =
        "# api\n\n```http alias=list\nGET https://x.test/users?page=1&limit=5\nAccept: */*\n```\n";
    let (mut app, _d, vault) = app_on(note).await;
    // URL → Request band (Headers), then Tab steps Body → Params, and
    // Shift-Tab steps back.
    keys(&mut app, "j");
    assert_eq!(region(&app), 1);
    press(&mut app, KeyCode::Tab, KeyModifiers::NONE);
    press(&mut app, KeyCode::Tab, KeyModifiers::NONE);
    assert_eq!(region(&app), HTTP_PARAMS_REGION);
    press(&mut app, KeyCode::BackTab, KeyModifiers::SHIFT);
    assert_eq!(region(&app), 2);
    press(&mut app, KeyCode::Tab, KeyModifiers::NONE);
    assert_eq!(region(&app), HTTP_PARAMS_REGION);
    let rows = screen(&mut app);
    assert!(rows.contains("[x] page"), "{rows}");
    assert!(rows.contains("add param"), "{rows}");

    // Edit page's value, disable limit, add q=x below it.
    keys(&mut app, "i0");
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    keys(&mut app, "j ");
    keys(&mut app, "o");
    assert!(
        screen(&mut app).contains("param key"),
        "status names the cell"
    );
    keys(&mut app, "q");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    keys(&mut app, "x");
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    press(&mut app, KeyCode::Char('s'), KeyModifiers::CONTROL);
    let saved = note_on_disk(&vault);
    assert!(
        saved.contains("GET https://x.test/users\n?page=10\n# &limit=5\n&q=x\nAccept: */*"),
        "{saved}"
    );

    // `d` asks, `y` deletes.
    keys(&mut app, "d");
    assert!(screen(&mut app).contains("Delete param \"q\"?"));
    keys(&mut app, "y");
    press(&mut app, KeyCode::Char('s'), KeyModifiers::CONTROL);
    let saved = note_on_disk(&vault);
    assert!(!saved.contains("q=x"), "{saved}");
    assert!(saved.contains("# &limit=5"), "{saved}");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_empty_params_tab_offers_a_row_and_the_url_gains_a_query() {
    let note = "# api\n\n```http alias=ping\nGET https://x.test/ping\n```\n";
    let (mut app, _d, vault) = app_on(note).await;
    keys(&mut app, "j");
    press(&mut app, KeyCode::BackTab, KeyModifiers::SHIFT);
    assert_eq!(region(&app), HTTP_PARAMS_REGION);
    assert_eq!(app.active_pane().unwrap().block_req_tab, 2);
    let rows = screen(&mut app);
    assert!(rows.contains("(no query params)"), "{rows}");
    keys(&mut app, "o");
    keys(&mut app, "v");
    press(&mut app, KeyCode::Tab, KeyModifiers::NONE);
    keys(&mut app, "2");
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    assert!(screen(&mut app).contains("[x] v"));
    // Leaving the band and coming back lands on Params again.
    keys(&mut app, "k");
    assert_eq!(region(&app), 0);
    keys(&mut app, "j");
    assert_eq!(region(&app), HTTP_PARAMS_REGION);
    press(&mut app, KeyCode::Char('s'), KeyModifiers::CONTROL);
    assert!(note_on_disk(&vault).contains("GET https://x.test/ping?v=2\n"));
}
