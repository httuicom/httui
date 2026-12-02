//! `Action::Edit` — join, replace, case, shift, increment and replace
//! mode — each one undo step and one `.` repeat. In visual mode the
//! commands take the selection and end the mode.

use crate::app::App;
use crate::buffer::Cursor;
use crate::input::types::{EditCmd, EditTarget, Operator, Region, Transform};
use crate::vim::change::ChangeRecord;
use crate::vim::edit::range::{self, Span};
use crate::vim::edit::{case, incr, join, prose_cursor, replace, shift, Splice};
use crate::vim::mode::Mode;
use crate::vim::op_range;

pub(crate) fn apply_edit(app: &mut App, cmd: EditCmd, count: usize, recording: bool) {
    if cmd == EditCmd::EnterReplace {
        enter_replace(app);
        return;
    }
    if let EditCmd::Surround(step) = cmd {
        super::surround::apply(app, step, count, recording);
        return;
    }
    let visual = match app.vim.mode {
        Mode::Visual | Mode::VisualLine => app
            .vim
            .visual_anchor
            .map(|a| (a, app.vim.mode == Mode::VisualLine)),
        _ => None,
    };
    let planned = app
        .document_mut()
        .and_then(|doc| plan(doc, cmd, count, visual));
    if let Some((splice, repeat)) = planned {
        if let Some(doc) = app.document_mut() {
            doc.snapshot();
            splice.apply(doc);
        }
        if let (true, Some(repeat)) = (recording, repeat) {
            app.vim.last_change = Some(repeat);
        }
    }
    if visual.is_some() {
        crate::input::apply::operator::return_from_visual(app);
    }
    app.refresh_viewport_for_cursor();
}

/// The splice `cmd` makes, and the record `.` replays (none for a
/// visual `r`, whose replay has no selection to fill).
fn plan(
    doc: &mut crate::buffer::Document,
    cmd: EditCmd,
    count: usize,
    visual: Option<(Cursor, bool)>,
) -> Option<(Splice, Option<ChangeRecord>)> {
    let record = |cmd: EditCmd, count: usize| Some(ChangeRecord::Edit(cmd, count));
    match cmd {
        EditCmd::Join { spaces } => match visual {
            Some(v) => {
                let (seg, span) = range::resolve(doc, EditTarget::Visual, 1, Some(v))?;
                let (_, _, rope) = prose_cursor(doc)?;
                let (first, last) = span.lines(rope);
                let lines = last - first + 1;
                let s = join::plan_lines(rope, seg, first, lines, spaces)?;
                Some((s, record(cmd, lines)))
            }
            None => Some((join::plan(doc, count, spaces)?, record(cmd, count))),
        },
        EditCmd::Replace(c) => match visual {
            Some(v) => {
                let (seg, span) = range::resolve(doc, EditTarget::Visual, 1, Some(v))?;
                let (_, _, rope) = prose_cursor(doc)?;
                let (start, end) = span.chars(rope);
                let text: String = rope
                    .slice(start..end)
                    .chars()
                    .map(|ch| if ch == '\n' { ch } else { c })
                    .collect();
                let splice = Splice {
                    segment_idx: seg,
                    start,
                    end,
                    text,
                    cursor: start,
                };
                Some((splice, None))
            }
            None => Some((replace::plan(doc, c, count)?, record(cmd, count))),
        },
        EditCmd::Increment { down } => {
            let delta = count.max(1) as i64 * if down { -1 } else { 1 };
            Some((incr::plan(doc, delta)?, record(cmd, count)))
        }
        EditCmd::Transform(t, target) => transform(doc, t, target, count, visual),
        EditCmd::EnterReplace | EditCmd::Surround(_) => None,
    }
}

