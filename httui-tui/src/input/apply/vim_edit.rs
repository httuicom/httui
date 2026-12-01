//! Vim insert-session and history details that sit around the plain
//! appliers: counted inserts (`3iZ<Esc>`, `3oZ<Esc>`), autoindent for
//! `o` / `O` (and taking an unused indent back out on `<Esc>`), vim's
//! undo / redo cursor, and the normal-mode motion rules (`$` stands on
//! the last char, jumps leave the `''` mark, a stuck `j` / `k` fails).

use crate::app::{App, StatusKind};
use crate::buffer::{Cursor, Document, Segment};
use crate::input::types::{InsertPos, Motion};
use crate::vim::insert::{position_for_insert, recoil_after_exit};
use crate::vim::mode::Mode;
use crate::vim::op_range::clamp_off_eol;
use crate::vim::source_pos::{cursor_at, cursor_pos, undo_cursor};

/// `i` / `a` / `o` / …: open the insert session with the pending count.
pub(crate) fn enter_insert(app: &mut App, pos: InsertPos) {
    let count = std::mem::replace(&mut app.vim.insert_count, 1);
    let opens_line = matches!(pos, InsertPos::LineAbove | InsertPos::LineBelow);
    let auto = app.auto_pairs_active() && opens_line;
    let mut indented = false;
    if let Some(doc) = app.document_mut() {
        doc.snapshot();
        let indent = line_indent(doc);
        position_for_insert(doc, pos);
        // Undo returns to where typing starts; `o` / `O` keep the
        // original line, which vim's off-by-one rule lands back on.
        if !opens_line {
            let at = doc.cursor();
            doc.set_undo_cursor(at);
        }
        if auto && !indent.is_empty() {
            for c in indent.chars() {
                doc.insert_char_at_cursor(c);
            }
            indented = true;
        }
    }
    app.vim.enter_insert();
    app.vim.insert_session.start_counted(pos, count);
    app.vim.insert_session.auto_indent = indented;
    app.refresh_viewport_for_cursor();
}

/// `<Esc>`: repeat the typed text for a count, drop an indent nothing
/// was typed after, recoil one column and record the change for `.`.
pub(crate) fn exit_insert(app: &mut App, recording: bool) {
    if super::edit::finish_replace(app, recording) {
        if let Some(doc) = app.document_mut() {
            recoil_after_exit(doc);
        }
        app.vim.enter_normal();
        return;
    }
    let session = &app.vim.insert_session;
    let typed = session.typed.clone();
    let (count, pos, auto_indent) = (session.count, session.pos, session.auto_indent);
    let record = app.vim.insert_session.finish();
    if typed.is_empty() && auto_indent {
        if let Some(doc) = app.document_mut() {
            strip_blank_line(doc);
        }
    }
    for _ in 1..count {
        if matches!(pos, Some(InsertPos::LineAbove | InsertPos::LineBelow)) {
            reopen_line(app);
        }
        for c in typed.chars() {
            if c == '\n' {
                super::typing::insert_newline(app);
            } else {
                super::typing::insert_char(app, c);
            }
        }
    }
    if let Some(doc) = app.document_mut() {
        recoil_after_exit(doc);
    }
    app.vim.registers.last_inserted = typed;
    app.vim.enter_normal();
    if recording {
        if let Some(record) = record {
            app.vim.last_change = Some(record);
        }
    }
}

/// A repeat of `3o…` / `3O…` opens its own line below the last one.
fn reopen_line(app: &mut App) {
    let auto = app.auto_pairs_active();
    if let Some(doc) = app.document_mut() {
        let indent = line_indent(doc);
        position_for_insert(doc, InsertPos::LineBelow);
        if auto {
            for c in indent.chars() {
                doc.insert_char_at_cursor(c);
            }
        }
    }
}

/// Leading whitespace of the cursor's whole line.
fn line_indent(doc: &Document) -> String {
    let (rope, offset) = match doc.cursor() {
        Cursor::InProse {
            segment_idx,
            offset,
        } => match doc.segments().get(segment_idx) {
            Some(Segment::Prose(r)) => (r.clone(), offset),
            _ => return String::new(),
        },
        Cursor::InBlock {
            segment_idx,
            offset,
        } => match doc.block_at(segment_idx) {
            Some(b) => (b.raw.clone(), offset),
            None => return String::new(),
        },
        Cursor::InBlockResult { .. } => return String::new(),
    };
    let start = crate::vim::op_range::line_start(&rope, offset);
    rope.slice(start..)
        .chars()
        .take_while(|c| matches!(c, ' ' | '\t'))
        .collect()
}

