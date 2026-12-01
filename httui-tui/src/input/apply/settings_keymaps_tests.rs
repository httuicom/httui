//! Settings → Keymaps driven through the scope walker: search, capture
//! a Standard chord and a Vim sequence, add / remove / reset, refused
//! conflicts, and the comment-preserving write to config.toml.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use httui_core::db::init_db;
use tempfile::TempDir;

use super::super::settings_keymaps_view::{keymap_rows, KeymapRow};
use crate::app::{App, KeymapPageState};
use crate::config::{Config, EditorMode};
use crate::input::registry::{index_of, Category, Profile};
use crate::input::scope::dispatch;
use crate::modal::Modal;
use crate::vault::ResolvedVault;

const CONFIG: &str = "# my settings\ntheme = \"default-dark\" # keep\n\n[keymap]\n# help on F-keys someday\nopen_help = \"alt+?\"\n";

async fn app_on(mode: EditorMode) -> (App, TempDir, TempDir) {
    let data = TempDir::new().unwrap();
    let vault = TempDir::new().unwrap();
    std::fs::write(vault.path().join("note.md"), "stub\n").unwrap();
    let path = data.path().join("config.toml");
    std::fs::write(&path, CONFIG).unwrap();
    let pool = init_db(data.path()).await.unwrap();
    let resolved = ResolvedVault {
        vault: vault.path().to_path_buf(),
    };
    let mut config: Config = toml::from_str(CONFIG).unwrap();
    config.editor.mode = mode;
    let mut app = App::new(config, resolved, pool);
    app.config_path = Some(path);
    press(&mut app, KeyCode::Char(','), KeyModifiers::ALT);
    assert!(matches!(app.modal, Some(Modal::Settings(_))));
    (app, data, vault)
}

fn press(app: &mut App, code: KeyCode, mods: KeyModifiers) {
    dispatch(app, KeyEvent::new(code, mods));
}

fn k(app: &mut App, code: KeyCode) {
    press(app, code, KeyModifiers::NONE);
}

fn typed(app: &mut App, text: &str) {
    for c in text.chars() {
        let mods = if c.is_ascii_uppercase() {
            KeyModifiers::SHIFT
        } else {
            KeyModifiers::NONE
        };
        press(app, KeyCode::Char(c), mods);
    }
}

fn page(app: &App) -> &KeymapPageState {
    match app.modal.as_ref() {
        Some(Modal::Settings(s)) => &s.keymaps,
        _ => panic!("settings closed"),
    }
}

fn rows(app: &App) -> Vec<KeymapRow> {
    keymap_rows(app, page(app))
}

/// Filter to `query` and put the cursor on entry `id`, column `p`.
fn select(app: &mut App, query: &str, id: &str, p: Profile) {
    if !page(app).search.is_empty() {
        k(app, KeyCode::Esc);
    }
    k(app, KeyCode::Char('/'));
    typed(app, query);
    k(app, KeyCode::Enter);
    let want = KeymapRow::Entry(index_of(id).unwrap());
    let at = rows(app)
        .iter()
        .position(|r| *r == want)
        .expect("row shown");
    k(app, KeyCode::Home);
    for _ in 0..at {
        k(app, KeyCode::Down);
    }
    if page(app).column != p {
        k(app, KeyCode::Right);
    }
    assert_eq!(page(app).column, p);
}

fn notice(app: &App) -> String {
    page(app)
        .notice
        .as_ref()
        .map(|n| n.text.clone())
        .unwrap_or_default()
}

