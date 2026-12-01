use super::*;
use crate::input::vim_flow_test::{cur, keys, lines, run, vim_app};

#[test]
fn ranges() {
    assert_eq!(split_range("%s/a/b"), (Some(ExRange::All), "s/a/b"));
    assert_eq!(split_range("s/a/b"), (None, "s/a/b"));
    assert_eq!(
        split_range("2,$s"),
        (Some(ExRange::Span(Addr::Line(2), Addr::Last)), "s")
    );
    assert_eq!(
        split_range(".,3"),
        (Some(ExRange::Span(Addr::Current, Addr::Line(3))), "")
    );
    assert_eq!(
        split_range("4x"),
        (Some(ExRange::Span(Addr::Line(4), Addr::Line(4))), "x")
    );
    assert_eq!(ExRange::All.lines(1, 5), (0, 4));
    assert_eq!(ExRange::CURRENT.lines(2, 5), (2, 2));
    assert_eq!(
        ExRange::Span(Addr::Line(9), Addr::Line(2)).lines(0, 5),
        (1, 4)
    );
}

#[test]
fn parse_flags_and_delimiters() {
    let s = parse(ExRange::All, "#o#0#gi").unwrap().unwrap();
    assert_eq!((s.pattern.as_str(), s.replacement.as_str()), ("o", "0"));
    assert!(s.global && s.ignore_case);
    let s = parse(ExRange::All, "/a/b/iI").unwrap().unwrap();
    assert!(!s.ignore_case, "I wins when last");
    assert!(
        parse(ExRange::All, "x/a/b").is_none(),
        "a letter is no delimiter"
    );
    assert!(parse(ExRange::All, "").is_none());
    assert!(parse(ExRange::All, "/a").unwrap().is_err());
    assert!(parse(ExRange::All, "//b").unwrap().is_err());
    assert!(parse(ExRange::All, "/a/b/z").unwrap().is_err());
    let s = parse(ExRange::All, r"/a\/b/c\d\").unwrap().unwrap();
    assert_eq!(
        (s.pattern.as_str(), s.replacement.as_str()),
        ("a/b", r"c\d\")
    );
}

#[test]
fn vim_patterns_translate() {
    assert_eq!(translate_pattern(r"\<foo\>"), r"\bfoo\b");
    assert_eq!(translate_pattern(r"\(a\|b\)\+"), "(a|b)+");
    assert_eq!(translate_pattern(r"x\=y\?z\{2}"), "x?y?z{2}");
    assert_eq!(translate_pattern(r"z\{2,\}"), "z{2,}");
    assert_eq!(translate_pattern("(a+b)?|{"), r"\(a\+b\)\?\|\{");
    assert_eq!(translate_pattern(r"\s\d\.\*\\\%"), r"\s\d\.\*\\%");
    assert_eq!(translate_pattern("trail\\"), r"trail\\");
}

fn sub(range: ExRange, pattern: &str, replacement: &str, global: bool) -> Sub {
    Sub {
        range,
        pattern: pattern.into(),
        replacement: replacement.into(),
        global,
        ignore_case: false,
    }
}

#[test]
fn substitute_lines_expands_groups_and_specials() {
    let s = sub(ExRange::All, r"\(o\)", r"[\1&\0]\t\n\&\\", true);
    let re = compile(&s).unwrap();
    let out = substitute_lines(&["foo", "bar", "o"], 0, 2, &re, &s);
    assert_eq!(out.lines[0], "f[ooo]\t\n&\\[ooo]\t\n&\\");
    assert_eq!((out.count, out.hits), (3, Some((0, 2))));
    let first_only = sub(ExRange::All, "o", "0", false);
    let re = compile(&first_only).unwrap();
    assert_eq!(
        substitute_lines(&["foo"], 0, 0, &re, &first_only).lines[0],
        "f0o"
    );
    let bad = sub(ExRange::All, r"\(", "x", false);
    assert!(compile(&bad).is_err());
    let trailing = sub(ExRange::All, "o", "x\\", false);
    let re = compile(&trailing).unwrap();
    assert_eq!(
        substitute_lines(&["o"], 0, 0, &re, &trailing).lines[0],
        "x\\"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn substitute_is_one_undo_step_and_lands_on_the_last_change() {
    let buf = ["  foo", "bar", "  foo foo"];
    let (mut app, _d, _v) = vim_app(&buf, 2, 1).await;
    keys(&mut app, ":%s/foo/x/g<CR>");
    assert_eq!(lines(&app), vec!["  x", "bar", "  x x"]);
    assert_eq!(cur(&app), (3, 2));
    keys(&mut app, "u");
    assert_eq!(lines(&app), buf.map(String::from).to_vec());
    assert_eq!(cur(&app), (1, 0));
    keys(&mut app, "<C-r>");
    assert_eq!(lines(&app)[2], "  x x");
}

#[tokio::test(flavor = "multi_thread")]
async fn substitute_scopes_and_errors() {
    let (l, c) = run(&["a a", "a a", "a"], 2, 2, ":s/a/b/<CR>").await;
    assert_eq!(
        (l, c),
        (vec!["a a".into(), "b a".into(), "a".into()], (2, 0))
    );
    let (l, _) = run(&["a", "a", "a"], 1, 0, ":2,$s/a/b/<CR>").await;
    assert_eq!(l, vec!["a", "b", "b"]);
    let (l, _) = run(&["Ab"], 1, 0, ":s/a/x/i<CR>").await;
    assert_eq!(l, vec!["xb"]);
    let (l, _) = run(&["ab"], 1, 0, ":s/b/\\r/<CR>").await;
    assert_eq!(l, vec!["a", ""], "\\r splits the line");
    let (mut app, _d, _v) = vim_app(&["abc"], 1, 0).await;
    keys(&mut app, ":s/z/y/<CR>");
    let msg = app.status_message.as_ref().map(|m| m.text.clone());
    assert!(msg.unwrap_or_default().contains("E486"));
    keys(&mut app, ":s/\\(/y/<CR>");
    assert_eq!(lines(&app), vec!["abc"]);
}
