//! Surround commands against the document: resolve where they act,
//! wait for the surrounding char or the prompt answers, edit as one
//! undo step and record what `.` replays (see [`crate::vim::surround`]).

use ropey::Rope;

use crate::app::{App, StatusKind};
use crate::buffer::{Cursor, Segment};
use crate::input::types::{EditTarget, Motion, MotionClass, Operator, SurroundCmd, TextObject};
use crate::modal::{Modal, PromptKind};
use crate::vim::change::ChangeRecord;
use crate::vim::edit::prose_cursor;
use crate::vim::lineedit::LineEdit;
use crate::vim::mode::Mode;
use crate::vim::op_range::{self, Span};
use crate::vim::surround::{
    self, plan, search, AddAt, Ask, Found, Input, Job, Keys, Marks, Output, Plan, Prompting, Redo,
};

pub(crate) fn apply(app: &mut App, step: SurroundCmd, count: usize, recording: bool) {
    if app.db_row_detail().is_some() || app.http_response_detail().is_some() {
        if step == SurroundCmd::Visual {
            crate::input::apply::operator::return_from_visual(app);
        }
        return;
    }
    let count = count.max(1);
    match step {
        SurroundCmd::Target(target, n) => start_add(app, target, n, count, recording),
        SurroundCmd::Visual => start_visual(app, count),
        SurroundCmd::Delete('?') => {
            record(app, recording, Redo::DeleteAsk { count: Some(count) });
            ask(
                app,
                Job::DeleteInput { count },
                '?',
                &[Ask::Left, Ask::Right],
            );
        }
        SurroundCmd::Delete(c) => delete(app, Input::Id(c), count, recording),
        SurroundCmd::ReplaceFrom('?') => {
            record(app, recording, Redo::ReplaceAskBoth { count: Some(count) });
            ask(
                app,
                Job::ReplaceInput { count },
                '?',
                &[Ask::Left, Ask::Right],
            );
        }
        SurroundCmd::ReplaceFrom(c) => replace_from(app, Input::Id(c), count, recording),
        SurroundCmd::Char(c) => surrounding(app, c, recording),
    }
    app.refresh_viewport_for_cursor();
}

/// `.`: the recorded command again from the cursor.
pub(crate) fn replay(app: &mut App, redo: Redo) {
    match redo {
        Redo::Add {
            target,
            count,
            left,
            right,
        } => match target_at(app, target, count) {
            Some(at) => add(app, at, &left, &right),
            None => app.vim.failed = true,
        },
        Redo::AddAsk {
            target,
            count,
            times,
        } => match target_at(app, target, count) {
            Some(at) => wait_add(app, at, times.unwrap_or(1), Some((target, count))),
            None => app.vim.failed = true,
        },
        Redo::Delete { input, count } => delete(app, input, count, false),
        Redo::DeleteAsk { count } => {
            app.vim.edit.surround = Some(Keys::Delete {
                count: count.unwrap_or(1),
            })
        }
        Redo::Replace {
            input,
            count,
            left,
            right,
        } => {
            if let Some((seg, found, cursor)) = find(app, &input, count) {
                run(app, seg, cursor, |r| {
                    plan::replace(r, &found, &left, &right)
                });
            }
        }
        Redo::ReplaceAsk { input, count } => replace_from(app, input, count, false),
        Redo::ReplaceAskBoth { count } => {
            app.vim.edit.surround = Some(Keys::Replace {
                count: count.unwrap_or(1),
            })
        }
    }
    app.refresh_viewport_for_cursor();
}

/// Enter at a surround prompt. The prompt's keys reach here as a modal
/// effect, never recorded, yet a finished command is what `.` repeats.
pub(crate) fn answered(app: &mut App, text: String) {
    let recording = true;
    app.modal = None;
    let prompt = app.vim.edit.surround_prompt.take();
    app.vim.enter_normal();
    let Some(mut p) = prompt.map(|p| *p) else {
        return;
    };
    let typed_input = matches!(p.job, Job::DeleteInput { .. } | Job::ReplaceInput { .. });
    if typed_input && text.is_empty() {
        return;
    }
    p.answers.push(text);
    if p.asks.len() > 1 {
        p.asks.remove(0);
        open_prompt(app, p);
        return;
    }
    let swap = crate::input::block_swap::InBlockSwap::maybe_enter(app);
    match p.job {
        Job::DeleteInput { count } => delete(app, custom(&p.answers), count, recording),
        Job::ReplaceInput { count } => replace_from(app, custom(&p.answers), count, recording),
        job => {
            let (left, right) = surround::output_from(p.id, &p.answers);
            finish(app, job, left, right, recording);
        }
    }
    if let Some(swap) = swap {
        swap.exit(app);
    }
    app.refresh_viewport_for_cursor();
}

fn custom(answers: &[String]) -> Input {
    let part = |i: usize| answers.get(i).cloned().unwrap_or_default();
    Input::Custom(part(0), part(1))
}

