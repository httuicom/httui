//! Operator ranges: turn a motion (or `dd`'s line count) into the span
//! an operator acts on, with vim's special cases — a motion that fails
//! aborts the operator, `w` under an operator stops at the end of the
//! line, `cw` acts like `ce`, an exclusive motion ending in column 0
//! backs up to the previous line's end (`:h exclusive`), an inclusive
//! motion never swallows the line break it lands on, and deleting the
//! last lines of a run takes the line break above them instead of
//! leaving a blank line behind.

use ropey::Rope;

use crate::buffer::{Cursor, Document, Segment};
use crate::vim::motions;
use crate::vim::parser::{Motion, MotionClass, Operator};

/// A span of one prose run. `[start, end)` is what the register gets;
/// `del_start..end` is what a delete removes — it reaches back over the
/// line break above when whole lines at the end of the run go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Range {
    pub start: usize,
    pub end: usize,
    pub linewise: bool,
    pub del_start: usize,
}

impl Range {
    pub fn chars(start: usize, end: usize) -> Self {
        Self {
            start,
            end,
            linewise: false,
            del_start: start,
        }
    }
}

/// What an operator's motion resolved to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Span {
    /// The motion failed (vim beeps): the operator does nothing, `c`
    /// included.
    Failed,
    /// The motion worked but covers no text: `c0` at column 0 still
    /// enters insert.
    Empty,
    /// `origin`: where a yank leaves the cursor; `undo`: where undoing
    /// a delete / change puts it back.
    Text {
        seg: usize,
        range: Range,
        origin: usize,
        undo: usize,
    },
}

fn prose_at(doc: &Document, seg: usize) -> Option<&Rope> {
    match doc.segments().get(seg)? {
        Segment::Prose(r) => Some(r),
        _ => None,
    }
}

pub fn line_start(rope: &Rope, off: usize) -> usize {
    rope.line_to_char(rope.char_to_line(off.min(rope.len_chars())))
}

/// Offset of the `\n` closing the line holding `off` (or the rope end).
pub fn line_end(rope: &Rope, off: usize) -> usize {
    let total = rope.len_chars();
    let mut i = off.min(total);
    while i < total && rope.char(i) != '\n' {
        i += 1;
    }
    i
}

pub fn first_non_blank(rope: &Rope, off: usize) -> usize {
    let mut i = line_start(rope, off);
    let end = line_end(rope, off);
    while i < end && matches!(rope.char(i), ' ' | '\t') {
        i += 1;
    }
    i
}

/// Normal mode never rests on a line's end unless the line is empty.
pub fn clamp_off_eol(rope: &Rope, off: usize) -> usize {
    let off = off.min(rope.len_chars());
    if off > line_start(rope, off) && off == line_end(rope, off) {
        off - 1
    } else {
        off
    }
}

/// Lines `first..=last` as a linewise range.
pub fn lines_range(rope: &Rope, first: usize, last: usize) -> Range {
    let total = rope.len_chars();
    let start = rope.line_to_char(first);
    if last + 1 < rope.len_lines() {
        let end = rope.line_to_char(last + 1);
        return Range {
            start,
            end,
            linewise: true,
            del_start: start,
        };
    }
    Range {
        start,
        end: total,
        linewise: true,
        del_start: if first > 0 { start - 1 } else { start },
    }
}

/// `[count]dd` / `yy` / `cc` from the cursor's line. A count with no
/// line below to reach fails, like vim.
pub fn linewise_span(count: usize, doc: &Document) -> Span {
    let Cursor::InProse {
        segment_idx,
        offset,
    } = doc.cursor()
    else {
        return Span::Failed;
    };
    let Some(rope) = prose_at(doc, segment_idx) else {
        return Span::Failed;
    };
    let first = rope.char_to_line(offset.min(rope.len_chars()));
    let last_line = rope.len_lines().saturating_sub(1);
    if count > 1 && first == last_line {
        return Span::Failed;
    }
    let last = (first + count.max(1) - 1).min(last_line);
    let range = lines_range(rope, first, last);
    // Vim's undo of a single `dd` / `cc` comes back no further right than
    // the line's first non-blank; with a count it keeps the column.
    let undo = if count > 1 {
        offset
    } else {
        offset.min(first_non_blank(rope, range.start))
    };
    Span::Text {
        seg: segment_idx,
        range,
        origin: offset,
        undo,
    }
}

