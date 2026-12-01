//! Differential-testing harness against Neovim. Ignored by default;
//! driven by `tests/vim_diff/run.sh`, which feeds the same cases to
//! `nvim --clean` and diffs the two JSONL outputs.
//!
//! Input (`VIM_DIFF_CASES`): one JSON object per line —
//! `{"id", "lines": [..], "line": 1-based, "col": 0-based char, "keys"}`
//! with `keys` in Vim `<...>` notation. Output (`VIM_DIFF_OUT`): one
//! JSON object per case with the final buffer lines, cursor, mode and
//! unnamed register.

use std::io::{BufRead, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use httui_core::db::init_db;
use serde_json::{json, Value};
use tempfile::TempDir;

use crate::app::App;
use crate::buffer::{Cursor, Document};
use crate::config::{Config, EditorMode};
use crate::input::scope::dispatch;
use crate::vault::ResolvedVault;
use crate::vim::mode::Mode;
use crate::vim::state::VimState;

fn parse_keys(s: &str) -> Vec<KeyEvent> {
    let mut out = Vec::new();
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '<' {
            if let Some(rel) = chars[i..].iter().position(|&x| x == '>') {
                let name: String = chars[i + 1..i + rel].iter().collect();
                if let Some(k) = named_key(&name) {
                    out.push(k);
                    i += rel + 1;
                    continue;
                }
            }
        }
        out.push(char_key(c));
        i += 1;
    }
    out
}

fn char_key(c: char) -> KeyEvent {
    let mods = if c.is_ascii_uppercase() {
        KeyModifiers::SHIFT
    } else {
        KeyModifiers::NONE
    };
    KeyEvent::new(KeyCode::Char(c), mods)
}

fn named_key(name: &str) -> Option<KeyEvent> {
    let plain = |code| Some(KeyEvent::new(code, KeyModifiers::NONE));
    match name {
        "Esc" => plain(KeyCode::Esc),
        "CR" | "Enter" => plain(KeyCode::Enter),
        "BS" => plain(KeyCode::Backspace),
        "Del" => plain(KeyCode::Delete),
        "Tab" => plain(KeyCode::Tab),
        "Up" => plain(KeyCode::Up),
        "Down" => plain(KeyCode::Down),
        "Left" => plain(KeyCode::Left),
        "Right" => plain(KeyCode::Right),
        "Home" => plain(KeyCode::Home),
        "End" => plain(KeyCode::End),
        "lt" => Some(char_key('<')),
        "Space" => Some(char_key(' ')),
        _ => {
            let rest = name.strip_prefix("C-")?;
            let mut it = rest.chars();
            let c = it.next()?;
            if it.next().is_some() {
                return None;
            }
            Some(KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL))
        }
    }
}

fn mode_str(m: Mode) -> String {
    match m {
        Mode::Normal => "n".into(),
        Mode::Insert => "i".into(),
        Mode::Visual => "v".into(),
        Mode::VisualLine => "V".into(),
        Mode::CommandLine => "c".into(),
        other => format!("{other:?}"),
    }
}

/// Buffer lines as Neovim sees them: the final newline is not a line.
fn split_source(src: &str) -> Vec<String> {
    let body = src.strip_suffix('\n').unwrap_or(src);
    body.split('\n').map(str::to_string).collect()
}

fn line_col_of(src: &str, target: usize) -> (usize, usize) {
    let mut line = 1;
    let mut col = 0;
    for (i, ch) in src.chars().enumerate() {
        if i == target {
            break;
        }
        if ch == '\n' {
            line += 1;
            col = 0;
        } else {
            col += 1;
        }
    }
    (line, col)
}

fn load_case(app: &mut App, lines: &[String], line: usize, col: usize) {
    let text = format!("{}\n", lines.join("\n"));
    let mut doc = Document::from_markdown(&text).expect("parse case text");
    let target: usize = lines
        .iter()
        .take(line.saturating_sub(1))
        .map(|l| l.chars().count() + 1)
        .sum::<usize>()
        + col;
    let cur = doc.cursor_at_source_offset(target);
    doc.set_cursor(cur);
    *app.tabs.active_document_mut().expect("active doc") = doc;
    app.vim = VimState::new();
    app.modal = None;
}

fn snapshot(app: &App) -> Value {
    let doc = app.document().expect("doc");
    let src = doc.source_text();
    let (kind, seg, off) = match doc.cursor() {
        Cursor::InProse {
            segment_idx,
            offset,
        } => ("prose", segment_idx, offset),
        Cursor::InBlock {
            segment_idx,
            offset,
        } => ("block", segment_idx, offset),
        Cursor::InBlockResult { segment_idx, row } => ("result", segment_idx, row),
    };
    let g = if kind == "result" {
        0
    } else {
        doc.source_offset_for(seg, off)
    };
    let (line, col) = line_col_of(&src, g);
    json!({
        "lines": split_source(&src),
        "line": line,
        "col": col,
        "mode": mode_str(app.vim.mode),
        "reg": app.vim.unnamed.text,
        "regtype": if app.vim.unnamed.linewise { "V" } else { "v" },
        "cursor_kind": kind,
    })
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "driven by tests/vim_diff/run.sh"]
async fn vim_diff_run_cases() {
    let cases_path = std::env::var("VIM_DIFF_CASES").expect("VIM_DIFF_CASES");
    let out_path = std::env::var("VIM_DIFF_OUT").expect("VIM_DIFF_OUT");

    let data = TempDir::new().unwrap();
    let vault = TempDir::new().unwrap();
    std::fs::write(vault.path().join("case.md"), "x\n").unwrap();
    let pool = init_db(data.path()).await.unwrap();
    let make_app = || {
        let resolved = ResolvedVault {
            vault: vault.path().to_path_buf(),
        };
        let mut app = App::new(Config::default(), resolved, pool.clone());
        app.config.editor.mode = EditorMode::Vim;
        app.open_document(PathBuf::from("case.md"), true).unwrap();
        app
    };
    let mut app = make_app();

    // Test builds keep vim's clipboard in a per-thread fake; every case
    // starts from an empty one.

    let last_panic: Arc<Mutex<String>> = Arc::new(Mutex::new(String::new()));
    let sink = last_panic.clone();
    std::panic::set_hook(Box::new(move |info| {
        *sink.lock().unwrap() = info.to_string();
    }));

    let input = std::io::BufReader::new(std::fs::File::open(&cases_path).unwrap());
    let mut out = std::io::BufWriter::new(std::fs::File::create(&out_path).unwrap());
    for raw in input.lines() {
        let raw = raw.unwrap();
        if raw.trim().is_empty() {
            continue;
        }
        let case: Value = serde_json::from_str(&raw).unwrap();
        let id = case["id"].as_str().unwrap_or("").to_string();
        let lines: Vec<String> = case["lines"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect();
        let line = case["line"].as_u64().unwrap() as usize;
        let col = case["col"].as_u64().unwrap() as usize;
        let keys = parse_keys(case["keys"].as_str().unwrap());

        crate::input::apply::operator::registers::os::reset();
        let result = catch_unwind(AssertUnwindSafe(|| {
            load_case(&mut app, &lines, line, col);
            for k in &keys {
                dispatch(&mut app, *k);
            }
            snapshot(&app)
        }));
        let mut rec = match result {
            Ok(v) => v,
            Err(_) => {
                let msg = last_panic.lock().unwrap().clone();
                app = make_app();
                json!({ "panic": msg })
            }
        };
        rec["id"] = Value::String(id);
        writeln!(out, "{rec}").unwrap();
    }
    out.flush().unwrap();
    let _ = std::panic::take_hook();
}
