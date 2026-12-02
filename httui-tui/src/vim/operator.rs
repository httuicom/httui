//! Operator engine — `d` / `c` / `y` plus their linewise shortcuts
//! (`dd`, `cc`, `yy`), the visual and text-object forms, and the paste
//! pair (`p`, `P`, in [`crate::vim::op_paste`]).
//!
//! Ranges come from [`crate::vim::op_range`], which owns vim's motion
//! special cases. The engine fills a scratch register with the text an
//! operator covers; the caller decides which named / numbered register
//! it lands in. Cross-segment ranges are refused (no-op) — operating
//! across blocks would require synthesizing a new buffer topology.

use crate::buffer::{Cursor, Document, Segment};
use crate::vim::op_range::{self, clamp_off_eol, first_non_blank, Range, Span};
use crate::vim::parser::{Motion, Operator, TextObject};
use crate::vim::register::Register;
use crate::vim::textobject;

pub use crate::vim::op_paste::paste;

/// Result of applying an operator.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct OpOutcome {
    /// `c…` ran: the dispatcher switches to insert mode.
    pub enter_insert: bool,
    /// The motion failed: nothing changed and `.` must not record it.
    pub failed: bool,
    /// Leading whitespace of the first line a linewise change emptied,
    /// so autoindent can restore it.
    pub indent: String,
    /// Start of the changed text: where undoing it puts the cursor.
    pub undo_cursor: Option<Cursor>,
}

impl OpOutcome {
    fn failed() -> Self {
        Self {
            failed: true,
            ..Self::default()
        }
    }
}

/// Apply an operator paired with a motion: `dw`, `c$`, `yh`, …
#[cfg(test)]
pub fn apply_motion(
    op: Operator,
    motion: Motion,
    count: usize,
    doc: &mut Document,
    reg: &mut Register,
    viewport: u16,
) -> OpOutcome {
    apply_motion_to(op, motion, count, doc, reg, viewport, None)
}

/// [`apply_motion`] with the motion's target resolved by the caller
/// (`Some(None)` = it has none, e.g. an unset mark).
pub fn apply_motion_to(
    op: Operator,
    motion: Motion,
    count: usize,
    doc: &mut Document,
    reg: &mut Register,
    viewport: u16,
    target: Option<Option<Cursor>>,
) -> OpOutcome {
    let span = op_range::motion_span(op, motion, count, doc, viewport, target);
    apply_span(op, span, true, doc, reg)
}

/// Apply a linewise shortcut: `dd`, `cc`, `yy`. `count` ≥ 1.
pub fn apply_linewise(
    op: Operator,
    count: usize,
    doc: &mut Document,
    reg: &mut Register,
) -> OpOutcome {
    let span = op_range::linewise_span(count, doc);
    apply_span(op, span, false, doc, reg)
}

/// Apply an operator to the current visual selection (`d`/`c`/`y`/`x`
/// from charwise or linewise visual). Both endpoints must live in the
/// same prose segment — cross-segment selections are refused.
pub fn apply_visual(
    op: Operator,
    anchor: Cursor,
    cursor: Cursor,
    linewise: bool,
    doc: &mut Document,
    reg: &mut Register,
) -> OpOutcome {
    let (
        Cursor::InProse {
            segment_idx: a_seg,
            offset: a_off,
        },
        Cursor::InProse {
            segment_idx: c_seg,
            offset: c_off,
        },
    ) = (anchor, cursor)
    else {
        return OpOutcome::default();
    };
    if a_seg != c_seg {
        return OpOutcome::default();
    }
    let rope = match doc.segments().get(a_seg) {
        Some(Segment::Prose(r)) => r,
        _ => return OpOutcome::default(),
    };
    let total = rope.len_chars();
    let (lo, hi) = (a_off.min(c_off).min(total), a_off.max(c_off).min(total));
    let range = if linewise {
        op_range::lines_range(rope, rope.char_to_line(lo), rope.char_to_line(hi))
    } else {
        // Charwise visual is inclusive at both ends.
        Range::chars(lo, (hi + 1).min(total))
    };
    let span = Span::Text {
        seg: a_seg,
        range,
        origin: lo,
        undo: range.start,
    };
    apply_span(op, span, false, doc, reg)
}

