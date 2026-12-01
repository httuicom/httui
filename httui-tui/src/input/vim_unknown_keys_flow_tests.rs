//! Vim NORMAL keys that match neither a registry binding nor the
//! built-in grammar are no-ops that clear pending state — they never
//! fall through into another command. Driven through the scope walker.

use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use httui_core::db::init_db;
use tempfile::TempDir;

use crate::app::App;
use crate::buffer::Cursor;
use crate::config::{Config, EditorMode};
use crate::input::scope::dispatch;
use crate::vault::ResolvedVault;
use crate::vim::mode::Mode;

const NOTE: &str = "# q\n\nalpha beta gamma\nsecond line\n";

async fn vim_app(keymap_toml: &str) -> (App, TempDir, TempDir) {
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
    config.editor.mode = EditorMode::Vim;
    let mut app = App::new(config, resolved, pool);
    app.open_document(PathBuf::from("q.md"), true).unwrap();
    app.document_mut().unwrap().set_cursor(Cursor::InProse {
        segment_idx: 0,
        offset: 6,
    });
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

fn md(app: &App) -> String {
    app.document().unwrap().to_markdown()
}

/// `text` left the note and the mode untouched with nothing pending.
async fn assert_noop(text: &str) {
    let (mut app, _d, _v) = vim_app("").await;
    let before = md(&app);
    let cursor = app.document().unwrap().cursor();
    keys(&mut app, text);
    assert_eq!(md(&app), before, "{text:?} changed the note");
    assert_eq!(app.vim.mode, Mode::Normal, "{text:?} left normal mode");
    assert_eq!(app.document().unwrap().cursor(), cursor, "{text:?} moved");
    assert!(app.key_pending.is_empty(), "{text:?}");
    assert!(
        !crate::input::registry::runtime::grammar_busy(&app.vim),
        "{text:?}"
    );
    assert_eq!(app.vim.pending_count, None, "{text:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn r_is_the_run_key_and_r_char_is_a_noop_when_unbound() {
    let (mut app, _d, _v) = vim_app("").await;
    keys(&mut app, "r");
    assert!(app.status_message.is_some(), "r ran the block command");
    assert!(app.vim.pending_arg.is_none(), "the binding consumed r");

    let (mut app, _d, _v) = vim_app("[vim]\nrun_block = \"alt+r\"\n").await;
    let before = md(&app);
    keys(&mut app, "rx");
    assert_eq!(md(&app), before, "r{{char}} must not delete");
    assert_eq!(app.vim.mode, Mode::Normal);
}

#[tokio::test(flavor = "multi_thread")]
async fn register_macro_mark_and_replace_commands_take_their_argument() {
    for text in ["R", "qa", "qx", "ma", "mx", "'a", "`a", "@a", "3R"] {
        assert_noop(text).await;
    }
    let (mut app, _d, _v) = vim_app("").await;
    keys(&mut app, "\"a");
    assert_eq!(
        app.vim.register,
        Some('a'),
        "a register waits for its command"
    );
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    assert_eq!(app.vim.register, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_invalid_motion_cancels_the_operator() {
    assert_noop("cW").await;
    assert_noop("dZ").await;
    assert_noop("2yQ").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_search_after_an_operator_takes_the_pattern_keys() {
    let (mut app, _d, _v) = vim_app("").await;
    let before = md(&app);
    keys(&mut app, "d/");
    assert_eq!(app.vim.mode, Mode::Search, "pattern goes to the prompt");
    keys(&mut app, "o");
    press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(md(&app), before, "o + Enter did not open a line");
    assert_eq!(app.vim.mode, Mode::Normal);
    assert!(app.vim.pending_operator.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn ctrl_letters_are_not_the_bare_letter() {
    for c in ['o', 'a', 'i', 'z', 'v', 'y', 'n'] {
        let (mut app, _d, _v) = vim_app("").await;
        let before = md(&app);
        press(&mut app, KeyCode::Char(c), KeyModifiers::CONTROL);
        assert_eq!(md(&app), before, "ctrl+{c}");
        assert_eq!(app.vim.mode, Mode::Normal, "ctrl+{c}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn unknown_g_chords_drop_both_keys() {
    for text in ["gu", "gp", "gZ", "gq", "2gp"] {
        assert_noop(text).await;
    }
    let (mut app, _d, _v) = vim_app("").await;
    keys(&mut app, "x");
    let edited = md(&app);
    keys(&mut app, "gu");
    assert_eq!(md(&app), edited, "gu is not an undo");
    keys(&mut app, "yy");
    keys(&mut app, "gp");
    assert_eq!(md(&app), edited, "gp is not a paste");
}

#[tokio::test(flavor = "multi_thread")]
async fn grammar_commands_still_run() {
    let (mut app, _d, _v) = vim_app("").await;
    let before = md(&app);
    keys(&mut app, "x");
    assert_ne!(md(&app), before);
    keys(&mut app, "u");
    assert_eq!(md(&app), before);
    press(&mut app, KeyCode::Char('r'), KeyModifiers::CONTROL);
    assert_ne!(md(&app), before, "ctrl+r redoes");
    keys(&mut app, "o");
    assert_eq!(app.vim.mode, Mode::Insert);
}
