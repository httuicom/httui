use super::*;

fn parts(text: &str, line: usize, col: usize, id: char, count: usize) -> Option<(String, String)> {
    let rope = Rope::from_str(text);
    let f = find(&rope, line, col, &InputSpec::builtin(id), count)?;
    let slice = |(s, e): (usize, usize)| rope.slice(s..e.min(rope.len_chars())).to_string();
    Some((slice(f.left), slice(f.right)))
}

#[test]
fn open_brackets_take_inner_whitespace_and_close_ones_do_not() {
    let p = |id| parts("a ( b ) c", 0, 4, id, 1);
    assert_eq!(p('('), Some(("( ".into(), " )".into())));
    assert_eq!(p(')'), Some(("(".into(), ")".into())));
    assert_eq!(p('b'), Some(("(".into(), ")".into())));
    assert_eq!(parts("( )", 0, 0, '(', 1), Some(("( ".into(), ")".into())));
}

#[test]
fn cover_beats_next_and_counts_go_outwards() {
    assert_eq!(
        parts("(x) ab (y)", 0, 5, ')', 1),
        Some(("(".into(), ")".into()))
    );
    let text = "(a(b(c)b)a)";
    let outer = |n| find(&Rope::from_str(text), 0, 5, &InputSpec::builtin(')'), n);
    assert_eq!(outer(1).map(|f| f.left.0), Some(4));
    assert_eq!(outer(2).map(|f| f.left.0), Some(2));
    assert_eq!(outer(3).map(|f| f.left.0), Some(0));
    assert_eq!(outer(4), None);
    assert_eq!(
        parts("x (ab) y", 0, 7, ')', 1),
        None,
        "only before the cursor"
    );
}

#[test]
fn default_chars_tags_functions_and_quotes() {
    assert_eq!(
        parts("\"a\" x \"b\"", 0, 4, '"', 1),
        Some(("\"".into(), "\"".into()))
    );
    let f = find(
        &Rope::from_str("\"a\" x \"b\""),
        0,
        4,
        &InputSpec::builtin('"'),
        1,
    );
    assert_eq!(
        f.map(|f| (f.left.0, f.right.0)),
        Some((2, 6)),
        "mini's narrow pairs"
    );
    assert_eq!(
        parts("<a><b>x</b></a>", 0, 6, 't', 1),
        Some(("<b>".into(), "</b>".into()))
    );
    assert_eq!(
        parts("foo.bar(1) x", 0, 2, 'f', 1),
        Some(("foo.bar(".into(), ")".into()))
    );
    assert_eq!(
        parts("a 'b' \"c\"", 0, 0, 'q', 1),
        Some(("'".into(), "'".into()))
    );
    assert_eq!(parts("a*b*c", 0, 2, '*', 1), Some(("*".into(), "*".into())));
}

#[test]
fn the_search_reaches_twenty_lines_around() {
    let mut lines: Vec<String> = vec!["(".into()];
    lines.extend((1..=19).map(|i| i.to_string()));
    lines.push("x".into());
    lines.push(")".into());
    let text = lines.join("\n");
    assert!(parts(&text, 20, 0, '(', 1).is_some());
    lines.insert(1, "0".into());
    assert!(parts(&lines.join("\n"), 21, 0, '(', 1).is_none());
    assert_eq!(
        parts("foo(\n  a\n)", 1, 2, '(', 1),
        Some(("(\n  ".into(), "\n)".into()))
    );
}

#[test]
fn custom_pairs_escape_their_parts() {
    let rope = Rope::from_str("x <<a>> y");
    let f = find(&rope, 0, 4, &InputSpec::custom("<<", ">>"), 1).unwrap();
    assert_eq!((f.left, f.right), ((2, 4), (5, 7)));
    assert!(narrowest("a().-()b"));
    assert!(!narrowest("%.-x"));
    assert!(!narrowest("%b()"));
}