/// Resolve `op` + `motion` from the cursor. `target` overrides the
/// motion engine (marks resolve outside it); `None` there means the
/// mark is unset.
pub fn motion_span(
    op: Operator,
    motion: Motion,
    count: usize,
    doc: &mut Document,
    viewport: u16,
    target: Option<Option<Cursor>>,
) -> Span {
    let Cursor::InProse {
        segment_idx: seg,
        offset: src,
    } = doc.cursor()
    else {
        return Span::Failed;
    };
    let Some(rope) = prose_at(doc, seg).cloned() else {
        return Span::Failed;
    };
    let src = src.min(rope.len_chars());
    if motion == Motion::WordForward {
        return word_span(op, &rope, seg, src, count.max(1));
    }
    let dst = match target {
        Some(Some(c)) => c,
        Some(None) => return Span::Failed,
        None => motions::target(motion, doc, count, viewport),
    };
    let Cursor::InProse {
        segment_idx: dst_seg,
        offset: dst,
    } = dst
    else {
        return Span::Failed;
    };
    if dst_seg != seg {
        return Span::Failed;
    }
    let dst = clamp_horizontal(motion, &rope, src, dst.min(rope.len_chars()));
    if motion_failed(motion, doc, &rope, src, dst, count, viewport) {
        return Span::Failed;
    }
    let (lo, hi) = (src.min(dst), src.max(dst));
    let range = match motion.class() {
        MotionClass::Linewise => lines_range(&rope, rope.char_to_line(lo), rope.char_to_line(hi)),
        MotionClass::Inclusive => {
            let on_break = hi >= rope.len_chars() || rope.char(hi) == '\n';
            Range::chars(lo, if on_break { hi } else { hi + 1 })
        }
        MotionClass::Exclusive => exclusive_range(&rope, lo, hi),
    };
    finish(seg, range, lo)
}

fn finish(seg: usize, range: Range, origin: usize) -> Span {
    if range.end <= range.start && !range.linewise {
        return Span::Empty;
    }
    let undo = if range.linewise { origin } else { range.start };
    Span::Text {
        seg,
        range,
        origin,
        undo,
    }
}

/// `h` / `l` under an operator never leave the line; `^` on a blank
/// line stands on its last char.
fn clamp_horizontal(motion: Motion, rope: &Rope, src: usize, dst: usize) -> usize {
    match motion {
        Motion::Right => dst.min(line_end(rope, src)),
        Motion::Left => dst.max(line_start(rope, src)),
        Motion::FirstNonBlank => clamp_off_eol(rope, dst),
        _ => dst,
    }
}

/// Motions that fail when they can't move: vim aborts the operator.
/// `t` / `T` fail exactly when the matching `f` / `F` does. A stuck
/// `w` / `e` is not a failure under an operator (`de` on the last char
/// still deletes it).
fn motion_failed(
    motion: Motion,
    doc: &mut Document,
    rope: &Rope,
    src: usize,
    dst: usize,
    count: usize,
    viewport: u16,
) -> bool {
    match motion {
        Motion::Up | Motion::Down | Motion::HalfPageUp | Motion::HalfPageDown => {
            rope.char_to_line(src) == rope.char_to_line(dst)
        }
        Motion::FindForward(_) | Motion::FindBackward(_) | Motion::WordBackward | Motion::Left => {
            dst == src
        }
        Motion::TillForward(c) | Motion::TillBackward(c) => {
            let find = if matches!(motion, Motion::TillForward(_)) {
                Motion::FindForward(c)
            } else {
                Motion::FindBackward(c)
            };
            motions::target(find, doc, count, viewport) == doc.cursor()
        }
        _ => false,
    }
}

/// `:h exclusive`: an exclusive span ending in column 0 of a later line
/// ends at the previous line's end instead; from inside the indent it
/// becomes linewise.
fn exclusive_range(rope: &Rope, lo: usize, hi: usize) -> Range {
    let multi_line = rope.char_to_line(lo) < rope.char_to_line(hi);
    if !multi_line || hi != line_start(rope, hi) {
        return Range::chars(lo, hi);
    }
    let in_indent = rope
        .slice(line_start(rope, lo)..lo)
        .chars()
        .all(|c| c == ' ' || c == '\t');
    if in_indent {
        let last = rope.char_to_line(hi) - 1;
        return lines_range(rope, rope.char_to_line(lo), last);
    }
    Range::chars(lo, hi - 1)
}

