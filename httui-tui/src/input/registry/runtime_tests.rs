//! The registry router driven through the scope walker: remaps reach
//! the vim parser, sequences wait and replay, BLOCKS keys follow the
//! keymap.

use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use httui_core::db::init_db;
use tempfile::TempDir;

use crate::app::{App, AppView};
use crate::buffer::{Cursor, Segment};
use crate::config::{Config, EditorMode};
use crate::input::registry::keymap::Keymap;
use crate::input::registry::Profile;
use crate::input::scope::dispatch;
use crate::modal::Modal;
use crate::vault::ResolvedVault;
use crate::vim::mode::Mode;

const NOTE: &str = "# q\n\nsome prose here\nline two\nline three\n\n```db-postgres alias=q connection=c\nSELECT 1\n```\n\n```http alias=ping\nGET https://x.test/ping\nAccept: */*\n```\n";

async fn app_on(mode: EditorMode, keymap_toml: &str) -> (App, TempDir, TempDir) {
    let data = TempDir::new().unwrap();
    let vault = TempDir::new().unwrap();
    std::fs::write(vault.path().join("q.md"), NOTE).unwrap();
    let pool = init_db(data.path()).await.unwrap();
    let resolved = ResolvedVault {
        vault: vault.path().to_path_buf(),
    };
    let mut config = Config {
        keymap: toml::from_str(keymap_toml).unwrap(),
        ..Config::default()
    };
    config.editor.mode = mode;
    let mut app = App::new(config, resolved, pool);
    app.open_document(PathBuf::from("q.md"), true).unwrap();
    (app, data, vault)
}

fn press(app: &mut App, code: KeyCode, mods: KeyModifiers) {
    dispatch(app, KeyEvent::new(code, mods));
}

fn keys(app: &mut App, text: &str) {
    for c in text.chars() {
        let mods = if c.is_ascii_uppercase() {
            KeyModifiers::SHIFT
        } else {
            KeyModifiers::NONE
        };
        press(app, KeyCode::Char(c), mods);
    }
}

fn status(app: &App) -> String {
    app.status_message
        .as_ref()
        .map(|m| m.text.clone())
        .unwrap_or_default()
}

fn cursor_on_block(app: &mut App) {
    let doc = app.document_mut().unwrap();
    let seg = doc
        .segments()
        .iter()
        .position(|s| matches!(s, Segment::Block(_)))
        .unwrap();
    doc.set_cursor(Cursor::InBlock {
        segment_idx: seg,
        offset: 2,
    });
}

fn cursor_line(app: &App) -> Cursor {
    app.document().unwrap().cursor()
}