/// Apply an operator to a text object: `diw`, `ca"`, `yi(`, … A count
/// on `iw` / `aw` takes that many objects in a row (`2diw`, `d2aw`).
pub fn apply_text_object(
    op: Operator,
    textobj: TextObject,
    count: usize,
    doc: &mut Document,
    reg: &mut Register,
) -> OpOutcome {
    let span = text_object_span(textobj, count, doc);
    apply_span(op, span, true, doc, reg)
}

/// What a text object covers from the cursor, as the operators see it.
pub(crate) fn text_object_span(textobj: TextObject, count: usize, doc: &mut Document) -> Span {
    let Some((seg, start, end)) = counted_range(textobj, count, doc) else {
        if matches!(textobj, TextObject::Word { .. }) && on_empty_line(doc) {
            return Span::Empty;
        }
        return Span::Failed;
    };
    let range = match doc.segments().get(seg) {
        Some(Segment::Prose(rope)) if textobject::is_linewise(textobj) && end > start => {
            op_range::lines_range(rope, rope.char_to_line(start), rope.char_to_line(end - 1))
        }
        _ => Range::chars(start, end),
    };
    if end <= start {
        Span::Empty
    } else {
        Span::Text {
            seg,
            range,
            origin: start,
            undo: start,
        }
    }
}

fn counted_range(
    textobj: TextObject,
    count: usize,
    doc: &mut Document,
) -> Option<(usize, usize, usize)> {
    // Sentences and paragraphs count themselves; words repeat here.
    let own = matches!(
        textobj,
        TextObject::Sentence { .. } | TextObject::Paragraph { .. }
    );
    let first = if own { count } else { 1 };
    let (seg, start, mut end) = textobject::compute_range_n(textobj, doc, first)?;
    let repeats = matches!(
        textobj,
        TextObject::Word { .. } | TextObject::BigWord { .. }
    );
    if count <= 1 || !repeats {
        return Some((seg, start, end));
    }
    // Each further object starts where the last one ended; running out
    // of objects on the line fails the whole count, as vim does at the
    // end of the buffer (crossing lines is not supported).
    let saved = doc.cursor();
    let mut found = true;
    for _ in 1..count {
        let at_break = match doc.segments().get(seg) {
            Some(Segment::Prose(r)) => end >= r.len_chars() || r.char(end) == '\n',
            _ => true,
        };
        doc.set_cursor(Cursor::InProse {
            segment_idx: seg,
            offset: end,
        });
        match textobject::compute_range(textobj, doc) {
            Some((s, _, next)) if !at_break && s == seg && next > end => end = next,
            _ => {
                found = false;
                break;
            }
        }
    }
    doc.set_cursor(saved);
    found.then_some((seg, start, end))
}

fn on_empty_line(doc: &Document) -> bool {
    let Cursor::InProse {
        segment_idx,
        offset,
    } = doc.cursor()
    else {
        return false;
    };
    match doc.segments().get(segment_idx) {
        Some(Segment::Prose(r)) => op_range::line_start(r, offset) == op_range::line_end(r, offset),
        _ => false,
    }
}

/// `vi_lines`: the delete may turn linewise (vi's rule; never visual).
fn apply_span(
    op: Operator,
    span: Span,
    vi_lines: bool,
    doc: &mut Document,
    reg: &mut Register,
) -> OpOutcome {
    match span {
        Span::Failed => OpOutcome::failed(),
        Span::Empty => OpOutcome {
            enter_insert: op == Operator::Change,
            ..OpOutcome::default()
        },
        Span::Text {
            seg,
            range,
            origin,
            undo,
        } => apply_range(op, seg, range, (origin, undo), vi_lines, doc, reg),
    }
}

