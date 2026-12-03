//! Blocks opened from the sidebar get tabs of their own in the app's
//! one tab bar: a block's last result is there in a freshly opened
//! tab, reopening a block already open focuses its tab, and the bar
//! names block tabs after the block.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use httui_core::db::init_db;
use ratatui::backend::TestBackend;
use ratatui::Terminal;
use tempfile::TempDir;

use crate::app::{App, BlockRef};
use crate::config::Config;
use crate::input::scope::dispatch;
use crate::vault::ResolvedVault;

const NOTE: &str = "# api\n\n```http alias=create\nPOST https://one.example/users\n```\n\n```http alias=fetch\nGET https://one.example/users/42\n```\n";

async fn app_in_blocks() -> (App, TempDir, TempDir) {
    let data = TempDir::new().unwrap();
    let vault = TempDir::new().unwrap();
    std::fs::write(vault.path().join("api.md"), NOTE).unwrap();
    let pool = init_db(data.path()).await.unwrap();
    let resolved = ResolvedVault {
        vault: vault.path().to_path_buf(),
    };
    let mut app = App::new(Config::default(), resolved, pool);
    dispatch(
        &mut app,
        KeyEvent::new(KeyCode::Char('m'), KeyModifiers::ALT),
    );
    (app, data, vault)
}

/// Store a result for the `ordinal`-th block the way a run does.
async fn cache_result(app: &App, ordinal: usize, status: u64) {
    let doc =
        crate::document_loader::load_document(&app.vault_path, std::path::Path::new("api.md"))
            .unwrap();
    let block = doc
        .segments()
        .iter()
        .filter_map(|s| match s {
            crate::buffer::Segment::Block(b) => Some(b),
            _ => None,
        })
        .nth(ordinal)
        .unwrap();
    let (method, url, params, headers, body) = crate::commands::http::http_cache_inputs_of(block);
    let hash = httui_core::block_results::compute_http_cache_hash(
        &method,
        &url,
        &params,
        &headers,
        &body,
        &Default::default(),
    );
    let response =
        serde_json::json!({"status": status, "status_text": "Created", "body": {"id": 42}});
    httui_core::block_results::save_block_result_with_alias(
        app.pool_manager.app_pool(),
        "api.md",
        &hash,
        block.alias.as_deref(),
        "success",
        &response.to_string(),
        5,
        None,
    )
    .await
    .unwrap();
}