fn transform(
    doc: &mut crate::buffer::Document,
    t: Transform,
    target: EditTarget,
    count: usize,
    visual: Option<(Cursor, bool)>,
) -> Option<(Splice, Option<ChangeRecord>)> {
    let target = if visual.is_some() {
        EditTarget::Visual
    } else {
        target
    };
    let shifting = matches!(t, Transform::ShiftRight | Transform::ShiftLeft);
    let span_count = if shifting && visual.is_some() {
        1
    } else {
        count
    };
    let (seg, span) = range::resolve(doc, target, span_count, visual)?;
    let (_, offset, rope) = prose_cursor(doc)?;
    let repeat = match (visual, target) {
        (Some((anchor, linewise)), _) => {
            let a = match anchor {
                Cursor::InProse { offset, .. } | Cursor::InBlock { offset, .. } => offset,
                Cursor::InBlockResult { .. } => offset,
            };
            let region = range::region_of(rope, a, offset, linewise);
            let n = if shifting { count } else { 1 };
            Some(ChangeRecord::Edit(
                EditCmd::Transform(t, EditTarget::Region(region)),
                n,
            ))
        }
        (None, _) => Some(ChangeRecord::Edit(EditCmd::Transform(t, target), count)),
    };
    if shifting {
        let levels = if visual.is_some() { count } else { 1 };
        let right = t == Transform::ShiftRight;
        let s = shift::plan(rope, seg, span.lines(rope), right, levels);
        return Some((s, repeat));
    }
    let (start, end) = span.chars(rope);
    let cursor = match (target, span) {
        (EditTarget::Chars, _) => {
            let line_end = crate::vim::edit::line_bounds(rope, rope.char_to_line(start)).1;
            end.min(line_end.saturating_sub(1)).max(start)
        }
        // `g~~`: the operator ends where the motion (the line's first
        // non-blank) or the cursor came first; a count keeps the cursor.
        (EditTarget::Lines, _) if count > 1 => offset,
        (EditTarget::Lines, Span::Lines(first, _)) => offset.min(first_non_blank(rope, first)),
        (_, Span::Lines(first, _)) => first_non_blank(rope, first),
        _ => start,
    };
    Some((case::plan(rope, seg, (start, end), t, cursor), repeat))
}

/// `line`'s first non-blank, or its last char when it is all blanks.
fn first_non_blank(rope: &ropey::Rope, line: usize) -> usize {
    let start = rope.line_to_char(line);
    op_range::clamp_off_eol(rope, op_range::first_non_blank(rope, start))
}

/// `R`: insert mode that overwrites; see `replace_char`.
fn enter_replace(app: &mut App) {
    if let Some(doc) = app.document_mut() {
        doc.snapshot();
    }
    app.vim.enter_insert();
    app.vim.insert_session = Default::default();
    app.vim.edit.replaced = Some(Vec::new());
}

/// A typed char in replace mode.
pub(crate) fn replace_char(app: &mut App, c: char) {
    let planned = app.document().and_then(|d| replace::overwrite(d, c));
    if let Some((splice, old)) = planned {
        if let Some(doc) = app.document_mut() {
            splice.apply(doc);
        }
        if let Some(stack) = app.vim.edit.replaced.as_mut() {
            stack.push(old);
        }
        app.vim.insert_session.push_char(c);
    }
    app.refresh_viewport_for_cursor();
}

/// `<BS>` in replace mode: undo the last overwrite of this session, or
/// just step left past where it started.
pub(crate) fn replace_backspace(app: &mut App) {
    let last = app.vim.edit.replaced.as_mut().and_then(Vec::pop);
    let Some(doc) = app.document_mut() else {
        return;
    };
    match last {
        Some(old) => {
            if let Some(s) = replace::restore(doc, old) {
                s.apply(doc);
            }
            app.vim.insert_session.pop_char();
        }
        None => crate::vim::motions::apply_caret(
            crate::input::types::Motion::Left,
            doc,
            1,
            0,
            crate::vim::motions::Caret::Between,
        ),
    }
}

/// `<Esc>` from replace mode: record what was typed for `.`.
pub(crate) fn finish_replace(app: &mut App, recording: bool) -> bool {
    if app.vim.edit.replaced.take().is_none() {
        return false;
    }
    let typed = std::mem::take(&mut app.vim.insert_session.typed);
    if recording && !typed.is_empty() {
        app.vim.last_change = Some(ChangeRecord::Replace(typed));
    }
    true
}

/// `.` for `R…<Esc>`: overwrite the same text from the cursor.
pub(crate) fn replay_replace(app: &mut App, typed: &str) {
    enter_replace(app);
    for c in typed.chars() {
        replace_char(app, c);
    }
    crate::input::dispatch::apply_action(app, crate::input::action::Action::ExitInsert, false);
}

/// `.` for a visual `d` / `c`: select the same extent from the cursor
/// and run the operator again.
pub(crate) fn replay_visual(app: &mut App, op: Operator, region: Region) {
    let Some(doc) = app.document_mut() else {
        return;
    };
    let Some((seg, span)) = range::resolve(doc, EditTarget::Region(region), 1, None) else {
        return;
    };
    let Some((_, _, rope)) = prose_cursor(doc) else {
        return;
    };
    let (start, end) = span.chars(rope);
    let at = |offset| Cursor::InProse {
        segment_idx: seg,
        offset,
    };
    doc.set_cursor(at(end.saturating_sub(1).max(start)));
    if region.linewise {
        app.vim.enter_visual_line(at(start));
    } else {
        app.vim.enter_visual(at(start));
    }
    crate::input::apply::operator::apply_visual_operator(app, op, false);
}

#[cfg(test)]
#[path = "edit_tests.rs"]
mod tests;
