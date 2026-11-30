//! Alt / meta chords driven through the scope walker: an unbound one
//! never types into the note, a field or a prompt, and a shifted-symbol
//! chord fires in both the legacy and the kitty base-key encodings.

use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use httui_core::db::init_db;
use serde_json::json;
use tempfile::TempDir;

use crate::app::{App, AppView};
use crate::buffer::{Cursor, Segment};
use crate::config::{Config, EditorMode, KeymapConfig};
use crate::input::action::Action;
use crate::input::dispatch::apply_action;
use crate::input::scope::dispatch;
use crate::modal::Modal;
use crate::vault::ResolvedVault;
use crate::vim::mode::Mode;

const NOTE: &str = "# q\n\nsome prose\n\n```db-postgres alias=q connection=c\nSELECT 1; UPDATE t SET a = 1 WHERE id = 2; SELECT 2\n```\n\n```http alias=ping\nGET https://x.test/ping\n```\n";

const ALT: KeyModifiers = KeyModifiers::ALT;
const ALT_SHIFT: KeyModifiers = KeyModifiers::ALT.union(KeyModifiers::SHIFT);

async fn app_on(mode: EditorMode) -> (App, TempDir, TempDir) {
    let data = TempDir::new().unwrap();
    let vault = TempDir::new().unwrap();
    std::fs::write(vault.path().join("q.md"), NOTE).unwrap();
    let pool = init_db(data.path()).await.unwrap();
    let resolved = ResolvedVault {
        vault: vault.path().to_path_buf(),
    };
    let mut app = App::new(Config::default(), resolved, pool);
    app.config.editor.mode = mode;
    app.open_document(PathBuf::from("q.md"), true).unwrap();
    (app, data, vault)
}

fn press(app: &mut App, code: KeyCode, mods: KeyModifiers) {
    dispatch(app, KeyEvent::new(code, mods));
}

fn chord(app: &mut App, c: char, mods: KeyModifiers) {
    press(app, KeyCode::Char(c), mods);
}

/// The unbound chords a stray Option / Alt press produces.
fn unbound_meta_chords(app: &mut App) {
    for c in ['q', 'y', 'w', 'z', 'u', 's', 'j'] {
        chord(app, c, ALT);
    }
    chord(app, 'Q', ALT_SHIFT);
    chord(app, 'D', ALT_SHIFT);
    chord(app, 'q', KeyModifiers::SUPER);
}

fn markdown(app: &App) -> String {
    app.document().unwrap().to_markdown()
}

fn block_seg(app: &App, n: usize) -> usize {
    app.document()
        .unwrap()
        .segments()
        .iter()
        .enumerate()
        .filter(|(_, s)| matches!(s, Segment::Block(_)))
        .nth(n)
        .map(|(i, _)| i)
        .unwrap()
}

fn cursor_in_prose(app: &mut App) {
    app.document_mut().unwrap().set_cursor(Cursor::InProse {
        segment_idx: 0,
        offset: 2,
    });
}

/// Park the cursor on the DB block's closing fence.
fn cursor_on_db_closer(app: &mut App) {
    let seg = block_seg(app, 0);
    let doc = app.document_mut().unwrap();
    let len = doc.block_at(seg).unwrap().raw.len_chars();
    doc.set_cursor(Cursor::InBlock {
        segment_idx: seg,
        offset: len - 1,
    });
}

#[tokio::test(flavor = "multi_thread")]
async fn standard_unbound_alt_letters_never_type_in_prose_or_a_block() {
    let (mut app, _d, _v) = app_on(EditorMode::Standard).await;
    cursor_in_prose(&mut app);
    let before = markdown(&app);
    unbound_meta_chords(&mut app);
    assert_eq!(markdown(&app), before, "prose");

    cursor_on_db_closer(&mut app);
    unbound_meta_chords(&mut app);
    assert_eq!(markdown(&app), before, "closing fence");

    // Plain and shifted keys still type.
    cursor_in_prose(&mut app);
    chord(&mut app, 'q', KeyModifiers::NONE);
    chord(&mut app, 'Q', KeyModifiers::SHIFT);
    assert_eq!(markdown(&app), before.replacen("# q", "# qQq", 1));
}

#[tokio::test(flavor = "multi_thread")]
async fn vim_unbound_alt_letters_never_type_or_run_a_command() {
    let (mut app, _d, _v) = app_on(EditorMode::Vim).await;
    cursor_in_prose(&mut app);
    let before = markdown(&app);
    // NORMAL: `Alt+s` / `Alt+u` / `Alt+Shift+D` must not reach `s`, `u`, `D`.
    unbound_meta_chords(&mut app);
    assert_eq!(markdown(&app), before, "normal");
    assert_eq!(app.vim.mode, Mode::Normal);

    chord(&mut app, 'i', KeyModifiers::NONE);
    assert_eq!(app.vim.mode, Mode::Insert);
    unbound_meta_chords(&mut app);
    assert_eq!(markdown(&app), before, "insert in prose");
    assert_eq!(app.vim.mode, Mode::Insert);
    chord(&mut app, 'Z', KeyModifiers::SHIFT);
    assert_ne!(markdown(&app), before, "plain typing still lands");
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);

    let (mut app, _d, _v) = app_on(EditorMode::Vim).await;
    let before = markdown(&app);
    cursor_on_db_closer(&mut app);
    chord(&mut app, 'i', KeyModifiers::NONE);
    unbound_meta_chords(&mut app);
    press(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    assert_eq!(markdown(&app), before, "insert in a block");
}