/// vi's rule for a charwise delete (not visual): spanning lines, from
/// inside the indent, up to the end of a line (or only blanks after),
/// it deletes whole lines instead.
pub fn delete_linewise(rope: &Rope, range: Range) -> Range {
    if range.linewise || range.end <= range.start + 1 {
        return range;
    }
    let first = rope.char_to_line(range.start);
    let last = rope.char_to_line(range.end - 1);
    let in_indent = rope
        .slice(line_start(rope, range.start)..range.start)
        .chars()
        .all(|c| c == ' ' || c == '\t');
    let tail_blank = rope
        .slice(range.end..line_end(rope, range.end))
        .chars()
        .all(|c| c == ' ' || c == '\t');
    if first < last && in_indent && tail_blank && rope.char(range.end - 1) != '\n' {
        return lines_range(rope, first, last);
    }
    range
}

fn cls(c: char) -> u8 {
    if c.is_whitespace() {
        0
    } else if c.is_alphanumeric() || c == '_' {
        2
    } else {
        1
    }
}

/// `[count]w` under an operator, and `cw` on a word acting like `ce`.
fn word_span(op: Operator, rope: &Rope, seg: usize, src: usize, count: usize) -> Span {
    let total = rope.len_chars();
    if op == Operator::Change && src < total && cls(rope.char(src)) != 0 {
        let end = change_word_end(rope, src, count);
        return finish(seg, Range::chars(src, end + 1), src);
    }
    let end = op_word_end(rope, src, count);
    finish(seg, exclusive_range(rope, src, end), src)
}

/// Exclusive end of `[count]w` as vim's `fwd_word(…, eol=TRUE)` finds
/// it: the last word stops at its line's end rather than hopping to
/// the next line's first word.
fn op_word_end(rope: &Rope, src: usize, count: usize) -> usize {
    let total = rope.len_chars();
    let mut pos = src;
    for n in (0..count).rev() {
        let last = n == 0;
        if pos >= total {
            return total;
        }
        let c = rope.char(pos);
        pos += 1;
        if c == '\n' {
            if last {
                return pos;
            }
        } else {
            let sclass = cls(c);
            if sclass != 0 {
                while pos < total && rope.char(pos) != '\n' && cls(rope.char(pos)) == sclass {
                    pos += 1;
                }
            }
            if pos >= total || (last && rope.char(pos) == '\n') {
                return pos.min(total);
            }
        }
        while pos < total {
            let c = rope.char(pos);
            if c == '\n' {
                let blank_line = pos == 0 || rope.char(pos - 1) == '\n';
                if blank_line {
                    break;
                }
                if last {
                    return pos;
                }
            } else if !c.is_whitespace() {
                break;
            }
            pos += 1;
        }
    }
    pos.min(total)
}

/// Inclusive end of `[count]cw` from a non-blank: vim's
/// `end_word(…, stop=TRUE)` — on a word's last char the first count
/// changes just that char.
fn change_word_end(rope: &Rope, src: usize, count: usize) -> usize {
    let total = rope.len_chars();
    let mut pos = src;
    let mut stop = true;
    for _ in 0..count {
        let sclass = cls(rope.char(pos));
        if pos + 1 >= total {
            return pos;
        }
        pos += 1;
        let same = rope.char(pos) != '\n' && cls(rope.char(pos)) == sclass && sclass != 0;
        if same {
            while pos < total && rope.char(pos) != '\n' && cls(rope.char(pos)) == sclass {
                pos += 1;
            }
        } else if !stop || sclass == 0 {
            while pos < total && cls(rope.char(pos)) == 0 {
                pos += 1;
            }
            if pos >= total {
                return total - 1;
            }
            let class = cls(rope.char(pos));
            while pos < total && rope.char(pos) != '\n' && cls(rope.char(pos)) == class {
                pos += 1;
            }
        }
        pos -= 1;
        stop = false;
    }
    pos
}

#[cfg(test)]
#[path = "op_range_tests.rs"]
mod tests;
