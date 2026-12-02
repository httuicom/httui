use super::*;
use crate::vim::parser::Motion as M;

fn doc_at(text: &str, offset: usize) -> Document {
    let mut d = Document::from_markdown(text).unwrap();
    d.set_cursor(Cursor::InProse {
        segment_idx: 0,
        offset,
    });
    d
}

fn span(op: Operator, motion: Motion, count: usize, text: &str, offset: usize) -> Span {
    let mut d = doc_at(text, offset);
    motion_span(op, motion, count, &mut d, 10, None)
}

fn range_of(s: Span) -> Range {
    match s {
        Span::Text { range, .. } => range,
        other => panic!("no range: {other:?}"),
    }
}

#[test]
fn line_helpers() {
    let r = Rope::from_str("ab\n  cd\n");
    assert_eq!((line_start(&r, 4), line_end(&r, 4)), (3, 7));
    assert_eq!(first_non_blank(&r, 3), 5);
    assert_eq!(clamp_off_eol(&r, 2), 1);
    assert_eq!(clamp_off_eol(&r, 8), 8, "an empty line keeps column 0");
    assert_eq!(clamp_off_eol(&r, 1), 1);
}

#[test]
fn lines_range_reaches_back_over_the_break_for_the_last_lines() {
    let r = Rope::from_str("a\nb\nc");
    assert_eq!(
        lines_range(&r, 0, 0),
        Range {
            start: 0,
            end: 2,
            linewise: true,
            del_start: 0,
            lines: Some((0, 0)),
        }
    );
    let last = lines_range(&r, 1, 2);
    assert_eq!((last.start, last.end, last.del_start), (2, 5, 1));
    let only = lines_range(&Rope::from_str("x"), 0, 0);
    assert_eq!(only.del_start, 0);
}

#[test]
fn linewise_span_counts_and_fails_like_vim() {
    let d = doc_at("a\nb\nc\n", 2);
    assert_eq!(
        linewise_span(2, &d),
        linewise_span(5, &d),
        "count clamps to the end"
    );
    let d = doc_at("a\nb\nc\n", 4);
    assert_eq!(
        linewise_span(2, &d),
        Span::Failed,
        "nothing below the last line"
    );
    assert!(matches!(linewise_span(1, &d), Span::Text { .. }));
    let mut b = Document::from_markdown("```http alias=a\nGET /x\n```\n").unwrap();
    b.set_cursor(Cursor::InBlock {
        segment_idx: 1,
        offset: 0,
    });
    assert_eq!(linewise_span(1, &b), Span::Failed);
}

#[test]
fn failed_motions_abort() {
    assert_eq!(
        span(Operator::Delete, M::FindForward('z'), 1, "abc\n", 0),
        Span::Failed
    );
    assert_eq!(
        span(Operator::Delete, M::TillForward('z'), 1, "abc\n", 0),
        Span::Failed
    );
    assert_eq!(
        span(Operator::Delete, M::TillBackward('z'), 1, "abc\n", 2),
        Span::Failed
    );
    assert_eq!(span(Operator::Delete, M::Up, 1, "a\nb\n", 0), Span::Failed);
    assert_eq!(
        span(Operator::Delete, M::Down, 1, "a\nb\n", 2),
        Span::Failed
    );
    assert_eq!(
        span(Operator::Change, M::Left, 1, "a\nb\n", 2),
        Span::Failed
    );
    assert_eq!(
        span(Operator::Delete, M::WordBackward, 1, "ab\n", 0),
        Span::Failed
    );
    // `tx` with `x` right next to the cursor succeeds and covers the cursor's char.
    let r = range_of(span(Operator::Delete, M::TillForward('x'), 1, "ax\n", 0));
    assert_eq!((r.start, r.end), (0, 1));
    // `e` stuck at the buffer end still covers the char.
    let r = range_of(span(Operator::Delete, M::WordEnd, 1, "ab\n", 1));
    assert_eq!((r.start, r.end), (1, 2));
}

#[test]
fn targets_outside_the_run_or_unset_fail() {
    let mut d = doc_at("a\n", 0);
    assert_eq!(
        motion_span(Operator::Delete, M::Right, 1, &mut d, 10, Some(None)),
        Span::Failed
    );
    let other = Some(Some(Cursor::InProse {
        segment_idx: 9,
        offset: 0,
    }));
    assert_eq!(
        motion_span(Operator::Delete, M::Right, 1, &mut d, 10, other),
        Span::Failed
    );
    let block = Some(Some(Cursor::InBlock {
        segment_idx: 0,
        offset: 0,
    }));
    assert_eq!(
        motion_span(Operator::Delete, M::Right, 1, &mut d, 10, block),
        Span::Failed
    );
    let mut b = Document::from_markdown("```http alias=a\nGET /x\n```\n").unwrap();
    b.set_cursor(Cursor::InBlock {
        segment_idx: 1,
        offset: 0,
    });
    assert_eq!(
        motion_span(Operator::Delete, M::Right, 1, &mut b, 10, None),
        Span::Failed
    );
}