fn start_add(app: &mut App, target: EditTarget, n: usize, times: usize, recording: bool) {
    let Some(at) = target_at(app, target, n) else {
        app.vim.failed = true;
        return;
    };
    let redo = Redo::AddAsk {
        target,
        count: n,
        times: Some(times),
    };
    record(app, recording, redo);
    wait_add(app, at, times, Some((target, n)));
}

/// Like `g@`, park the cursor on the start of what the add covers
/// while it waits for the surrounding.
fn wait_add(app: &mut App, at: AddAt, times: usize, redo: Option<(EditTarget, usize)>) {
    if let Some(doc) = app.document_mut() {
        doc.set_cursor(Cursor::InProse {
            segment_idx: at.seg,
            offset: at.undo,
        });
    }
    wait(app, Job::Add { at, times, redo });
}

/// Visual `S`: leave visual with the cursor on the selection's start,
/// as vim's `:` does, then wait for the surrounding. Like mini.surround
/// it drops the parts a `.` of an earlier surround would reuse.
fn start_visual(app: &mut App, times: usize) {
    let linewise = app.vim.mode == Mode::VisualLine;
    let anchor = app.vim.visual_anchor;
    let at = app.document().and_then(|doc| {
        let (seg, cur, rope) = prose_cursor(doc)?;
        let a = anchor_offset(anchor?, seg)?;
        let start = if linewise {
            rope.line_to_char(rope.char_to_line(a)).min(cur)
        } else {
            a.min(cur)
        };
        let marks = Marks::visual(rope, a, cur, linewise);
        Some(AddAt {
            seg,
            marks,
            undo: start,
            len: rope.len_chars(),
        })
    });
    crate::input::apply::operator::return_from_visual(app);
    if let Some(ChangeRecord::Surround(redo)) = &app.vim.last_change {
        let redo = redo.clone().forget_parts();
        app.vim.last_change = Some(ChangeRecord::Surround(redo));
    }
    if let Some(at) = at {
        wait_add(app, at, times, None);
    }
}

fn delete(app: &mut App, input: Input, count: usize, recording: bool) {
    let found = find(app, &input, count);
    record(app, recording, Redo::Delete { input, count });
    if let Some((seg, found, cursor)) = found {
        run(app, seg, cursor, |r| plan::delete(r, &found));
    }
}

/// `cs{old}`: find it, then wait for the new surrounding.
fn replace_from(app: &mut App, input: Input, count: usize, recording: bool) {
    let found = find(app, &input, count);
    let redo = Redo::ReplaceAsk {
        input: input.clone(),
        count,
    };
    record(app, recording, redo);
    let len = app
        .document()
        .and_then(prose_cursor)
        .map_or(0, |(_, _, rope)| rope.len_chars());
    if let Some((seg, found, cursor)) = found {
        let job = Job::Replace {
            seg,
            found,
            input,
            count,
            cursor,
            len,
        };
        wait(app, job);
    }
}

/// The surrounding char a waiting job reads.
fn surrounding(app: &mut App, c: char, recording: bool) {
    let Some(job) = app.vim.edit.surround_job.take() else {
        return;
    };
    match surround::output(c) {
        Output::Parts(left, right) => finish(app, *job, left, right, recording),
        Output::Asks(asks) => ask(app, *job, c, asks),
    }
}

fn finish(app: &mut App, job: Job, left: String, right: String, recording: bool) {
    match job {
        Job::Add { at, times, redo } => {
            if !unmoved(app, at.seg, at.undo, at.len) {
                return;
            }
            let (left, right) = (left.repeat(times), right.repeat(times));
            add(app, at, &left, &right);
            if let Some((target, count)) = redo {
                let redo = Redo::Add {
                    target,
                    count,
                    left,
                    right,
                };
                record(app, recording, redo);
            }
        }
        Job::Replace {
            seg,
            found,
            input,
            count,
            cursor,
            len,
        } => {
            if !unmoved(app, seg, cursor, len) {
                return;
            }
            run(app, seg, cursor, |r| {
                plan::replace(r, &found, &left, &right)
            });
            let redo = Redo::Replace {
                input,
                count,
                left,
                right,
            };
            record(app, recording, redo);
        }
        Job::DeleteInput { .. } | Job::ReplaceInput { .. } => {}
    }
}

fn add(app: &mut App, at: AddAt, left: &str, right: &str) {
    run(app, at.seg, at.undo, |r| {
        plan::add(r, &at.marks, left, right)
    });
}

fn wait(app: &mut App, job: Job) {
    app.vim.edit.surround_job = Some(Box::new(job));
    app.vim.edit.surround = Some(Keys::Char);
}

fn record(app: &mut App, recording: bool, redo: Redo) {
    if recording {
        app.vim.last_change = Some(ChangeRecord::Surround(redo));
    }
}

fn ask(app: &mut App, job: Job, id: char, asks: &[Ask]) {
    let p = Prompting {
        job,
        id,
        answers: Vec::new(),
        asks: asks.to_vec(),
    };
    open_prompt(app, p);
}