#[tokio::test(flavor = "multi_thread")]
async fn g_s_opens_block_settings_by_default() {
    let (mut app, _d, _v) = app_on(EditorMode::Vim, "").await;
    cursor_on_block(&mut app);
    keys(&mut app, "g");
    assert_eq!(app.key_pending.len(), 1, "g waits for the rest");
    keys(&mut app, "s");
    assert!(matches!(app.modal, Some(Modal::DbSettings(_))));
    assert!(app.key_pending.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_remapped_vim_sequence_moves_the_command() {
    let (mut app, _d, _v) = app_on(EditorMode::Vim, "[vim]\nblock_settings = \"g b\"\n").await;
    cursor_on_block(&mut app);
    let before = app.document().unwrap().to_markdown();
    keys(&mut app, "gs");
    assert!(app.modal.is_none(), "g s no longer opens it");
    assert_eq!(app.vim.mode, Mode::Normal, "nor does it substitute");
    assert_eq!(app.document().unwrap().to_markdown(), before);
    keys(&mut app, "gb");
    assert!(matches!(app.modal, Some(Modal::DbSettings(_))));
}

#[tokio::test(flavor = "multi_thread")]
async fn hover_can_move_off_k() {
    let (mut app, _d, _v) = app_on(EditorMode::Vim, "").await;
    keys(&mut app, "K");
    assert!(status(&app).contains("Hover"), "{}", status(&app));

    let (mut app, _d, _v) = app_on(EditorMode::Vim, "[vim]\nshow_ref_preview = \"g k\"\n").await;
    keys(&mut app, "K");
    assert!(!status(&app).contains("Hover"), "K is free now");
    keys(&mut app, "gk");
    assert!(status(&app).contains("Hover"), "{}", status(&app));
}

#[tokio::test(flavor = "multi_thread")]
async fn grammar_sequences_still_work_after_a_registry_prefix() {
    let (mut app, _d, _v) = app_on(EditorMode::Vim, "").await;
    keys(&mut app, "jj");
    let moved = cursor_line(&app);
    keys(&mut app, "gg");
    assert_ne!(cursor_line(&app), moved, "gg reached the grammar");
    assert!(app.key_pending.is_empty());
    keys(&mut app, "2G");
    let second = cursor_line(&app);
    keys(&mut app, "G");
    assert_ne!(cursor_line(&app), second);
}

#[tokio::test(flavor = "multi_thread")]
async fn esc_clears_a_pending_sequence() {
    let (mut app, _d, _v) = app_on(EditorMode::Vim, "").await;
    cursor_on_block(&mut app);
    keys(&mut app, "g");
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    assert!(app.key_pending.is_empty());
    keys(&mut app, "s");
    assert!(app.modal.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn window_sequences_split_in_both_profiles_and_bad_suffixes_drop() {
    for mode in [EditorMode::Vim, EditorMode::Standard] {
        let (mut app, _d, _v) = app_on(mode, "").await;
        let leaves = |app: &App| app.active_tab().map(|t| t.leaf_count()).unwrap_or(0);
        assert_eq!(leaves(&app), 1);
        press(&mut app, KeyCode::Char('w'), KeyModifiers::CONTROL);
        keys(&mut app, "v");
        assert_eq!(leaves(&app), 2, "{mode:?}");
        let before = app.document().unwrap().to_markdown();
        press(&mut app, KeyCode::Char('w'), KeyModifiers::CONTROL);
        keys(&mut app, "x");
        assert_eq!(app.document().unwrap().to_markdown(), before, "{mode:?}");
        assert!(app.key_pending.is_empty());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_count_before_g_t_jumps_to_that_tab() {
    let (mut app, _d, _v) = app_on(EditorMode::Vim, "").await;
    std::fs::write(app.vault_path.join("b.md"), "b\n").unwrap();
    std::fs::write(app.vault_path.join("c.md"), "c\n").unwrap();
    app.open_in_new_tab(PathBuf::from("b.md")).unwrap();
    app.open_in_new_tab(PathBuf::from("c.md")).unwrap();
    let n = app.tabs.tabs.len();
    assert!(n >= 3);
    keys(&mut app, "2gt");
    assert_eq!(app.tabs.active, 1);
    keys(&mut app, "gt");
    assert_eq!(app.tabs.active, 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn standard_bindings_follow_the_keymap() {
    let (mut app, _d, _v) = app_on(EditorMode::Standard, "open_help = \"f1\"\n").await;
    press(&mut app, KeyCode::Char('?'), KeyModifiers::ALT);
    assert!(app.modal.is_none(), "alt+? is free");
    press(&mut app, KeyCode::F(1), KeyModifiers::NONE);
    assert!(matches!(app.modal, Some(Modal::Help(_))));
}

#[tokio::test(flavor = "multi_thread")]
async fn macos_option_glyph_runs_its_alt_binding() {
    let (mut app, _d, _v) = app_on(EditorMode::Standard, "").await;
    press(&mut app, KeyCode::Char('¿'), KeyModifiers::NONE);
    assert!(matches!(app.modal, Some(Modal::Help(_))));
}

#[tokio::test(flavor = "multi_thread")]
async fn blocks_nav_keys_follow_remaps() {
    let (mut app, _d, _v) = app_on(EditorMode::Vim, "[vim]\nblocks_next_block = \"n\"\n").await;
    press(&mut app, KeyCode::Char('m'), KeyModifiers::ALT);
    assert_eq!(app.view(), AppView::Blocks);
    app.tree.expanded.insert("q.md".into());
    let vault = app.vault_path.clone();
    app.tree.refresh(&vault);
    app.tree.selected = app
        .tree
        .entries
        .iter()
        .position(|n| n.block.as_ref().is_some_and(|b| b.block_idx == 1))
        .expect("block row in the sidebar");
    app.vim.mode = Mode::Tree;
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    app.vim.enter_normal();
    let region = |app: &App| app.active_pane().and_then(|p| p.block_selected);
    let start = region(&app);
    keys(&mut app, "]");
    assert_eq!(region(&app), start, "] is not next block any more");
    keys(&mut app, "n");
    assert_ne!(region(&app), start);
}

#[tokio::test(flavor = "multi_thread")]
async fn situation_reflects_mode_view_and_profile() {
    let (mut app, _d, _v) = app_on(EditorMode::Vim, "").await;
    let s = super::situation(&app);
    assert!(!s.typing && !s.global_only && s.blocks_layers == 0);
    keys(&mut app, "d");
    let s = super::situation(&app);
    assert!(s.typing && s.global_only, "operator pending");
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    keys(&mut app, "i");
    let s = super::situation(&app);
    assert!(s.typing && s.insert);
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    app.config.editor.mode = EditorMode::Standard;
    let s = super::situation(&app);
    assert!(s.typing && !s.global_only);
    app.vim.mode = Mode::Tree;
    let s = super::situation(&app);
    assert_eq!(s.layers.len(), 2);
    app.vim.mode = Mode::TreePrompt;
    assert!(super::situation(&app).typing);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_profile_keymap_reports_bad_config() {
    let (app, _d, _v) = app_on(EditorMode::Vim, "nope = \"x\"\n").await;
    assert!(!app.keymap.warnings.is_empty());
    assert!(status(&app).contains("keymap.nope"), "{}", status(&app));
    assert!(Keymap::defaults()
        .seqs(Profile::Vim, "block_settings")
        .iter()
        .any(|s| s.len() == 2));
}
