//! Marks, macros and insert-mode `Ctrl-R`, driven through the scope
//! walker and checked against Neovim.

use crate::input::vim_flow_test::{cur, keys, lines, run, vim_app};
use crate::vim::mode::Mode;

const W: &[&str] = &["hello world foo", "  indented line here", "", "last line."];

#[tokio::test(flavor = "multi_thread")]
async fn marks_jump_by_line_or_exactly_and_back() {
    let (_, c) = run(W, 2, 9, "majjj'a").await;
    assert_eq!(c, (2, 2), "' lands on the first non-blank");
    let (_, c) = run(W, 2, 9, "majjj`a").await;
    assert_eq!(c, (2, 9), "` lands on the spot");
    let (_, c) = run(W, 1, 3, "maG''").await;
    assert_eq!(c, (1, 0), "'' returns to the line the jump left");
    let (_, c) = run(W, 1, 3, "G``").await;
    assert_eq!(c, (1, 3), "`` returns to the spot");
    let (mut app, _d, _v) = vim_app(W, 1, 0).await;
    keys(&mut app, "'z");
    assert_eq!(cur(&app), (1, 0), "an unset mark goes nowhere");
    keys(&mut app, "m!");
    assert!(app.vim.failed);
}

#[tokio::test(flavor = "multi_thread")]
async fn marks_take_operators() {
    let (l, _) = run(W, 1, 0, "majd'a").await;
    assert_eq!(l, vec!["", "last line."]);
    let (l, _) = run(W, 1, 6, "majd`a").await;
    assert_eq!(l[0], "hello nted line here");
    let (l, _) = run(W, 1, 0, "d'z").await;
    assert_eq!(l.len(), 4, "an unset mark fails the operator");
}

#[tokio::test(flavor = "multi_thread")]
async fn marks_follow_inserted_and_deleted_lines() {
    let (_, c) = run(W, 4, 2, "maggOnew<Esc>'a").await;
    assert_eq!(c, (5, 0), "a line above moves the mark down");
    let (_, c) = run(W, 4, 2, "maggdd`a").await;
    assert_eq!(c, (3, 2));
    let (mut app, _d, _v) = vim_app(W, 2, 0).await;
    keys(&mut app, "maddgg'a");
    assert_eq!(cur(&app), (1, 0), "a deleted line takes its mark");
}

#[tokio::test(flavor = "multi_thread")]
async fn macros_record_and_replay_with_counts() {
    let (l, _) = run(W, 1, 0, "qaxq@a").await;
    assert_eq!(l[0], "llo world foo");
    let (l, c) = run(W, 1, 0, "qaAZ<Esc>jq@a@@").await;
    assert_eq!(&l[..3], ["hello world fooZ", "  indented line hereZ", "Z"]);
    assert_eq!(c, (4, 0));
    let (l, _) = run(W, 1, 0, "qaxq3@a").await;
    assert_eq!(l[0], "o world foo");
    let (mut app, _d, _v) = vim_app(W, 1, 0).await;
    keys(&mut app, "qbxq\"bp");
    assert_eq!(
        lines(&app)[0],
        "exllo world foo",
        "the macro is register text"
    );
    assert_eq!(
        app.vim.unnamed.text, "h",
        "recording leaves the unnamed register alone"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failing_command_stops_the_macro() {
    let (l, c) = run(W, 3, 0, "qajxq9@a").await;
    assert_eq!(l[3], "ast line.");
    assert_eq!(c, (4, 0));
    let (mut app, _d, _v) = vim_app(W, 1, 0).await;
    keys(&mut app, "@z@@");
    assert_eq!(lines(&app)[0], "hello world foo");
    keys(&mut app, "q!");
    assert!(
        app.vim.recording.is_none(),
        "no recording into an invalid register"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_macro_calling_itself_stops_at_the_depth_cap() {
    let (mut app, _d, _v) = vim_app(&["x"], 1, 0).await;
    keys(&mut app, "qaq");
    keys(&mut app, "qaAy<Esc>@aq");
    keys(&mut app, "@a");
    assert!(lines(&app)[0].len() > 2, "it ran, then stopped");
    assert_eq!(app.vim.macro_depth, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn at_colon_repeats_the_last_ex_command() {
    let (l, _) = run(&["a a", "a a"], 1, 0, ":s/a/b/<CR>j@:").await;
    assert_eq!(l, vec!["b a", "b a"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn ctrl_r_types_a_register_in_insert_mode() {
    let (mut app, _d, _v) = vim_app(W, 1, 0).await;
    keys(&mut app, "yiwA <C-r>\"<Esc>");
    assert_eq!(lines(&app)[0], "hello world foo hello");
    assert_eq!(app.vim.mode, Mode::Normal);
    keys(&mut app, "j.");
    assert_eq!(
        lines(&app)[1],
        "  indented line here hello",
        "repeats with the text"
    );
    keys(&mut app, "i<C-r><Esc><Esc>");
    assert!(!app.vim.pending_insert_reg);
}
