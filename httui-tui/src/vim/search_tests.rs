use super::*;
use crate::buffer::{Cursor, Document};

fn flat(text: &str) -> Flat {
    Flat::from_text(text)
}

#[test]
fn offsets_parse() {
    assert_eq!(Offset::parse(""), Offset::None);
    assert_eq!(Offset::parse("e"), Offset::End(0));
    assert_eq!(Offset::parse("e-1"), Offset::End(-1));
    assert_eq!(Offset::parse("s+2"), Offset::Start(2));
    assert_eq!(Offset::parse("b"), Offset::Start(0));
    assert_eq!(Offset::parse("+"), Offset::Line(1));
    assert_eq!(Offset::parse("-2"), Offset::Line(-2));
    assert_eq!(Offset::parse("3"), Offset::Line(3));
    assert_eq!(Offset::parse("x"), Offset::None);
}

#[test]
fn queries_split_at_the_unescaped_delimiter() {
    assert_eq!(split_query("foo/e", '/'), ("foo".into(), Offset::End(0)));
    assert_eq!(split_query("a\\/b", '/'), ("a\\/b".into(), Offset::None));
    assert_eq!(split_query("x?+1", '?'), ("x".into(), Offset::Line(1)));
    assert_eq!(split_query("x/1", '?'), ("x/1".into(), Offset::None));
}

#[test]
fn smartcase_ignores_escaped_atoms() {
    assert!(!is_case_sensitive("hello"));
    assert!(is_case_sensitive("Hello"));
    assert!(!is_case_sensitive("\\S\\W"));
    assert!(!is_case_sensitive("123"));
}

#[test]
fn vim_atoms_translate() {
    assert_eq!(translate("\\<foo\\>").0, "\\bfoo\\b");
    assert_eq!(translate("\\(a\\|b\\)\\+").0, "(a|b)+");
    assert_eq!(translate("a\\=b\\?").0, "a?b?");
    assert_eq!(translate("x\\{2,3}").0, "x{2,3}");
    assert_eq!(translate("x\\{-}").0, "x*?");
    assert_eq!(translate("x\\{-1,}").0, "x{1,}?");
    assert_eq!(translate("a+b(c)|{").0, "a\\+b\\(c\\)\\|\\{");
    assert_eq!(translate("^a.*$").0, "^a.*$");
    assert_eq!(translate("a^b$c").0, "a\\^b\\$c");
    assert_eq!(translate("*a").0, "\\*a");
    assert_eq!(
        translate("\\s\\d\\w\\a\\l\\u\\x\\h").0.matches('[').count(),
        8
    );
    assert_eq!(translate("\\.\\/\\n\\t").0, "\\./\\n\\t");
    assert_eq!(translate("\\cA"), ("A".into(), Some(false)));
    assert_eq!(translate("\\Ca").1, Some(true));
    assert_eq!(translate("x\\{2").0, "x\\{2");
}

#[test]
fn collections_translate() {
    assert_eq!(translate("[a-z]d").0, "[a-z]d");
    assert_eq!(translate("[^ab]").0, "[^ab]");
    assert_eq!(translate("[]x]").0, "[\\]x]");
    assert_eq!(translate("[[:alpha:]]").0, "[[:alpha:]]");
    assert_eq!(translate("[a\\]&~]").0, "[a\\]\\&\\~]");
    assert_eq!(translate("[ab").0, "\\[ab");
}

#[test]
fn compile_applies_smartcase_and_falls_back_to_literal() {
    let re = compile("hello").unwrap();
    assert!(re.is_match("HeLLo"));
    assert!(!compile("Hello").unwrap().is_match("hello"));
    assert!(compile("\\chello").is_some());
    assert!(compile("").is_none());
    assert!(compile("a\\{3,1}").unwrap().is_match("a\\{3,1}"));
    assert!(compile("hello").is_some(), "cached");
}

#[test]
fn highlight_ranges_are_chars() {
    assert_eq!(
        find_matches_in_line("foo bar foo", "foo", true),
        vec![(0, 3), (8, 11)]
    );
    assert_eq!(
        find_matches_in_line("Foo FOO", "foo", false),
        vec![(0, 3), (4, 7)]
    );
    assert_eq!(find_matches_in_line("é foo", "foo", true), vec![(2, 5)]);
    assert!(find_matches_in_line("abc", "", true).is_empty());
    assert!(find_matches_in_line("abc", "^", true).is_empty());
}

#[test]
fn find_from_wraps_in_both_directions() {
    let f = flat("ab ab\nab");
    assert_eq!(find_from(&f, 0, "ab", true, Offset::None), Some(3));
    assert_eq!(find_from(&f, 3, "ab", true, Offset::None), Some(6));
    assert_eq!(find_from(&f, 6, "ab", true, Offset::None), Some(0));
    assert_eq!(find_from(&f, 3, "ab", false, Offset::None), Some(0));
    assert_eq!(find_from(&f, 0, "ab", false, Offset::None), Some(6));
    assert_eq!(find_from(&f, 0, "zz", true, Offset::None), None);
}

#[test]
fn offsets_move_the_landing() {
    let f = flat("one two\n  three");
    assert_eq!(find_from(&f, 0, "two", true, Offset::End(0)), Some(6));
    assert_eq!(find_from(&f, 6, "t", true, Offset::End(0)), Some(10));
    assert_eq!(find_from(&f, 0, "two", true, Offset::Start(1)), Some(5));
    assert_eq!(find_from(&f, 0, "two", true, Offset::Line(1)), Some(10));
    assert_eq!(find_from(&f, 0, "two", true, Offset::End(-1)), Some(5));
}

#[test]
fn match_around_prefers_the_match_under_the_cursor() {
    let f = flat("foo bar foo");
    assert_eq!(match_around(&f, 1, "foo", true), Some((0, 3)));
    assert_eq!(match_around(&f, 4, "foo", true), Some((8, 11)));
    assert_eq!(match_around(&f, 4, "foo", false), Some((0, 3)));
    assert_eq!(match_around(&f, 0, "zz", true), None);
}

fn search(doc: &Document, pattern: &str, forward: bool) -> Option<Cursor> {
    let pos = Flat::pos_of(doc)?;
    let f = Flat::new(doc);
    let target = find_from(&f, pos, pattern, forward, Offset::None)?;
    Some(Flat::cursor(doc, f.clamp(target)))
}

#[test]
fn search_crosses_into_blocks() {
    let mut d = Document::from_markdown("intro a\n\n```http\nGET /a\n```\n\nafter\n").unwrap();
    let hit = search(&d, "GET", true).unwrap();
    assert!(matches!(hit, Cursor::InBlock { .. }));
    d.set_cursor(hit);
    assert!(matches!(
        search(&d, "after", true),
        Some(Cursor::InProse { .. })
    ));
    assert_eq!(search(&d, "nope", true), None);
    d.set_cursor(Cursor::InBlockResult {
        segment_idx: 0,
        row: 0,
    });
    assert_eq!(search(&d, "a", true), None);
}