fn on_disk(app: &App) -> String {
    std::fs::read_to_string(app.config_path.as_ref().unwrap()).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn search_filters_by_label_id_description_or_key() {
    let (mut app, _d, _v) = app_on(EditorMode::Standard).await;
    assert_eq!(
        page(&app).column,
        Profile::Standard,
        "active profile column"
    );
    k(&mut app, KeyCode::Char('/'));
    typed(&mut app, "setq");
    k(&mut app, KeyCode::Backspace);
    assert!(page(&app).searching);
    k(&mut app, KeyCode::Enter);
    assert!(!page(&app).searching);
    let shown = rows(&app);
    assert!(shown.contains(&KeymapRow::Entry(index_of("block_settings").unwrap())));
    assert!(!shown.contains(&KeymapRow::Entry(index_of("run_block").unwrap())));
    for q in ["g x", "open_envs", "curl command"] {
        k(&mut app, KeyCode::Esc);
        k(&mut app, KeyCode::Char('/'));
        typed(&mut app, q);
        assert!(rows(&app).len() >= 2, "{q}");
    }
    k(&mut app, KeyCode::Esc);
    assert!(page(&app).search.is_empty(), "Esc in search clears it");
    k(&mut app, KeyCode::Char('/'));
    k(&mut app, KeyCode::Backspace);
    assert!(!page(&app).searching, "backspace on empty leaves search");
    k(&mut app, KeyCode::Esc);
    assert!(app.modal.is_none(), "Esc without a filter closes");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_standard_chord_is_captured_saved_and_live() {
    let (mut app, _d, _v) = app_on(EditorMode::Standard).await;
    select(&mut app, "help", "open_help", Profile::Standard);
    k(&mut app, KeyCode::Enter);
    assert!(page(&app).capture.is_some());
    k(&mut app, KeyCode::F(1));
    assert!(page(&app).capture.is_none());
    assert!(
        notice(&app).contains("keymap.open_help = \"f1\""),
        "{}",
        notice(&app)
    );
    let disk = on_disk(&app);
    assert!(
        disk.starts_with("# my settings\ntheme = \"default-dark\" # keep"),
        "{disk}"
    );
    assert!(
        disk.contains("# help on F-keys someday\nopen_help = \"f1\""),
        "{disk}"
    );
    let f1 = KeyEvent::new(KeyCode::F(1), KeyModifiers::NONE);
    assert!(app.keymap.is_bound(Profile::Standard, "open_help", f1));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_vim_sequence_is_typed_and_finished_with_enter() {
    let (mut app, _d, _v) = app_on(EditorMode::Vim).await;
    select(&mut app, "block settings", "block_settings", Profile::Vim);
    k(&mut app, KeyCode::Enter);
    typed(&mut app, "gq");
    k(&mut app, KeyCode::Backspace);
    typed(&mut app, "z");
    assert_eq!(page(&app).capture.as_ref().unwrap().keys.len(), 2);
    k(&mut app, KeyCode::Enter);
    assert!(on_disk(&app).contains("[keymap.vim]"));
    assert!(on_disk(&app).contains("block_settings = \"g z\""));
    assert_eq!(app.keymap.seqs(Profile::Vim, "block_settings").len(), 1);
    assert!(page(&app).collapsed.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn add_remove_and_reset_alternates() {
    let (mut app, _d, _v) = app_on(EditorMode::Standard).await;
    select(&mut app, "run block", "run_block", Profile::Standard);
    typed(&mut app, "a");
    k(&mut app, KeyCode::F(5));
    let list = |app: &App| app.config.keymap.bindings(Profile::Standard, "run_block");
    assert_eq!(
        list(&app),
        Some(vec![
            "cmd+enter".to_string(),
            "alt+r".to_string(),
            "f5".to_string()
        ])
    );
    typed(&mut app, "d");
    assert_eq!(
        list(&app),
        Some(vec!["cmd+enter".to_string(), "alt+r".to_string()])
    );
    typed(&mut app, "d");
    assert_eq!(list(&app), Some(vec!["cmd+enter".to_string()]));
    typed(&mut app, "d");
    assert_eq!(list(&app), Some(vec![]));
    typed(&mut app, "d");
    assert!(notice(&app).contains("Nothing to remove"));
    typed(&mut app, "r");
    assert_eq!(
        list(&app),
        Some(vec!["cmd+enter".to_string(), "alt+r".to_string()])
    );
    typed(&mut app, "a");
    k(&mut app, KeyCode::Esc);
    assert!(page(&app).capture.is_none(), "Esc cancels a capture");
}

#[tokio::test(flavor = "multi_thread")]
async fn conflicts_and_unusable_keys_are_refused() {
    let (mut app, _d, _v) = app_on(EditorMode::Standard).await;
    select(&mut app, "help", "open_help", Profile::Standard);
    k(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Char('t'), KeyModifiers::ALT);
    assert!(
        notice(&app).contains("conflicts with Tab picker"),
        "{}",
        notice(&app)
    );
    assert!(page(&app).notice.as_ref().unwrap().error);
    assert_eq!(app.config.keymap.chord_for("open_help"), Some("alt+?"));

    k(&mut app, KeyCode::Enter);
    typed(&mut app, "x");
    assert!(notice(&app).contains("would type text"), "{}", notice(&app));

    k(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Char('?'), KeyModifiers::ALT);
    assert!(notice(&app).contains("already bound"), "{}", notice(&app));

    select(&mut app, "block settings", "block_settings", Profile::Vim);
    k(&mut app, KeyCode::Enter);
    k(&mut app, KeyCode::Enter);
    assert!(notice(&app).contains("Open result row"), "{}", notice(&app));
    k(&mut app, KeyCode::Enter);
    typed(&mut app, "w");
    k(&mut app, KeyCode::Enter);
    assert!(
        notice(&app).contains("built-in Word motions"),
        "{}",
        notice(&app)
    );
    k(&mut app, KeyCode::Enter);
    typed(&mut app, "zqzq");
    assert!(
        page(&app).capture.is_none(),
        "four keys finish by themselves"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn read_only_rows_and_missing_profiles_explain_themselves() {
    let (mut app, _d, _v) = app_on(EditorMode::Vim).await;
    k(&mut app, KeyCode::Char('/'));
    typed(&mut app, "word motions");
    k(&mut app, KeyCode::Enter);
    k(&mut app, KeyCode::Down);
    k(&mut app, KeyCode::Enter);
    assert!(notice(&app).contains("Built-in"));
    typed(&mut app, "d");
    assert!(notice(&app).contains("Built-in"));
    select(&mut app, "move up", "move_up", Profile::Vim);
    k(&mut app, KeyCode::Enter);
    assert!(notice(&app).contains("Not a Vim command"));
    assert!(page(&app).capture.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_profile_toggle_writes_its_editor_field() {
    let (mut app, _d, _v) = app_on(EditorMode::Standard).await;
    select(
        &mut app,
        "toggle vim",
        "toggle_editor_mode",
        Profile::Standard,
    );
    k(&mut app, KeyCode::Enter);
    k(&mut app, KeyCode::F(12));
    assert_eq!(app.config.editor.toggle_mode_key, "f12");
    assert!(notice(&app).contains("editor.toggle_mode_key = \"f12\""));
    typed(&mut app, "r");
    assert_eq!(app.config.editor.toggle_mode_key, "");
}

#[tokio::test(flavor = "multi_thread")]
async fn folding_and_movement() {
    let (mut app, _d, _v) = app_on(EditorMode::Vim).await;
    let all = rows(&app).len();
    typed(&mut app, "jj ");
    assert!(page(&app).collapsed.contains(&Category::Blocks));
    assert_eq!(page(&app).cursor, 0, "cursor back on the header");
    assert!(rows(&app).len() < all);
    k(&mut app, KeyCode::Enter);
    assert!(page(&app).collapsed.is_empty(), "Enter on a header unfolds");
    typed(&mut app, "G");
    assert_eq!(page(&app).cursor, rows(&app).len() - 1);
    typed(&mut app, "gk");
    assert_eq!(page(&app).cursor, 0);
    k(&mut app, KeyCode::PageDown);
    assert_eq!(page(&app).cursor, 10);
    k(&mut app, KeyCode::PageUp);
    k(&mut app, KeyCode::End);
    k(&mut app, KeyCode::Up);
    assert_eq!(page(&app).cursor, rows(&app).len() - 2);
    typed(&mut app, "h");
    assert_eq!(page(&app).column, Profile::Standard);
    typed(&mut app, "l");
    k(&mut app, KeyCode::Left);
    assert_eq!(page(&app).column, Profile::Standard);
    k(&mut app, KeyCode::Tab);
    assert!(!matches!(
        app.modal.as_ref(),
        Some(Modal::Settings(s)) if s.section == crate::app::SettingsSection::Keymaps
    ));
}