/// Enter on the sidebar row of block `ordinal` in `api.md`.
fn open_from_sidebar(app: &mut App, ordinal: usize) {
    app.tree.expanded.insert("api.md".into());
    let vault = app.vault_path.clone();
    app.tree.refresh(&vault);
    let row = app
        .tree
        .entries
        .iter()
        .position(|n| n.block.as_ref().is_some_and(|b| b.block_idx == ordinal))
        .expect("block row in the sidebar");
    app.tree.selected = row;
    app.vim.mode = crate::vim::mode::Mode::Tree;
    dispatch(app, KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
}

fn press(app: &mut App, code: KeyCode, mods: KeyModifiers) {
    dispatch(app, KeyEvent::new(code, mods));
}

fn press_ctrl(app: &mut App, c: char) {
    press(app, KeyCode::Char(c), KeyModifiers::CONTROL);
}

fn screen(app: &mut App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(160, 30)).unwrap();
    terminal.draw(|f| crate::ui::render(f, app)).unwrap();
    let buf = terminal.backend().buffer().clone();
    (0..30)
        .map(|y| {
            (0..160)
                .map(|x| buf[(x, y)].symbol().to_string())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[tokio::test(flavor = "multi_thread")]
async fn a_block_opened_in_a_new_tab_shows_its_last_result() {
    let (mut app, _d, _v) = app_in_blocks().await;
    cache_result(&app, 1, 201).await;
    open_from_sidebar(&mut app, 0);
    open_from_sidebar(&mut app, 1);
    assert_eq!(app.tabs.len(), 2, "a second tab");
    let text = screen(&mut app);
    assert!(
        !text.contains("No response yet"),
        "the cached result shows:\n{text}"
    );
    assert!(text.contains("201"), "{text}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pane_with_unsaved_edits_to_another_note_keeps_them() {
    let (mut app, _d, vault) = app_in_blocks().await;
    std::fs::write(vault.path().join("other.md"), "# other\n").unwrap();
    open_from_sidebar(&mut app, 0);
    let pane = app.active_pane_mut().unwrap();
    let mut doc = crate::buffer::Document::from_markdown("# other\n").unwrap();
    doc.insert_char_at_cursor('!');
    pane.document = Some(doc);
    pane.document_path = Some("other.md".into());
    screen(&mut app);
    let pane = app.active_pane().unwrap();
    assert_eq!(
        pane.document_path.as_deref(),
        Some(std::path::Path::new("other.md"))
    );
    assert!(pane.document.as_ref().unwrap().is_dirty());
    assert_eq!(
        pane.block_selected,
        Some(BlockRef {
            file_idx: 0,
            block_idx: 0
        })
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn reopening_a_block_open_in_another_tab_focuses_that_tab() {
    let (mut app, _d, _v) = app_in_blocks().await;
    open_from_sidebar(&mut app, 0);
    open_from_sidebar(&mut app, 1);
    assert_eq!(app.tabs.len(), 2);
    open_from_sidebar(&mut app, 0);
    assert_eq!(app.tabs.len(), 2, "no duplicate tab");
    assert_eq!(app.tabs.active, 0, "the first tab is active again");
    assert_eq!(
        app.active_pane().unwrap().block_selected,
        Some(BlockRef {
            file_idx: 0,
            block_idx: 0
        }),
    );
    open_from_sidebar(&mut app, 0);
    assert_eq!(app.tabs.len(), 2, "still no duplicate");
}

#[tokio::test(flavor = "multi_thread")]
async fn block_tabs_sit_in_the_one_tab_bar_with_their_kind_and_alias() {
    let (mut app, _d, _v) = app_in_blocks().await;
    open_from_sidebar(&mut app, 0);
    open_from_sidebar(&mut app, 1);
    app.vim.enter_normal();
    let text = screen(&mut app);
    let bar = text.lines().next().unwrap();
    assert!(
        bar.contains("1 POST create") && bar.contains("2 GET fetch"),
        "{bar}"
    );
    assert_eq!(
        text.matches("GET fetch").count(),
        1,
        "no strip of block tabs inside the pane:\n{text}"
    );

    press_ctrl(&mut app, 't');
    assert_eq!(app.tabs.len(), 3, "Ctrl-T opens a tab");
    assert!(screen(&mut app)
        .lines()
        .next()
        .unwrap()
        .contains("3 untitled"));
    press_ctrl(&mut app, 'q');
    assert_eq!(app.tabs.len(), 2, "Ctrl-Q closes it");
    press(&mut app, KeyCode::PageUp, KeyModifiers::CONTROL);
    assert_eq!(app.tabs.active, 0, "Ctrl-PgUp moves over block tabs");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_block_tab_with_a_draft_is_marked_and_asks_before_closing() {
    let (mut app, _d, vault) = app_in_blocks().await;
    open_from_sidebar(&mut app, 0);
    open_from_sidebar(&mut app, 1);
    app.vim.enter_normal();
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    for c in "zz".chars() {
        press(&mut app, KeyCode::Char(c), KeyModifiers::NONE);
    }
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    assert!(app.active_pane().unwrap().block_draft.is_some());
    let bar = screen(&mut app).lines().next().unwrap().to_string();
    assert!(bar.contains("2 GET fetch •"), "{bar}");
    assert!(!bar.contains("create •"), "{bar}");

    press_ctrl(&mut app, 'q');
    let text = screen(&mut app);
    assert!(
        text.contains("Save changes before closing the tab?"),
        "{text}"
    );
    press(&mut app, KeyCode::Char('s'), KeyModifiers::NONE);
    assert_eq!(app.tabs.len(), 1);
    let on_disk = std::fs::read_to_string(vault.path().join("api.md")).unwrap();
    assert!(on_disk.contains("users/42zz"), "{on_disk}");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_last_run_status_sits_in_the_card_footer() {
    let (mut app, _d, _v) = app_in_blocks().await;
    cache_result(&app, 1, 201).await;
    open_from_sidebar(&mut app, 0);
    open_from_sidebar(&mut app, 1);
    let text = screen(&mut app);
    let rows: Vec<&str> = text.lines().collect();
    let footer = rows.iter().find(|r| r.contains("connected")).unwrap();
    assert!(footer.contains("201 Created"), "{footer}");
    let response = rows.iter().find(|r| r.contains("Cookies")).unwrap();
    assert!(!response.contains("201"), "{response}");
    let header = rows
        .iter()
        .find(|r| r.contains("fetch  ·") && r.contains("one.example"))
        .unwrap();
    assert!(!header.contains("201"), "header keeps the hints: {header}");
    assert!(header.contains("r run"), "{header}");
}

fn status_line(app: &mut App, width: u16) -> String {
    let mut terminal = Terminal::new(TestBackend::new(width, 30)).unwrap();
    terminal.draw(|f| crate::ui::render(f, app)).unwrap();
    let buf = terminal.backend().buffer().clone();
    (0..width)
        .map(|x| buf[(x, 29)].symbol().to_string())
        .collect()
}

fn edit_body(app: &mut App) {
    app.active_pane_mut().unwrap().block_edit = Some(Box::new(crate::app::RegionEdit {
        field: crate::app::EditField::HttpBody,
        input: crate::app::TextInput {
            doc: crate::buffer::Document::from_markdown("{}").unwrap(),
            sub_mode: crate::app::EditSubMode::Normal,
        },
    }));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_status_bar_hints_the_keys_of_the_current_state() {
    let (mut app, _d, _v) = app_in_blocks().await;
    open_from_sidebar(&mut app, 0);
    app.vim.enter_normal();
    let nav = status_line(&mut app, 200);
    for hint in [
        "Tab region",
        "Enter edit",
        "r run",
        "Alt-T result tab",
        "Alt-O doc",
        "Alt-? help",
    ] {
        assert!(nav.contains(hint), "{hint:?} in {nav:?}");
    }

    app.config.keymap.set("blocks_run", "x".into());
    app.keymap = crate::input::registry::keymap::Keymap::from_config(&app.config);
    assert!(
        status_line(&mut app, 200).contains("x run"),
        "a remap shows up"
    );

    app.config.editor.mode = crate::config::EditorMode::Vim;
    let vim_nav = status_line(&mut app, 200);
    assert!(
        vim_nav.contains("gt result tab")
            && vim_nav.contains("go doc")
            && vim_nav.contains("g? help"),
        "{vim_nav}"
    );

    edit_body(&mut app);
    let normal = status_line(&mut app, 200);
    assert!(
        normal.contains("i insert") && normal.contains("Esc done"),
        "{normal}"
    );
    app.vim.mode = crate::vim::mode::Mode::Insert;
    let insert = status_line(&mut app, 200);
    assert!(
        insert.contains("Esc normal") && insert.contains("Ctrl-S save"),
        "{insert}"
    );
    app.config.editor.mode = crate::config::EditorMode::Standard;
    assert!(status_line(&mut app, 200).contains("Esc done"));
}

#[tokio::test(flavor = "multi_thread")]
async fn hints_give_way_on_a_narrow_bar_and_hide_while_the_sidebar_has_focus() {
    let (mut app, _d, _v) = app_in_blocks().await;
    open_from_sidebar(&mut app, 0);
    app.vim.enter_normal();
    let narrow = status_line(&mut app, 50);
    assert!(
        narrow.contains("httui"),
        "the version tail stays: {narrow:?}"
    );
    assert!(!narrow.contains("help"), "late hints dropped: {narrow:?}");
    app.vim.mode = crate::vim::mode::Mode::Tree;
    assert!(!status_line(&mut app, 200).contains("Enter edit"));
}

#[tokio::test(flavor = "multi_thread")]
async fn sidebar_rows_show_the_method_and_the_last_run_dot() {
    let (mut app, _d, _v) = app_in_blocks().await;
    httui_core::block_history::insert_history_entry(
        app.pool_manager.app_pool(),
        httui_core::block_history::InsertEntry {
            file_path: "api.md".into(),
            block_alias: "create".into(),
            method: "POST".into(),
            url_canonical: "https://one.example/users".into(),
            status: Some(500),
            request_size: None,
            response_size: None,
            elapsed_ms: Some(3),
            outcome: "success".into(),
            plan: None,
        },
    )
    .await
    .unwrap();
    cache_result(&app, 1, 201).await;
    open_from_sidebar(&mut app, 0);
    open_from_sidebar(&mut app, 1);
    app.refresh_blocks_index();
    // The selected row's highlight recolors the whole line.
    app.tree.selected = 0;
    let mut terminal = Terminal::new(TestBackend::new(160, 30)).unwrap();
    terminal.draw(|f| crate::ui::render(f, &mut app)).unwrap();
    let buf = terminal.backend().buffer().clone();
    let row_of = |needle: &str| {
        (0..30u16)
            .find(|&y| {
                let line: String = (0..30u16)
                    .map(|x| buf[(x, y)].symbol().to_string())
                    .collect();
                line.contains(needle)
            })
            .unwrap_or_else(|| panic!("{needle} row"))
    };
    let dot_fg = |y: u16| {
        (0..30u16)
            .find(|&x| buf[(x, y)].symbol() == "●")
            .map(|x| buf[(x, y)].fg)
    };
    let create = row_of("POST   create");
    assert_eq!(
        dot_fg(create),
        Some(crate::ui::palette::error()),
        "history: 500"
    );
    let fetch = row_of("GET    fetch");
    assert_eq!(
        dot_fg(fetch),
        Some(crate::ui::palette::success()),
        "open pane: 201"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn empty_states_are_centered_and_name_the_run_key() {
    let (mut app, _d, _v) = app_in_blocks().await;
    let empty = screen(&mut app);
    let line = empty
        .lines()
        .find(|l| l.contains("Select a block"))
        .expect("pane empty state");
    let pane: &str = line.split('│').nth(1).unwrap();
    let lead = pane.len() - pane.trim_start().len();
    let trail = pane.len() - pane.trim_end().len();
    assert!(lead > 10 && lead.abs_diff(trail) <= 2, "centered: {pane:?}");

    open_from_sidebar(&mut app, 0);
    let text = screen(&mut app);
    assert!(text.contains("No response yet"), "{text}");
    assert!(text.contains("press r to run"), "{text}");
    app.config.keymap.set("blocks_run", "alt+r".into());
    app.keymap = crate::input::registry::keymap::Keymap::from_config(&app.config);
    assert!(screen(&mut app).contains("press Alt-R to run"));
}
