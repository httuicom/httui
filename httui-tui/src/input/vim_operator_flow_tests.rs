//! Vim operators and registers through the scope walker, each case
//! checked against Neovim (`nvim --clean`, `set sol`).

use crate::input::apply::operator::registers::os;
use crate::input::vim_flow_test::{cur, keys, lines, run, vim_app};
use crate::vim::mode::Mode;

const W: &[&str] = &["hello world foo", "  indented line here", "", "last line."];

fn owned(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn p_after_a_yank_then_a_delete_pastes_the_delete() {
    let (l, c) = run(&["hello world", "second line"], 1, 3, "yiwjddp").await;
    assert_eq!(l, owned(&["hello world", "second line"]));
    assert_eq!(c, (2, 0));
}

#[tokio::test(flavor = "multi_thread")]
async fn named_numbered_small_and_black_hole_registers() {
    let (l, _) = run(&["a", "b"], 1, 0, "\"ayyj\"ap").await;
    assert_eq!(l, owned(&["a", "b", "a"]));
    let (l, _) = run(&["a", "b"], 1, 0, "\"ayy\"Ayyj\"ap").await;
    assert_eq!(l, owned(&["a", "b", "a", "a"]));
    let (l, _) = run(&["a", "b", "c"], 1, 0, "yyjdd\"0p").await;
    assert_eq!(l, owned(&["a", "c", "a"]));
    let (l, _) = run(&["a", "b", "c"], 1, 0, "dddd\"2p").await;
    assert_eq!(l, owned(&["c", "a"]));
    let (l, _) = run(&["abc"], 1, 0, "xl\"-p").await;
    assert_eq!(l, owned(&["bca"]));
    let (mut app, _d, _v) = vim_app(&["a", "b"], 1, 0).await;
    keys(&mut app, "yyj\"_ddp");
    assert_eq!(lines(&app), owned(&["a", "a"]), "black hole keeps the yank");
}

#[tokio::test(flavor = "multi_thread")]
async fn yanks_reach_the_clipboard_deletes_do_not() {
    let (mut app, _d, _v) = vim_app(&["one two", "three"], 1, 0).await;
    keys(&mut app, "dd");
    assert_eq!(os::get(), None);
    keys(&mut app, "yiw");
    assert_eq!(os::get().as_deref(), Some("three"));
    keys(&mut app, "\"+yy");
    assert_eq!(os::get().as_deref(), Some("three\n"));
    os::set("outside").unwrap();
    keys(&mut app, "\"+P");
    assert_eq!(lines(&app), owned(&["outsidethree"]));
    os::set("copied").unwrap();
    keys(&mut app, "$p");
    assert_eq!(lines(&app), owned(&["outsidethreecopied"]));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_motion_aborts_the_operator() {
    for (buf, line, col, text) in [
        (W, 1, 14, "dfz"),
        (W, 1, 3, "dtz"),
        (W, 1, 0, "dk"),
        (W, 4, 2, "dj"),
        (W, 1, 0, "db"),
        (W, 4, 0, "2dd"),
    ] {
        let (l, _) = run(buf, line, col, text).await;
        assert_eq!(l, owned(W), "{text}");
    }
    let (mut app, _d, _v) = vim_app(W, 1, 0).await;
    keys(&mut app, "cfz");
    assert_eq!(app.vim.mode, Mode::Normal, "a failed c stays in normal");
    keys(&mut app, ".");
    assert_eq!(lines(&app), owned(W), "nothing to repeat");
}

#[tokio::test(flavor = "multi_thread")]
async fn w_under_an_operator_stops_at_the_line_end() {
    let (l, c) = run(W, 1, 12, "dw").await;
    assert_eq!(
        (l[0].as_str(), l[1].as_str(), c),
        ("hello world ", "  indented line here", (1, 11))
    );
    let (l, _) = run(W, 1, 12, "yw$p").await;
    assert_eq!(l[0], "hello world foofoo");
    let (l, c) = run(W, 2, 0, "db").await;
    assert_eq!(
        (l[0].as_str(), l[1].as_str(), c),
        ("hello world ", "  indented line here", (1, 11))
    );
    let (l, _) = run(&["", "x"], 1, 0, "dw").await;
    assert_eq!(l, owned(&["x"]), "dw on an empty line takes the line");
    let (l, _) = run(&["   ", "a", "b"], 1, 0, "de").await;
    assert_eq!(l, owned(&["b"]), "vi's linewise delete");
}

#[tokio::test(flavor = "multi_thread")]
async fn deleting_a_runs_last_line_leaves_no_blank_line() {
    let (l, c) = run(W, 4, 3, "dd").await;
    assert_eq!((l, c), (owned(&W[..3]), (3, 0)));
    let (l, c) = run(W, 3, 0, "Vjd").await;
    assert_eq!((l, c), (owned(&W[..2]), (2, 2)));
    let (l, c) = run(W, 4, 0, "yyp").await;
    assert_eq!(l.len(), 5);
    assert_eq!((l[4].as_str(), c), ("last line.", (5, 0)));
    let (l, c) = run(&["a", "b"], 1, 0, "ddp").await;
    assert_eq!((l, c), (owned(&["b", "a"]), (2, 0)));
}

#[tokio::test(flavor = "multi_thread")]
async fn cw_acts_like_ce_and_backward_finds_are_exclusive() {
    let (l, _) = run(W, 1, 0, "cwXY<Esc>").await;
    assert_eq!(l[0], "XY world foo");
    let (l, _) = run(W, 1, 4, "cwZ<Esc>").await;
    assert_eq!(
        l[0], "hellZ world foo",
        "on a word's last char cw changes it alone"
    );
    let (l, _) = run(W, 1, 5, "cwZ<Esc>").await;
    assert_eq!(l[0], "helloZworld foo", "on a blank cw is dw");
    let (l, _) = run(W, 1, 10, "dFo").await;
    assert_eq!(l[0], "hello wd foo");
    let (l, _) = run(W, 1, 10, "dTo").await;
    assert_eq!(l[0], "hello wod foo");
}

#[tokio::test(flavor = "multi_thread")]
async fn change_on_an_empty_range_still_inserts() {
    let (mut app, _d, _v) = vim_app(W, 3, 0).await;
    keys(&mut app, "ciw");
    assert_eq!(app.vim.mode, Mode::Insert);
    keys(&mut app, "Z<Esc>");
    assert_eq!(lines(&app)[2], "Z");
    let (l, _) = run(W, 1, 0, "c0X<Esc>").await;
    assert_eq!(l[0], "Xhello world foo");
}

#[tokio::test(flavor = "multi_thread")]
async fn dollar_stands_on_the_last_char_and_never_joins_lines() {
    let (l, c) = run(W, 1, 0, "$x").await;
    assert_eq!((l[0].as_str(), c), ("hello world fo", (1, 13)));
    let (l, c) = run(W, 1, 6, "D").await;
    assert_eq!(
        (l[0].as_str(), l[1].as_str(), c),
        ("hello ", "  indented line here", (1, 5))
    );
    let (l, _) = run(W, 3, 0, "D").await;
    assert_eq!(l, owned(W), "D on an empty line");
    let (l, _) = run(W, 1, 6, "y$P").await;
    assert_eq!(l[0], "hello world fooworld foo");
    let (l, _) = run(W, 1, 6, "CZ<Esc>").await;
    assert_eq!(l[0], "hello Z");
}

#[tokio::test(flavor = "multi_thread")]
async fn normal_mode_never_rests_past_the_last_char() {
    let (_, c) = run(W, 1, 14, "x").await;
    assert_eq!(c, (1, 13));
    let (_, c) = run(W, 1, 14, "l").await;
    assert_eq!(c, (1, 14));
    let (l, c) = run(&["ab"], 1, 1, "xp").await;
    assert_eq!((l, c), (owned(&["ab"]), (1, 1)));
    let (_, c) = run(&["   ", "x"], 1, 0, "^").await;
    assert_eq!(c, (1, 2));
}

#[tokio::test(flavor = "multi_thread")]
async fn cursor_lands_like_vim_after_dd_paste_and_yank() {
    let (_, c) = run(W, 1, 7, "dd").await;
    assert_eq!(c, (1, 2), "dd: first non-blank");
    let (_, c) = run(W, 1, 7, "jyyP").await;
    assert_eq!(c, (2, 2), "linewise P: first non-blank");
    let (l, c) = run(W, 1, 8, "yiwP").await;
    assert_eq!((l[0].as_str(), c), ("hello worldworld foo", (1, 10)));
    let (_, c) = run(W, 1, 8, "yb").await;
    assert_eq!(c, (1, 6), "yank moves to the range start");
    let (l, c) = run(W, 2, 9, "ccZ<Esc>").await;
    assert_eq!((l[1].as_str(), c), ("  Z", (2, 2)), "cc keeps the indent");
}

#[tokio::test(flavor = "multi_thread")]
async fn counts_on_dot_and_word_objects() {
    let (l, _) = run(&["abcdef"], 1, 0, "x2.").await;
    assert_eq!(l, owned(&["def"]), "the count replaces x's");
    let (l, _) = run(&["abcdefg"], 1, 0, "3x.").await;
    assert_eq!(l, owned(&["g"]));
    let (l, _) = run(W, 1, 0, "2diw").await;
    assert_eq!(l[0], "world foo");
    let (l, _) = run(W, 1, 0, "d2aw").await;
    assert_eq!(l[0], "foo");
    let (l, _) = run(&["a b", "end"], 2, 0, "2diw").await;
    assert_eq!(
        l,
        owned(&["a b", "end"]),
        "no second object before the buffer end"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn undo_puts_the_cursor_where_the_change_started() {
    let (mut app, _d, _v) = vim_app(W, 1, 7).await;
    keys(&mut app, "ddu");
    assert_eq!(cur(&app), (1, 0));
    keys(&mut app, "AZ<Esc>u");
    assert_eq!(cur(&app), (1, 14));
    keys(&mut app, "ciwQ<Esc>u");
    assert_eq!(cur(&app), (1, 12));
    keys(&mut app, "<C-r>");
    assert_eq!(lines(&app)[0], "hello world Q");
}
