use super::*;

fn span(s: &str, pat: &str, init: usize) -> Option<(usize, usize)> {
    find(s.as_bytes(), pat.as_bytes(), init).map(|(a, b, _)| (a, b))
}

#[test]
fn literals_classes_and_anchors() {
    assert_eq!(span("hello", "ll", 0), Some((2, 4)));
    assert_eq!(span("hello", "ll", 3), None);
    assert_eq!(span("a1 b2", "%a%d", 1), Some((3, 5)));
    assert_eq!(span("a1", "%A", 0), Some((1, 2)));
    assert_eq!(span("ab", "^b", 0), None);
    assert_eq!(span("ab", "b$", 0), Some((1, 2)));
    assert_eq!(
        span("a$b", "$b", 0),
        Some((1, 3)),
        "a `$` mid-pattern is literal"
    );
    assert_eq!(span("x.y", "%.", 0), Some((1, 2)));
    assert_eq!(span("", "", 0), Some((0, 0)));
}

#[test]
fn quantifiers() {
    assert_eq!(span("aaab", "a*", 0), Some((0, 3)));
    assert_eq!(span("aaab", "a-b", 0), Some((0, 4)));
    assert_eq!(span("b", "a+", 0), None);
    assert_eq!(span("aab", "a+b", 0), Some((0, 3)));
    assert_eq!(span("ab", "a?b", 0), Some((0, 2)));
    assert_eq!(span("b", "a?b", 0), Some((0, 1)));
    assert_eq!(span("xay", "x%a?y", 0), Some((0, 3)));
}

#[test]
fn sets_ranges_and_negation() {
    assert_eq!(span("x-1", "[%d]", 0), Some((2, 3)));
    assert_eq!(span("abc", "[b-c]+", 0), Some((1, 3)));
    assert_eq!(span("<a>", "[^<>]", 0), Some((1, 2)));
    assert_eq!(span("a]b", "[]]", 0), Some((1, 2)));
    assert_eq!(span("a-b", "[a%-]+", 0), Some((0, 2)));
    assert_eq!(span("x_.y", "[%w_%.]+", 1), Some((1, 4)));
}

#[test]
fn balance_frontier_and_captures() {
    assert_eq!(span("x (a (b)) y", "%b()", 0), Some((2, 9)));
    assert_eq!(span("x (a", "%b()", 0), None);
    assert_eq!(
        span("foo.bar(1)", "%f[%w_%.][%w_%.]+%b()", 0),
        Some((0, 10))
    );
    assert_eq!(span("ab cd", "%f[%w]%w+", 1), Some((3, 5)));
    let caps = captures(b"(ab)", b"^.().*().$").unwrap();
    assert_eq!(caps, vec![Capture::Position(1), Capture::Position(3)]);
    let caps = captures(b"<b>x</b>", b"<(%w-)%f[^<%w][^<>]->.-</%1>").unwrap();
    assert_eq!(caps, vec![Capture::Text(1, 2)]);
    assert_eq!(span("<b>x</i>", "<(%w-)>.-</%1>", 0), None);
    assert_eq!(captures(b"abc", b"b"), Some(vec![Capture::Text(1, 2)]));
    assert_eq!(span("aa", "(a)%0", 0), None, "%0 is no capture");
    assert_eq!(span("aa", "()a%1", 0), None, "a position is no text");
}

#[test]
fn escape_quotes_the_magic_chars() {
    assert_eq!(escape("a.b(c)%"), "a%.b%(c%)%%");
    assert_eq!(escape("é*"), "é%*");
}