/// The caret's line holds only the indent autoindent put there.
fn strip_blank_line(doc: &mut Document) {
    let Cursor::InProse {
        segment_idx,
        offset,
    } = doc.cursor()
    else {
        return;
    };
    let Some(Segment::Prose(rope)) = doc.segments().get(segment_idx) else {
        return;
    };
    let start = crate::vim::op_range::line_start(rope, offset);
    let end = crate::vim::op_range::line_end(rope, offset);
    if rope
        .slice(start..end)
        .chars()
        .all(|c| matches!(c, ' ' | '\t'))
    {
        doc.delete_range_in_segment(segment_idx, start, end);
        doc.set_cursor(Cursor::InProse {
            segment_idx,
            offset: start,
        });
    }
}

/// `u` / `Ctrl-R` with vim's cursor placement (see
/// [`crate::vim::source_pos::undo_cursor`]). The cursor a redo
/// restores from is the one before the redo — after `u` that is where
/// the change started.
pub(crate) fn undo(app: &mut App, redo: bool) {
    let vim = app.config.editor.mode == crate::config::EditorMode::Vim;
    let Some(doc) = app.document_mut() else {
        return;
    };
    let before = doc.source_text();
    let pre = cursor_pos(doc);
    let done = if redo { doc.redo() } else { doc.undo() };
    if !done {
        let msg = if redo {
            "already at newest change"
        } else {
            "already at oldest change"
        };
        app.set_status(StatusKind::Info, msg);
        return;
    }
    let saved = if redo { pre } else { cursor_pos(doc) };
    let after = doc.source_text();
    if let Some(pos) = saved
        .filter(|_| vim)
        .and_then(|s| undo_cursor(&before, &after, s))
    {
        let c = cursor_at(doc, pos);
        doc.set_cursor(c);
    }
    app.refresh_viewport_for_cursor();
}

/// Before a vim normal-mode motion: marks jump on their own, and the
/// big jumps leave the `''` mark. Returns `true` when handled.
pub(crate) fn before_motion(app: &mut App, motion: Motion) -> bool {
    if !vim_normal(app) {
        return false;
    }
    match motion {
        Motion::Mark { name, linewise } => {
            crate::input::apply::marks_macros::jump_to_mark(app, name, linewise);
            true
        }
        Motion::DocStart
        | Motion::DocEnd
        | Motion::GotoLine(_)
        | Motion::Percent
        | Motion::MatchPair
        | Motion::ParagraphForward
        | Motion::ParagraphBackward
        | Motion::SentenceForward
        | Motion::SentenceBackward
        | Motion::ScreenTop
        | Motion::ScreenMiddle
        | Motion::ScreenBottom => {
            crate::input::apply::marks_macros::record_jump(app);
            false
        }
        _ => false,
    }
}

/// After a vim normal-mode motion: `$` stands on the last char and
/// keeps aiming at line ends for `j` / `k`; a `j` / `k`, `f` / `F` or
/// `%` that could not move fails (stopping a macro).
pub(crate) fn after_motion(app: &mut App, motion: Motion, from: Option<Cursor>) {
    if !vim_normal(app) {
        return;
    }
    let Some(doc) = app.document_mut() else {
        return;
    };
    if motion == Motion::LineEnd {
        clamp_normal_cursor(doc);
        doc.set_goal_col(u16::MAX);
    }
    let can_fail = matches!(
        motion,
        Motion::Up
            | Motion::Down
            | Motion::FindForward(_)
            | Motion::FindBackward(_)
            | Motion::MatchPair
    );
    let stuck = can_fail && from == Some(doc.cursor());
    if stuck {
        app.vim.failed = true;
    }
}

fn vim_normal(app: &App) -> bool {
    app.config.editor.mode == crate::config::EditorMode::Vim && app.vim.mode == Mode::Normal
}

/// Normal mode never rests on a line's end unless the line is empty;
/// a vertical-motion goal survives the nudge.
pub(crate) fn clamp_normal_cursor(doc: &mut Document) {
    let goal = doc.goal_col();
    let clamped = match doc.cursor() {
        Cursor::InProse {
            segment_idx,
            offset,
        } => match doc.segments().get(segment_idx) {
            Some(Segment::Prose(r)) => Cursor::InProse {
                segment_idx,
                offset: clamp_off_eol(r, offset),
            },
            _ => return,
        },
        Cursor::InBlock {
            segment_idx,
            offset,
        } => match doc.block_at(segment_idx) {
            Some(b) => Cursor::InBlock {
                segment_idx,
                offset: clamp_off_eol(&b.raw, offset),
            },
            None => return,
        },
        Cursor::InBlockResult { .. } => return,
    };
    if clamped != doc.cursor() {
        doc.set_cursor(clamped);
        if let Some(g) = goal {
            doc.set_goal_col(g);
        }
    }
}

#[cfg(test)]
#[path = "vim_edit_tests.rs"]
mod tests;