#[tokio::test(flavor = "multi_thread")]
async fn blocks_edit_field_drops_unbound_alt_letters() {
    for mode in [EditorMode::Vim, EditorMode::Standard] {
        let (mut app, _d, _v) = app_on(mode).await;
        let seg = block_seg(&app, 1);
        app.document_mut().unwrap().set_cursor(Cursor::InBlock {
            segment_idx: seg,
            offset: 0,
        });
        match mode {
            EditorMode::Vim => {
                chord(&mut app, 'g', KeyModifiers::NONE);
                chord(&mut app, 'o', KeyModifiers::NONE);
            }
            EditorMode::Standard => chord(&mut app, 'o', ALT),
        }
        assert_eq!(app.view(), AppView::Blocks, "{mode:?}");
        match mode {
            EditorMode::Vim => chord(&mut app, 'i', KeyModifiers::NONE),
            EditorMode::Standard => press(&mut app, KeyCode::Enter, KeyModifiers::NONE),
        }
        assert!(
            app.active_pane().unwrap().block_edit.is_some(),
            "{mode:?}: editing the URL"
        );
        let field = markdown(&app);
        unbound_meta_chords(&mut app);
        assert_eq!(markdown(&app), field, "{mode:?}");
        assert!(app.active_pane().unwrap().block_edit.is_some(), "{mode:?}");
        chord(&mut app, 'Z', KeyModifiers::SHIFT);
        assert!(markdown(&app).contains('Z'), "{mode:?}: typing still lands");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn kitty_alt_shift_0_cycles_the_multi_statement_result_without_typing() {
    for mode in [EditorMode::Standard, EditorMode::Vim] {
        let (mut app, _d, _v) = app_on(mode).await;
        let seg = block_seg(&app, 0);
        let doc = app.document_mut().unwrap();
        doc.block_at_mut(seg).unwrap().cached_result = Some(json!({"results": [
            {"kind": "select", "columns": [], "rows": [{"a": 1}], "has_more": false},
            {"kind": "mutation", "rows_affected": 4},
            {"kind": "select", "columns": [], "rows": [{"b": 9}], "has_more": false}
        ], "stats": {"elapsed_ms": 3}}));
        doc.set_cursor(Cursor::InBlock {
            segment_idx: seg,
            offset: 0,
        });
        let before = markdown(&app);
        let idx = |app: &App| {
            app.document()
                .unwrap()
                .block_at(seg)
                .unwrap()
                .active_result_index()
        };

        // Kitty base key: `Char('0')` / `Char('9')` + Alt + Shift.
        chord(&mut app, '0', ALT_SHIFT);
        assert_eq!(idx(&app), 1, "{mode:?}");
        chord(&mut app, '9', ALT_SHIFT);
        assert_eq!(idx(&app), 0, "{mode:?}");
        // Legacy: the produced symbol, with or without Shift.
        chord(&mut app, ')', ALT);
        assert_eq!(idx(&app), 1, "{mode:?}");
        chord(&mut app, ')', ALT_SHIFT);
        assert_eq!(idx(&app), 2, "{mode:?}");
        chord(&mut app, '(', ALT);
        assert_eq!(idx(&app), 1, "{mode:?}");

        assert_eq!(markdown(&app), before, "{mode:?}: nothing typed");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn prompts_and_form_fields_drop_unbound_alt_letters() {
    // Quick-open query.
    let (mut app, _d, _v) = app_on(EditorMode::Standard).await;
    chord(&mut app, 'p', KeyModifiers::CONTROL);
    unbound_meta_chords(&mut app);
    chord(&mut app, 'q', KeyModifiers::NONE);
    let Some(Modal::QuickOpen(qo)) = app.modal.as_ref() else {
        panic!("quick-open");
    };
    assert_eq!(qo.query.as_str(), "q");

    // Vim `:` prompt.
    let (mut app, _d, _v) = app_on(EditorMode::Vim).await;
    chord(&mut app, ':', KeyModifiers::NONE);
    unbound_meta_chords(&mut app);
    chord(&mut app, 'w', KeyModifiers::NONE);
    let (_, line) = app.modal.as_ref().and_then(|m| m.as_prompt()).unwrap();
    assert_eq!(line.as_str(), "w");

    // A modal form field, in both profiles.
    for mode in [EditorMode::Standard, EditorMode::Vim] {
        let (mut app, _d, _v) = app_on(mode).await;
        apply_action(&mut app, Action::OpenEnvsPage, true);
        apply_action(&mut app, Action::OpenEnvForm, true);
        unbound_meta_chords(&mut app);
        chord(&mut app, 'n', KeyModifiers::NONE);
        let text = app
            .modal
            .as_ref()
            .and_then(|m| m.text_input())
            .map(|t| t.current_text());
        assert_eq!(text.as_deref(), Some("n"), "{mode:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_blocks_chord_rebound_to_alt_does_not_type_in_doc() {
    let (mut app, _d, _v) = app_on(EditorMode::Standard).await;
    let cfg: KeymapConfig = toml::from_str("blocks_run = \"alt+b\"\n").unwrap();
    app.standard_keymap = crate::input::keymap::resolve_standard_keymap(&cfg);
    cursor_in_prose(&mut app);
    let before = markdown(&app);
    chord(&mut app, 'b', ALT);
    assert_eq!(markdown(&app), before);
    // The default bare `.` (`blocks_cancel`) still types outside BLOCKS.
    chord(&mut app, '.', KeyModifiers::NONE);
    assert_eq!(markdown(&app), before.replacen("# q", "# .q", 1));
}