#[test]
fn inclusive_motions_stop_short_of_the_line_break() {
    let r = range_of(span(Operator::Delete, M::LineEnd, 1, "ab\ncd\n", 0));
    assert_eq!((r.start, r.end), (0, 2));
    assert_eq!(
        span(Operator::Delete, M::LineEnd, 1, "\ncd\n", 0),
        Span::Empty
    );
    let r = range_of(span(Operator::Delete, M::FindBackward('a'), 1, "abc\n", 2));
    assert_eq!((r.start, r.end), (0, 2), "F is exclusive");
}

#[test]
fn horizontal_motions_stay_on_the_line() {
    assert_eq!(span(Operator::Delete, M::Right, 1, "\nb\n", 0), Span::Empty);
    let r = range_of(span(Operator::Delete, M::FirstNonBlank, 1, "   \nb\n", 0));
    assert_eq!(
        (r.start, r.end),
        (0, 2),
        "^ on a blank line stands on its last char"
    );
    let r = range_of(span(Operator::Delete, M::Right, 3, "ab\ncd\n", 0));
    assert_eq!((r.start, r.end), (0, 2));
}

#[test]
fn exclusive_spans_ending_in_column_zero() {
    // From mid-line: ends at the previous line's end.
    let r = range_of(span(Operator::Delete, M::WordBackward, 1, "ab cd\nef\n", 6));
    assert_eq!((r.start, r.end, r.linewise), (3, 5, false));
    // From inside the indent: linewise.
    let rope = Rope::from_str("  ab\ncd\n");
    let r = exclusive_range(&rope, 1, 5);
    assert_eq!((r.start, r.end, r.linewise), (0, 5, true));
}

#[test]
fn w_under_an_operator() {
    let w = |text: &str, off: usize, count: usize| {
        let r = range_of(span(Operator::Delete, M::WordForward, count, text, off));
        (r.start, r.end, r.linewise)
    };
    assert_eq!(
        w("ab cd\nef\n", 3, 1),
        (3, 5, false),
        "last word stops at EOL"
    );
    assert_eq!(w("ab   \nef\n", 0, 1), (0, 5, false), "trailing blanks too");
    assert_eq!(
        w("ab cd\nef gh\n", 0, 3),
        (0, 9, false),
        "a count crosses lines"
    );
    assert_eq!(
        w("ab\n\nef\n", 0, 2),
        (0, 4, true),
        "an empty line stops the skip"
    );
    assert_eq!(
        w("\nab\n", 0, 1),
        (0, 1, true),
        "dw on an empty line is linewise"
    );
    assert_eq!(w("ab cd", 3, 2), (3, 5, false), "buffer end");
    assert_eq!(w("a.b", 0, 1), (0, 1, false), "classes split words");
    assert_eq!(
        span(Operator::Delete, M::WordForward, 1, "ab\n\n", 3),
        Span::Empty
    );
}

#[test]
fn cw_changes_like_ce() {
    let cw = |text: &str, off: usize, count: usize| {
        let r = range_of(span(Operator::Change, M::WordForward, count, text, off));
        (r.start, r.end)
    };
    assert_eq!(cw("hello world\n", 0, 1), (0, 5));
    assert_eq!(cw("hello world\n", 4, 1), (4, 5), "last char of a word");
    assert_eq!(cw("hello world foo\n", 0, 2), (0, 11));
    assert_eq!(cw("ab  ", 1, 2), (1, 4), "runs out of words");
    assert_eq!(cw("ab", 1, 1), (1, 2));
    let r = range_of(span(Operator::Change, M::WordForward, 1, "a  b\n", 1));
    assert_eq!((r.start, r.end), (1, 3), "on a blank, cw is dw");
}

#[test]
fn vi_linewise_delete_rule() {
    let r = Rope::from_str("   \na\nb");
    let lines = delete_linewise(&r, Range::chars(0, 5));
    assert_eq!((lines.start, lines.end, lines.linewise), (0, 6, true));
    let mid = Range::chars(1, 3);
    assert_eq!(delete_linewise(&r, mid), mid, "one line stays charwise");
    let r = Rope::from_str("x a\nb c");
    let keep = Range::chars(2, 5);
    assert_eq!(delete_linewise(&r, keep), keep, "not from the indent");
    let r = Rope::from_str("a\nb c");
    let keep = Range::chars(0, 3);
    assert_eq!(delete_linewise(&r, keep), keep, "text follows on the line");
    let line = lines_range(&r, 0, 0);
    assert_eq!(delete_linewise(&r, line), line);
}
