//! `p` / `P`. Linewise registers paste on whole lines and leave the
//! cursor on the first non-blank of the first pasted line; charwise ones
//! paste inline and leave it on the last pasted char (the first one
//! when the text spans lines) — like vim.

use ropey::Rope;

use crate::buffer::{Cursor, Document, Segment};
use crate::vim::op_range::first_non_blank;
use crate::vim::parser::PastePos;
use crate::vim::register::Register;

/// Insert `reg` at / after the cursor according to `pos`, `count` times.
pub fn paste(pos: PastePos, count: usize, doc: &mut Document, reg: &Register) {
    if reg.is_empty() {
        return;
    }
    let body = reg.text.repeat(count.max(1));
    match doc.cursor() {
        Cursor::InProse {
            segment_idx,
            offset,
        } => {
            if !matches!(doc.segments().get(segment_idx), Some(Segment::Prose(_))) {
                return;
            }
            if reg.linewise {
                paste_linewise(pos, segment_idx, offset, &body, doc);
            } else {
                paste_charwise(pos, segment_idx, offset, &body, doc);
            }
        }
        Cursor::InBlock {
            segment_idx,
            offset,
        } => paste_into_block(pos, reg.linewise, segment_idx, offset, &body, doc),
        Cursor::InBlockResult { .. } => {}
    }
}

/// Where a linewise paste goes in `rope`, the text to insert there and
/// the offset its first line ends up at. Below the last line there is
/// no line break to insert after, so the break moves in front of the
/// body instead of trailing it.
fn linewise_insert(
    rope: &Rope,
    offset: usize,
    pos: PastePos,
    body: &str,
) -> (usize, String, usize) {
    let total = rope.len_chars();
    let line = rope.char_to_line(offset.min(total));
    match pos {
        PastePos::Before => {
            let at = rope.line_to_char(line);
            (at, body.to_string(), at)
        }
        PastePos::After if line + 1 < rope.len_lines() => {
            let at = rope.line_to_char(line + 1);
            (at, body.to_string(), at)
        }
        PastePos::After => {
            let lines = body.strip_suffix('\n').unwrap_or(body);
            (total, format!("\n{lines}"), total + 1)
        }
    }
}

fn paste_linewise(pos: PastePos, seg_idx: usize, offset: usize, body: &str, doc: &mut Document) {
    let Some(Segment::Prose(rope)) = doc.segments().get(seg_idx) else {
        return;
    };
    let (insert_at, text, first_line) = linewise_insert(rope, offset, pos, body);
    doc.insert_text_in_segment(seg_idx, insert_at, &text);
    let Some(Segment::Prose(rope)) = doc.segments().get(seg_idx) else {
        return;
    };
    let landing = first_non_blank(rope, first_line);
    doc.set_cursor(Cursor::InProse {
        segment_idx: seg_idx,
        offset: landing,
    });
}

fn paste_charwise(pos: PastePos, seg_idx: usize, offset: usize, body: &str, doc: &mut Document) {
    let Some(Segment::Prose(rope)) = doc.segments().get(seg_idx) else {
        return;
    };
    let total = rope.len_chars();
    let on_newline_or_end = offset >= total || rope.char(offset) == '\n';
    // `p` on an empty line has no char to step past: it pastes in place.
    let insert_at = match pos {
        PastePos::After if !on_newline_or_end => offset + 1,
        _ => offset.min(total),
    };
    let n = doc.insert_text_in_segment(seg_idx, insert_at, body);
    if n > 0 {
        let offset = if body.contains('\n') {
            insert_at
        } else {
            insert_at + n - 1
        };
        doc.set_cursor(Cursor::InProse {
            segment_idx: seg_idx,
            offset,
        });
    }
}

fn paste_into_block(
    pos: PastePos,
    linewise: bool,
    segment_idx: usize,
    offset: usize,
    body: &str,
    doc: &mut Document,
) {
    let landing = {
        let Some(b) = doc.block_at_mut(segment_idx) else {
            return;
        };
        let total = b.raw.len_chars();
        let off = offset.min(total);
        // Linewise pastes land on a fresh line so they never split the
        // fence header or a body line mid-token.
        let (insert_at, text, first_line) = if linewise {
            linewise_insert(&b.raw, off, pos, body)
        } else {
            let at = match pos {
                PastePos::Before => off,
                PastePos::After => (off + 1).min(total),
            };
            (at, body.to_string(), at)
        };
        b.raw.insert(insert_at, &text);
        b.reparse_from_raw();
        let len = b.raw.len_chars();
        let landing = if linewise {
            first_non_blank(&b.raw, first_line)
        } else {
            insert_at + text.chars().count().saturating_sub(1)
        };
        landing.min(len.saturating_sub(1))
    };
    doc.set_cursor(Cursor::InBlock {
        segment_idx,
        offset: landing,
    });
    doc.mark_dirty();
}