/// Run `op` over `range` of prose run `seg`. `origin` is where a yank
/// leaves the cursor, `undo` where undoing a delete / change does.
fn apply_range(
    op: Operator,
    seg: usize,
    range: Range,
    (origin, undo): (usize, usize),
    vi_lines: bool,
    doc: &mut Document,
    reg: &mut Register,
) -> OpOutcome {
    let range = match doc.segments().get(seg) {
        Some(Segment::Prose(r)) if vi_lines && op == Operator::Delete => {
            op_range::delete_linewise(r, range)
        }
        _ => range,
    };
    let mut text = doc.text_in_segment_range(seg, range.start, range.end);
    if range.linewise && !text.ends_with('\n') {
        text.push('\n');
    }
    *reg = Register::new(text, range.linewise);
    let rope = match doc.segments().get(seg) {
        Some(Segment::Prose(r)) => r.clone(),
        _ => return OpOutcome::default(),
    };
    let start_cursor = Cursor::InProse {
        segment_idx: seg,
        offset: undo,
    };
    let place = |doc: &mut Document, offset: usize| {
        doc.set_cursor(Cursor::InProse {
            segment_idx: seg,
            offset,
        });
    };
    match op {
        Operator::Yank => {
            place(doc, clamp_off_eol(&rope, origin));
            OpOutcome::default()
        }
        Operator::Change => {
            let mut end = range.end;
            let mut indent = String::new();
            if range.linewise {
                if end > range.start && rope.char(end - 1) == '\n' {
                    end -= 1;
                }
                indent = rope
                    .slice(range.start..end)
                    .chars()
                    .take_while(|c| matches!(c, ' ' | '\t'))
                    .collect();
            }
            doc.delete_range_in_segment(seg, range.start, end);
            place(doc, range.start);
            OpOutcome {
                enter_insert: true,
                indent,
                undo_cursor: Some(start_cursor),
                ..OpOutcome::default()
            }
        }
        Operator::Delete => {
            doc.delete_range_in_segment(seg, range.del_start, range.end);
            let after = match doc.segments().get(seg) {
                Some(Segment::Prose(r)) => r.clone(),
                _ => return OpOutcome::default(),
            };
            if range.linewise {
                let emptied = after.len_chars() == 0;
                if emptied {
                    doc.drop_emptied_prose(seg);
                }
                // The run's last lines went: the next line moves up into
                // their place, wherever it lives.
                let below = (emptied || range.del_start < range.start)
                    .then(|| doc.first_line_after(seg))
                    .flatten();
                match below {
                    Some(Cursor::InProse {
                        segment_idx,
                        offset,
                    }) => {
                        let fnb = match doc.segments().get(segment_idx) {
                            Some(Segment::Prose(r)) => first_non_blank(r, offset),
                            _ => offset,
                        };
                        doc.set_cursor(Cursor::InProse {
                            segment_idx,
                            offset: fnb,
                        });
                    }
                    Some(block) => doc.set_cursor(block),
                    None => place(doc, first_non_blank(&after, range.del_start)),
                }
            } else {
                place(doc, clamp_off_eol(&after, range.del_start));
            }
            OpOutcome {
                undo_cursor: Some(start_cursor),
                ..OpOutcome::default()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::Document;
    use crate::vim::parser::PastePos;
    use crate::vim::register::Register;

    fn doc(md: &str) -> Document {
        Document::from_markdown(md).unwrap()
    }

    fn cursor_offset(d: &Document) -> usize {
        match d.cursor() {
            Cursor::InProse { offset, .. } => offset,
            _ => panic!("not in prose"),
        }
    }

    fn prose(d: &Document, idx: usize) -> String {
        match d.segments().get(idx) {
            Some(Segment::Prose(r)) => r.to_string(),
            _ => panic!("not prose"),
        }
    }

    // NOTE: a prose rope holds its lines joined by `\n`; the source's final
    // newline is kept on the document, not in the rope. So a source
    // `"hello\n"` produces a prose rope of `"hello"`. Expected strings below
    // reflect that.

    #[test]
    fn visual_charwise_yank_captures_inclusive_range() {
        // "hello world" → anchor at h (0), cursor at o of "hello" (4). Yank.
        let mut d = doc("hello world\n");
        let mut r = Register::empty();
        let anchor = Cursor::InProse {
            segment_idx: 0,
            offset: 0,
        };
        let cursor = Cursor::InProse {
            segment_idx: 0,
            offset: 4,
        };
        d.set_cursor(cursor);
        let out = apply_visual(Operator::Yank, anchor, cursor, false, &mut d, &mut r);
        assert!(!out.enter_insert);
        assert_eq!(r.text, "hello"); // inclusive both ends
        assert!(!r.linewise);
        // Yank doesn't mutate the buffer.
        assert_eq!(prose(&d, 0), "hello world");
    }

    #[test]
    fn visual_charwise_delete_removes_inclusive_range() {
        let mut d = doc("hello world\n");
        let mut r = Register::empty();
        let anchor = Cursor::InProse {
            segment_idx: 0,
            offset: 0,
        };
        let cursor = Cursor::InProse {
            segment_idx: 0,
            offset: 4,
        };
        d.set_cursor(cursor);
        apply_visual(Operator::Delete, anchor, cursor, false, &mut d, &mut r);
        assert_eq!(prose(&d, 0), " world");
        assert_eq!(cursor_offset(&d), 0);
    }

    #[test]
    fn visual_linewise_yank_captures_full_lines() {
        let mut d = doc("alpha\nbeta\ngamma\n");
        let mut r = Register::empty();
        // Anchor on line 0 (offset 2 within "alpha"), cursor on line 1.
        let anchor = Cursor::InProse {
            segment_idx: 0,
            offset: 2,
        };
        let cursor = Cursor::InProse {
            segment_idx: 0,
            offset: 8,
        }; // mid "beta"
        d.set_cursor(cursor);
        apply_visual(Operator::Yank, anchor, cursor, true, &mut d, &mut r);
        // Whole lines selected, register normalized with trailing newline.
        assert_eq!(r.text, "alpha\nbeta\n");
        assert!(r.linewise);
        // Buffer untouched on yank.
        assert_eq!(prose(&d, 0), "alpha\nbeta\ngamma");
    }

    #[test]
    fn dw_deletes_word_and_trailing_space() {
        let mut d = doc("hello world\n");
        let mut r = Register::empty();
        let out = apply_motion(Operator::Delete, Motion::WordForward, 1, &mut d, &mut r, 10);
        assert!(!out.enter_insert);
        assert_eq!(prose(&d, 0), "world");
        assert_eq!(r.text, "hello ");
        assert!(!r.linewise);
    }

    #[test]
    fn d_dollar_deletes_to_end_of_line_inclusive() {
        let mut d = doc("hello world\n");
        let mut r = Register::empty();
        apply_motion(Operator::Delete, Motion::LineEnd, 1, &mut d, &mut r, 10);
        assert_eq!(prose(&d, 0), "");
        assert_eq!(r.text, "hello world");
    }

    #[test]
    fn d0_deletes_back_to_line_start() {
        let mut d = doc("hello world\n");
        d.set_cursor(Cursor::InProse {
            segment_idx: 0,
            offset: 6,
        });
        let mut r = Register::empty();
        apply_motion(Operator::Delete, Motion::LineStart, 1, &mut d, &mut r, 10);
        assert_eq!(prose(&d, 0), "world");
        assert_eq!(cursor_offset(&d), 0);
    }

    #[test]
    fn dh_dl_delete_one_char() {
        let mut d = doc("abc\n");
        d.set_cursor(Cursor::InProse {
            segment_idx: 0,
            offset: 1,
        });
        let mut r = Register::empty();
        apply_motion(Operator::Delete, Motion::Right, 1, &mut d, &mut r, 10);
        assert_eq!(prose(&d, 0), "ac");

        let mut r2 = Register::empty();
        apply_motion(Operator::Delete, Motion::Left, 1, &mut d, &mut r2, 10);
        assert_eq!(prose(&d, 0), "c");
    }

    #[test]
    fn de_inclusive_to_word_end() {
        let mut d = doc("hello world\n");
        let mut r = Register::empty();
        apply_motion(Operator::Delete, Motion::WordEnd, 1, &mut d, &mut r, 10);
        assert_eq!(prose(&d, 0), " world");
        assert_eq!(r.text, "hello");
    }

    #[test]
    fn dd_deletes_whole_line_and_register_is_linewise() {
        let mut d = doc("aa\nbb\ncc\n");
        let mut r = Register::empty();
        apply_linewise(Operator::Delete, 1, &mut d, &mut r);
        assert_eq!(prose(&d, 0), "bb\ncc");
        assert_eq!(r.text, "aa\n");
        assert!(r.linewise);
    }

    #[test]
    fn count_dd_deletes_multiple_lines() {
        let mut d = doc("aa\nbb\ncc\ndd\n");
        let mut r = Register::empty();
        apply_linewise(Operator::Delete, 2, &mut d, &mut r);
        assert_eq!(prose(&d, 0), "cc\ndd");
        assert_eq!(r.text, "aa\nbb\n");
    }

    #[test]
    fn yw_yanks_without_modifying() {
        let mut d = doc("hello world\n");
        let mut r = Register::empty();
        apply_motion(Operator::Yank, Motion::WordForward, 1, &mut d, &mut r, 10);
        assert_eq!(prose(&d, 0), "hello world");
        assert_eq!(r.text, "hello ");
    }

    #[test]
    fn yy_yanks_line_linewise() {
        let mut d = doc("aa\nbb\n");
        let mut r = Register::empty();
        apply_linewise(Operator::Yank, 1, &mut d, &mut r);
        assert_eq!(prose(&d, 0), "aa\nbb");
        assert_eq!(r.text, "aa\n");
        assert!(r.linewise);
    }

    #[test]
    fn cw_changes_to_the_word_end_and_signals_insert() {
        let mut d = doc("hello world\n");
        let mut r = Register::empty();
        let out = apply_motion(Operator::Change, Motion::WordForward, 1, &mut d, &mut r, 10);
        assert!(out.enter_insert);
        assert_eq!(prose(&d, 0), " world");
        assert_eq!(r.text, "hello");
    }

    #[test]
    fn cc_keeps_newline_for_in_place_edit() {
        let mut d = doc("hello\nworld\n");
        let mut r = Register::empty();
        let out = apply_linewise(Operator::Change, 1, &mut d, &mut r);
        assert!(out.enter_insert);
        // Line content gone, newline preserved.
        assert_eq!(prose(&d, 0), "\nworld");
        // Register holds the full linewise content (including newline).
        assert_eq!(r.text, "hello\n");
        assert!(r.linewise);
    }

    #[test]
    fn p_charwise_inserts_after_cursor() {
        let mut d = doc("ac\n");
        let r = Register::new("b", false);
        // cursor on 'a' (offset 0)
        paste(PastePos::After, 1, &mut d, &r);
        assert_eq!(prose(&d, 0), "abc");
        assert_eq!(cursor_offset(&d), 1);
    }

    #[test]
    fn capital_p_charwise_inserts_at_cursor() {
        let mut d = doc("bc\n");
        let r = Register::new("a", false);
        paste(PastePos::Before, 1, &mut d, &r);
        assert_eq!(prose(&d, 0), "abc");
        assert_eq!(cursor_offset(&d), 0);
    }

    #[test]
    fn p_linewise_inserts_below() {
        let mut d = doc("aa\nbb\n");
        let mut r = Register::empty();
        r.set_linewise("xx\n".into());
        // cursor on line 0
        paste(PastePos::After, 1, &mut d, &r);
        assert_eq!(prose(&d, 0), "aa\nxx\nbb");
    }

    #[test]
    fn capital_p_linewise_inserts_above() {
        let mut d = doc("aa\nbb\n");
        let mut r = Register::empty();
        r.set_linewise("xx\n".into());
        paste(PastePos::Before, 1, &mut d, &r);
        assert_eq!(prose(&d, 0), "xx\naa\nbb");
    }

    #[test]
    fn p_linewise_inside_block_stays_inside_raw() {
        // Regression: vim `p` linewise inside an executable block used
        // to leak the pasted line past the closing fence ("blank line
        // after the block"). It must land on a fresh line inside
        // block.raw, never beyond it.
        let md = "lead\n\n```http alias=req\nGET https://x\n```\n\ntail\n";
        let mut d = Document::from_markdown(md).unwrap();
        let block_idx = d
            .segments()
            .iter()
            .position(|s| matches!(s, crate::buffer::Segment::Block(_)))
            .expect("fixture has a block");
        let raw = match d.segments().get(block_idx) {
            Some(crate::buffer::Segment::Block(b)) => b.raw.to_string(),
            _ => unreachable!(),
        };
        // Mid-body cursor (just after "GET ").
        let off = raw.find("GET ").map(|i| i + 4).unwrap();
        d.set_cursor(Cursor::InBlock {
            segment_idx: block_idx,
            offset: off,
        });

        let mut r = Register::empty();
        r.set_linewise("INJECTED\n".into());
        paste(PastePos::After, 1, &mut d, &r);

        let raw_after = match d.segments().get(block_idx) {
            Some(crate::buffer::Segment::Block(b)) => b.raw.to_string(),
            _ => unreachable!(),
        };
        // Pasted line lands on its own line inside the raw, AFTER the
        // body line — and the closing fence stays put.
        assert!(
            raw_after.contains("GET https://x\nINJECTED\n```"),
            "raw must absorb the line and keep the closer: {raw_after:?}"
        );
        // No spillover into the next prose segment.
        let next_prose = match d.segments().get(block_idx + 1) {
            Some(crate::buffer::Segment::Prose(r)) => r.to_string(),
            _ => String::new(),
        };
        assert!(
            !next_prose.contains("INJECTED"),
            "pasted line must not leak past the block: {next_prose:?}"
        );
    }

    #[test]
    fn capital_p_linewise_inside_block_inserts_above_current_line() {
        let md = "```http alias=req\nGET https://x\n```\n";
        let mut d = Document::from_markdown(md).unwrap();
        let block_idx = d
            .segments()
            .iter()
            .position(|s| matches!(s, crate::buffer::Segment::Block(_)))
            .expect("fixture has a block");
        let raw = match d.segments().get(block_idx) {
            Some(crate::buffer::Segment::Block(b)) => b.raw.to_string(),
            _ => unreachable!(),
        };
        let off = raw.find("GET").unwrap();
        d.set_cursor(Cursor::InBlock {
            segment_idx: block_idx,
            offset: off,
        });

        let mut r = Register::empty();
        r.set_linewise("PRELUDE\n".into());
        paste(PastePos::Before, 1, &mut d, &r);

        let raw_after = match d.segments().get(block_idx) {
            Some(crate::buffer::Segment::Block(b)) => b.raw.to_string(),
            _ => unreachable!(),
        };
        assert!(
            raw_after.contains("```http alias=req\nPRELUDE\nGET https://x\n"),
            "P linewise lands above the GET line: {raw_after:?}"
        );
    }

    #[test]
    fn paste_with_count_repeats() {
        let mut d = doc("ac\n");
        let r = Register::new("b", false);
        paste(PastePos::After, 3, &mut d, &r);
        assert_eq!(prose(&d, 0), "abbbc");
    }

    #[test]
    fn dw_then_p_round_trips_text() {
        let mut d = doc("hello world\n");
        let mut r = Register::empty();
        apply_motion(Operator::Delete, Motion::WordForward, 1, &mut d, &mut r, 10);
        // doc: "world", register: "hello "
        // cursor at 0; charwise paste before puts "hello " at start.
        paste(PastePos::Before, 1, &mut d, &r);
        assert_eq!(prose(&d, 0), "hello world");
    }

    // ── text objects ──

    #[test]
    fn diw_deletes_inner_word() {
        let mut d = doc("hello world\n");
        d.set_cursor(Cursor::InProse {
            segment_idx: 0,
            offset: 2,
        });
        let mut r = Register::empty();
        apply_text_object(
            Operator::Delete,
            TextObject::Word { around: false },
            1,
            &mut d,
            &mut r,
        );
        assert_eq!(prose(&d, 0), " world");
        assert_eq!(r.text, "hello");
    }

    #[test]
    fn daw_deletes_word_with_trailing_space() {
        let mut d = doc("hello world\n");
        d.set_cursor(Cursor::InProse {
            segment_idx: 0,
            offset: 2,
        });
        let mut r = Register::empty();
        apply_text_object(
            Operator::Delete,
            TextObject::Word { around: true },
            1,
            &mut d,
            &mut r,
        );
        assert_eq!(prose(&d, 0), "world");
        assert_eq!(r.text, "hello ");
    }

    #[test]
    fn ciquote_changes_inner_string() {
        let mut d = doc("say \"hello\" loud\n");
        d.set_cursor(Cursor::InProse {
            segment_idx: 0,
            offset: 6,
        });
        let mut r = Register::empty();
        let out = apply_text_object(
            Operator::Change,
            TextObject::Quote {
                delim: '"',
                around: false,
            },
            1,
            &mut d,
            &mut r,
        );
        assert!(out.enter_insert);
        assert_eq!(prose(&d, 0), "say \"\" loud");
    }

    #[test]
    fn yi_paren_yanks_inner_pair() {
        let mut d = doc("call(arg)\n");
        d.set_cursor(Cursor::InProse {
            segment_idx: 0,
            offset: 5,
        });
        let mut r = Register::empty();
        apply_text_object(
            Operator::Yank,
            TextObject::Pair {
                open: '(',
                close: ')',
                around: false,
            },
            1,
            &mut d,
            &mut r,
        );
        // Doc unchanged; register has "arg".
        assert_eq!(prose(&d, 0), "call(arg)");
        assert_eq!(r.text, "arg");
    }

    #[test]
    fn da_paren_deletes_around_pair() {
        let mut d = doc("call(arg)\n");
        d.set_cursor(Cursor::InProse {
            segment_idx: 0,
            offset: 5,
        });
        let mut r = Register::empty();
        apply_text_object(
            Operator::Delete,
            TextObject::Pair {
                open: '(',
                close: ')',
                around: true,
            },
            1,
            &mut d,
            &mut r,
        );
        assert_eq!(prose(&d, 0), "call");
        assert_eq!(r.text, "(arg)");
    }
}
