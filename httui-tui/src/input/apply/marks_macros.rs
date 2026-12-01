//! Marks (`m{a-z}`, `'{a-z}`, `` `{a-z} ``, `''`), macros (`q{reg}` …
//! `q`, `[count]@{reg}`, `@@`, `@:`) and `Ctrl-R {reg}` in insert mode.

use crate::app::App;
use crate::buffer::{Cursor, Document};
use crate::input::action::Action;
use crate::input::types::Motion;
use crate::vim::macro_keys;
use crate::vim::source_pos::{self, cursor_pos};

/// Nested `@` playback stops here: a macro that calls itself without
/// ever failing would otherwise recurse forever.
const MAX_MACRO_DEPTH: usize = 40;

pub(crate) fn apply_marks_macros(app: &mut App, action: Action) {
    match action {
        Action::SetMark(name) => set_mark(app, name),
        Action::RecordMacro(name) => start_recording(app, name),
        Action::StopRecording => stop_recording(app),
        Action::PlayMacro(name, count) => play(app, name, count),
        Action::InsertRegister(name) => insert_register(app, name),
        _ => unreachable!("apply_marks_macros: action outside the group"),
    }
}

/// The cursor for mark `name`: its line's first non-blank when
/// `linewise`, else its exact spot, pulled back inside the line.
fn resolve(doc: &Document, name: char, linewise: bool) -> Option<Cursor> {
    let (line, col) = doc.marks().get(name)?;
    let col = if linewise {
        let text = doc.source_text();
        let lines = source_pos::lines(&text);
        source_pos::first_non_blank(lines[line.min(lines.len() - 1)])
    } else {
        col
    };
    Some(source_pos::cursor_at(doc, (line, col)))
}

fn set_mark(app: &mut App, name: char) {
    let Some(doc) = app.document_mut() else {
        return;
    };
    let ok = cursor_pos(doc).is_some_and(|pos| doc.marks_mut().set(name, pos));
    if !ok {
        app.vim.failed = true;
    }
}

/// Remember where a jump starts, for `''`.
pub(crate) fn record_jump(app: &mut App) {
    if let Some(doc) = app.document_mut() {
        if let Some(pos) = cursor_pos(doc) {
            doc.marks_mut().set('\'', pos);
        }
    }
}

/// The target of a mark motion under an operator: `Some(None)` when
/// the mark is unset, `None` for any other motion.
pub(crate) fn mark_target(app: &App, motion: Motion) -> Option<Option<Cursor>> {
    let Motion::Mark { name, linewise } = motion else {
        return None;
    };
    Some(app.document().and_then(|d| resolve(d, name, linewise)))
}

/// `'a` / `` `a `` / `''`: jump, leaving the start behind for `''`.
pub(crate) fn jump_to_mark(app: &mut App, name: char, linewise: bool) {
    let Some(doc) = app.document_mut() else {
        return;
    };
    let Some(target) = resolve(doc, name, linewise) else {
        app.vim.failed = true;
        return;
    };
    if let Some(from) = cursor_pos(doc) {
        doc.marks_mut().set('\'', from);
    }
    doc.set_cursor(target);
    app.refresh_viewport_for_cursor();
}

fn start_recording(app: &mut App, name: char) {
    if name.is_ascii_alphanumeric() {
        app.vim.recording = Some((name, Vec::new()));
    } else {
        app.vim.failed = true;
    }
}

fn stop_recording(app: &mut App) {
    let Some((name, mut keys)) = app.vim.recording.take() else {
        return;
    };
    // The `q` that stopped the recording was recorded too.
    keys.pop();
    app.vim
        .registers
        .record_macro(name, macro_keys::encode(&keys));
}

fn play(app: &mut App, name: char, count: usize) {
    let name = match name {
        '@' => match app.vim.last_macro {
            Some(n) => n,
            None => {
                app.vim.failed = true;
                return;
            }
        },
        n => n,
    };
    if app.vim.macro_depth >= MAX_MACRO_DEPTH {
        app.vim.failed = true;
        return;
    }
    app.vim.last_macro = Some(name);
    if name == ':' {
        let line = app.vim.registers.last_cmdline.clone();
        for _ in 0..count.max(1) {
            crate::input::apply::misc::run_cmdline(app, &line);
        }
        return;
    }
    let text = app.vim.registers.get(&app.vim.unnamed, Some(name)).text;
    let keys = macro_keys::decode(&text);
    if keys.is_empty() {
        app.vim.failed = true;
        return;
    }
    app.vim.macro_depth += 1;
    'runs: for _ in 0..count.max(1) {
        for key in &keys {
            crate::input::scope::dispatch(app, *key);
            if app.vim.failed {
                break 'runs;
            }
        }
    }
    app.vim.macro_depth -= 1;
}

/// `Ctrl-R {reg}`: the register's text goes in literally (no
/// auto-pairs) and counts as typed, so `.` repeats it.
fn insert_register(app: &mut App, name: char) {
    let reg = crate::input::apply::operator::registers::for_paste(app, Some(name));
    if let Some(doc) = app.document_mut() {
        for c in reg.text.chars() {
            if c == '\n' {
                doc.insert_newline_at_cursor();
            } else {
                doc.insert_char_at_cursor(c);
            }
        }
    }
    for c in reg.text.chars() {
        app.vim.insert_session.push_char(c);
    }
    app.refresh_viewport_for_cursor();
}

#[cfg(test)]
#[path = "marks_macros_tests.rs"]
mod tests;
