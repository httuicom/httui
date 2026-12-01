//! Shared kit for vim flow tests: an app on a note, keys in vim's
//! `<...>` notation driven through the scope walker, and the buffer /
//! cursor read back as vim sees them.

use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use httui_core::db::init_db;
use tempfile::TempDir;

use crate::app::App;
use crate::config::{Config, EditorMode};
use crate::input::scope::dispatch;
use crate::vault::ResolvedVault;
use crate::vim::source_pos::{self, cursor_at, cursor_pos};

/// A vim-mode app on `lines`, cursor at 1-based `line` / 0-based `col`.
pub async fn vim_app(lines: &[&str], line: usize, col: usize) -> (App, TempDir, TempDir) {
    crate::input::apply::operator::registers::os::reset();
    let data = TempDir::new().unwrap();
    let vault = TempDir::new().unwrap();
    let text = format!("{}\n", lines.join("\n"));
    std::fs::write(vault.path().join("n.md"), &text).unwrap();
    let pool = init_db(data.path()).await.unwrap();
    let resolved = ResolvedVault {
        vault: vault.path().to_path_buf(),
    };
    let mut config = Config::default();
    config.editor.mode = EditorMode::Vim;
    let mut app = App::new(config, resolved, pool);
    app.open_document(PathBuf::from("n.md"), true).unwrap();
    let doc = app.document_mut().unwrap();
    let c = cursor_at(doc, (line - 1, col));
    doc.set_cursor(c);
    (app, data, vault)
}

fn key_of(name: &str) -> Option<KeyEvent> {
    let plain = |code| Some(KeyEvent::new(code, KeyModifiers::NONE));
    match name {
        "Esc" => plain(KeyCode::Esc),
        "CR" => plain(KeyCode::Enter),
        "BS" => plain(KeyCode::Backspace),
        "Up" => plain(KeyCode::Up),
        "Down" => plain(KeyCode::Down),
        "Tab" => plain(KeyCode::Tab),
        "lt" => plain(KeyCode::Char('<')),
        "Space" => plain(KeyCode::Char(' ')),
        _ => {
            let c = name.strip_prefix("C-")?.chars().next()?;
            Some(KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL))
        }
    }
}

/// Type `text`: plain chars, plus `<Esc>`, `<CR>`, `<BS>`, `<Up>`,
/// `<Down>`, `<Tab>`, `<lt>`, `<Space>` and `<C-x>`.
pub fn keys(app: &mut App, text: &str) {
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if c == '<' {
            if let Some(end) = rest.find('>') {
                if let Some(k) = key_of(&rest[1..end]) {
                    dispatch(app, k);
                    rest = &rest[end + 1..];
                    continue;
                }
            }
        }
        let mods = if c.is_ascii_uppercase() {
            KeyModifiers::SHIFT
        } else {
            KeyModifiers::NONE
        };
        dispatch(app, KeyEvent::new(KeyCode::Char(c), mods));
        rest = &rest[c.len_utf8()..];
    }
}

/// The buffer's lines, the final newline not starting a line.
pub fn lines(app: &App) -> Vec<String> {
    let text = app.document().unwrap().source_text();
    source_pos::lines(&text)
        .into_iter()
        .map(str::to_string)
        .collect()
}

/// The cursor as 1-based line, 0-based column.
pub fn cur(app: &App) -> (usize, usize) {
    let (l, c) = cursor_pos(app.document().unwrap()).unwrap();
    (l + 1, c)
}

/// `(lines, cursor)` after typing `text` from a fresh app.
pub async fn run(
    buf: &[&str],
    line: usize,
    col: usize,
    text: &str,
) -> (Vec<String>, (usize, usize)) {
    let (mut app, _d, _v) = vim_app(buf, line, col).await;
    keys(&mut app, text);
    (lines(&app), cur(&app))
}
