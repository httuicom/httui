use super::*;
use crate::vim::op_range::lines_range;

fn apply(rope: &Rope, plan: &Plan) -> String {
    let mut r = rope.clone();
    for (s, e, text) in &plan.splices {
        r.remove(*s..*e);
        r.insert(*s, text);
    }
    r.to_string()
}

#[test]
fn charwise_add_wraps_the_marks() {
    let rope = Rope::from_str("hello world");
    let m = Marks::of_range(&rope, Range::chars(6, 11));
    let plan = add(&rope, &m, "(", ")");
    assert_eq!(apply(&rope, &plan), "hello (world)");
    assert_eq!(plan.cursor, 7);
}

#[test]
fn an_empty_range_ends_before_it_starts() {
    let rope = Rope::from_str("abc\nhello");
    let at_start = Marks::of_range(&rope, Range::chars(0, 0));
    assert_eq!(
        apply(&rope, &add(&rope, &at_start, "(", ")")),
        "(a)bc\nhello"
    );
    let next_line = Marks::empty(&rope, 4, true);
    assert_eq!(next_line.last, (0, 2));
    assert_eq!(
        apply(&rope, &add(&rope, &next_line, "(", ")")),
        "abc)\n(hello"
    );
    let after_blank = Marks::empty(&Rope::from_str("\nx"), 1, true);
    assert_eq!(after_blank.last, (0, 0));
}

#[test]
fn linewise_add_skips_the_indent_and_trailing_blanks() {
    let rope = Rope::from_str("  hello world  \nnext");
    let m = Marks::of_range(&rope, lines_range(&rope, 0, 0));
    let plan = add(&rope, &m, "(", ")");
    assert_eq!(apply(&rope, &plan), "  (hello world)  \nnext");
    assert_eq!(plan.cursor, 3);
    let blank = Rope::from_str("   ");
    let m = Marks::of_range(&blank, lines_range(&blank, 0, 0));
    assert_eq!(apply(&blank, &add(&blank, &m, "(", ")")), ")  ( ");
    let trailing = Rope::from_str("a\n");
    let m = Marks::of_range(&trailing, lines_range(&trailing, 0, 1));
    assert_eq!(apply(&trailing, &add(&trailing, &m, "(", ")")), "(a\n)");
}

#[test]
fn visual_marks_clamp_the_end_to_the_line() {
    let rope = Rope::from_str("ab\n\ncd");
    let m = Marks::visual(&rope, 2, 0, false);
    assert_eq!(apply(&rope, &add(&rope, &m, "[", "]")), "[ab]\n\ncd");
    let empty = Marks::visual(&rope, 3, 3, true);
    assert_eq!(apply(&rope, &add(&rope, &empty, "(", ")")), "ab\n()\ncd");
}

#[test]
fn delete_and_replace_rewrite_both_parts() {
    let rope = Rope::from_str("a ( b ) c");
    let found = Found {
        left: (2, 4),
        right: (5, 7),
    };
    let plan = delete(&rope, &found);
    assert_eq!((apply(&rope, &plan), plan.cursor), ("a b c".into(), 2));
    let plan = replace(&rope, &found, "[", "]");
    assert_eq!((apply(&rope, &plan), plan.cursor), ("a [b] c".into(), 3));
    let past_end = Found {
        left: (0, 1),
        right: (2, 3),
    };
    let plan = delete(&Rope::from_str("ab"), &past_end);
    assert_eq!(plan.splices.len(), 1, "a part past the rope is left alone");
}