fn open_prompt(app: &mut App, p: Prompting) {
    let Some(&first) = p.asks.first() else {
        return;
    };
    app.modal = Some(Modal::Prompt(PromptKind::Surround(first), LineEdit::new()));
    app.vim.mode = Mode::CommandLine;
    app.vim.edit.surround_prompt = Some(Box::new(p));
}

/// Where `g@` with `target` acts from the cursor; `None` when its
/// motion fails. An empty exclusive motion ends one char before the
/// cursor; an empty inclusive one or text object ends on it.
fn target_at(app: &mut App, target: EditTarget, count: usize) -> Option<AddAt> {
    let viewport = app.viewport_height();
    let mark = match target {
        EditTarget::Motion(m) => crate::input::apply::marks_macros::mark_target(app, m),
        _ => None,
    };
    let doc = app.document_mut()?;
    let (_, cursor, _) = prose_cursor(doc)?;
    let span = match target {
        EditTarget::Motion(m) => {
            op_range::motion_span(Operator::Yank, m, count, doc, viewport, mark)
        }
        EditTarget::TextObject(t) => crate::vim::operator::text_object_span(t, count, doc),
        _ => Span::Failed,
    };
    let (seg, _, rope) = prose_cursor(doc)?;
    let blank_line = crate::vim::edit::line_text(rope, rope.char_to_line(cursor)).is_empty();
    let len = rope.len_chars();
    let span = match (span, target) {
        // Under an operator `h` in column 0 covers nothing instead of failing.
        (Span::Failed, EditTarget::Motion(Motion::Left)) => Span::Empty,
        (Span::Failed, EditTarget::TextObject(TextObject::BigWord { around: false }))
            if blank_line =>
        {
            Span::Empty
        }
        (Span::Failed, EditTarget::TextObject(TextObject::Paragraph { .. }))
            if rope.len_chars() == 0 =>
        {
            return Some(AddAt {
                seg,
                marks: Marks::of_range(rope, op_range::lines_range(rope, 0, 0)),
                undo: 0,
                len: 0,
            });
        }
        (span, _) => span,
    };
    let exclusive = match target {
        EditTarget::Motion(m) => m.class() == MotionClass::Exclusive,
        _ => false,
    };
    match span {
        Span::Failed => None,
        Span::Empty => Some(AddAt {
            seg,
            marks: Marks::empty(rope, cursor, exclusive),
            undo: cursor,
            len,
        }),
        Span::Text {
            seg, range, undo, ..
        } => Some(AddAt {
            seg,
            marks: Marks::of_range(rope, range),
            undo,
            len,
        }),
    }
}

/// The `count`-th `input` surrounding around the cursor, with the
/// cursor's segment and offset.
fn find(app: &mut App, input: &Input, count: usize) -> Option<(usize, Found, usize)> {
    let doc = app.document()?;
    let (seg, off, rope) = prose_cursor(doc)?;
    let line = rope.char_to_line(off);
    let col = off - rope.line_to_char(line);
    let found = search::find(rope, line, col, &input.spec(), count);
    if found.is_none() {
        let what = match input {
            Input::Id(c) => c.to_string(),
            Input::Custom(l, r) => format!("{l}…{r}"),
        };
        app.set_status(StatusKind::Info, format!("no surrounding {what} found"));
    }
    found.map(|f| (seg, f, off))
}

/// Still on the note and spot a waiting job was resolved on: a key in
/// between that switched tab or pane drops the job.
fn unmoved(app: &App, seg: usize, cursor: usize, len: usize) -> bool {
    app.document()
        .and_then(prose_cursor)
        .is_some_and(|(s, off, rope)| {
            s == seg && rope.len_chars() == len && off == op_range::clamp_off_eol(rope, cursor)
        })
}

/// Run `plan` over prose run `seg` as one undo step that brings the
/// cursor back to `undo`.
fn run(app: &mut App, seg: usize, undo: usize, plan: impl FnOnce(&Rope) -> Plan) {
    let Some(doc) = app.document_mut() else {
        return;
    };
    let Some(Segment::Prose(rope)) = doc.segments().get(seg) else {
        return;
    };
    let plan = plan(rope);
    doc.snapshot();
    doc.set_undo_cursor(Cursor::InProse {
        segment_idx: seg,
        offset: undo,
    });
    for (start, end, text) in &plan.splices {
        doc.delete_range_in_segment(seg, *start, *end);
        doc.insert_text_in_segment(seg, *start, text);
    }
    let offset = match doc.segments().get(seg) {
        Some(Segment::Prose(rope)) => op_range::clamp_off_eol(rope, plan.cursor),
        _ => plan.cursor,
    };
    doc.set_cursor(Cursor::InProse {
        segment_idx: seg,
        offset,
    });
    doc.mark_dirty();
}

/// A visual anchor in the cursor's segment, swapped blocks included.
fn anchor_offset(anchor: Cursor, seg: usize) -> Option<usize> {
    match anchor {
        Cursor::InProse {
            segment_idx,
            offset,
        }
        | Cursor::InBlock {
            segment_idx,
            offset,
        } if segment_idx == seg => Some(offset),
        _ => None,
    }
}

#[cfg(test)]
#[path = "surround_tests.rs"]
mod tests;
