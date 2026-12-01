//! Counted inserts, autoindent, vim's undo cursor and the normal-mode
//! motion rules, driven through the scope walker and checked against
//! Neovim.

use crate::config::EditorMode;
use crate::input::vim_flow_test::{cur, keys, lines, run, vim_app};

const W: &[&str] = &["hello world foo", "  indented line here", "", "last line."];

#[tokio::test(flavor = "multi_thread")]
async fn a_count_repeats_the_inserted_text() {
    let (l, c) = run(W, 1, 0, "3iZ<Esc>").await;
    assert_eq!((l[0].as_str(), c), ("ZZZhello world foo", (1, 2)));
    let (l, _) = run(W, 1, 0, "3AZ<Esc>").await;
    assert_eq!(l[0], "hello world fooZZZ");
    let (l, c) = run(W, 1, 0, "3oZ<Esc>").await;
    assert_eq!(&l[1..4], ["Z", "Z", "Z"]);
    assert_eq!(c, (4, 0));
    let (l, _) = run(W, 1, 0, "3iZ<Esc>.").await;
    assert_eq!(l[0], "ZZZZZZhello world foo", "dot keeps the count");
    let (l, _) = run(W, 1, 0, "iZ<Esc>3.").await;
    assert_eq!(l[0], "ZZZZhello world foo", "a dot count replaces it");
}

#[tokio::test(flavor = "multi_thread")]
async fn o_and_cc_keep_the_indent_but_drop_it_when_unused() {
    let (l, c) = run(W, 2, 5, "oZ<Esc>").await;
    assert_eq!((l[2].as_str(), c), ("  Z", (3, 2)));
    let (l, _) = run(W, 2, 5, "OZ<Esc>").await;
    assert_eq!(l[1], "  Z");
    let (l, _) = run(W, 2, 5, "o<Esc>").await;
    assert_eq!(l[2], "", "an unused indent goes away");
    let (l, _) = run(W, 2, 5, "cc<Esc>").await;
    assert_eq!(l[1], "");
    let (l, _) = run(W, 2, 5, "SZ<Esc>").await;
    assert_eq!(l[1], "  Z");
}

#[tokio::test(flavor = "multi_thread")]
async fn undo_and_redo_place_the_cursor_like_vim() {
    let (mut app, _d, _v) = vim_app(&["  hello world", "  second line", "third"], 1, 6).await;
    keys(&mut app, "dGu");
    assert_eq!(cur(&app), (1, 6), "a linewise motion keeps its column");
    keys(&mut app, "ddjdduu");
    assert_eq!(cur(&app), (1, 2));
    keys(&mut app, "xu<C-r>");
    assert_eq!(cur(&app), (1, 2));
    keys(&mut app, "uu");
    assert_eq!(lines(&app)[0], "  hello world");
}

#[tokio::test(flavor = "multi_thread")]
async fn standard_undo_keeps_its_own_cursor() {
    let (mut app, _d, _v) = vim_app(&["abc"], 1, 1).await;
    keys(&mut app, "x");
    app.config.editor.mode = EditorMode::Standard;
    crate::input::apply::vim_edit::undo(&mut app, false);
    assert_eq!(lines(&app)[0], "abc");
    crate::input::apply::vim_edit::undo(&mut app, false);
    assert!(app.status_message.is_some(), "nothing left to undo");
    crate::input::apply::vim_edit::undo(&mut app, true);
    crate::input::apply::vim_edit::undo(&mut app, true);
    assert_eq!(lines(&app)[0], "ac");
}

#[tokio::test(flavor = "multi_thread")]
async fn dollar_keeps_aiming_at_line_ends() {
    let (_, c) = run(&["abcdef", "ab", "abcd"], 1, 0, "$j").await;
    assert_eq!(c, (2, 1));
    let (_, c) = run(&["abcdef", "ab", "abcd"], 1, 0, "$jj").await;
    assert_eq!(c, (3, 3));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stuck_vertical_motion_fails() {
    let (mut app, _d, _v) = vim_app(&["a", "b"], 2, 0).await;
    keys(&mut app, "j");
    assert!(app.vim.failed);
    keys(&mut app, "k");
    assert!(!app.vim.failed);
}

#[tokio::test(flavor = "multi_thread")]
async fn goto_line_lands_on_the_first_non_blank_and_is_a_jump() {
    let (_, c) = run(W, 1, 5, ":2<CR>").await;
    assert_eq!(c, (2, 2));
    let (_, c) = run(W, 1, 5, ":$<CR>''").await;
    assert_eq!(c, (1, 0));
}
