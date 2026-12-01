//! `/` `?` `n` `N` `*` `#` `gn`, offsets, regex and search as an
//! operator motion, through real keys.

use super::vim_flow_support_tests::{check, moves, vim};

const WORDS: &[&str] = &["hello world foo", "  indented line here", "", "last line."];
const BLOCK: &[&str] = &[
    "# t",
    "",
    "intro text here",
    "",
    "```http alias=r1",
    "GET https://api.example.com/users?page=1",
    "Authorization: Bearer tok",
    "X-Trace: abc def",
    "```",
    "",
    "tail prose",
];

#[tokio::test(flavor = "multi_thread")]
async fn search_runs_through_and_out_of_blocks() {
    moves(BLOCK, (6, 0), "/e<CR>", (6, 1)).await;
    moves(BLOCK, (6, 10), "/x<CR>", (6, 17)).await;
    moves(BLOCK, (7, 5), "/x<CR>", (8, 0)).await;
    moves(BLOCK, (8, 15), "/tail<CR>", (11, 0)).await;
    moves(BLOCK, (3, 4), "/alias<CR>", (5, 8)).await;
    moves(BLOCK, (11, 3), "?trace<CR>", (8, 2)).await;
    moves(BLOCK, (6, 0), "*", (6, 0)).await;
    moves(BLOCK, (3, 4), "/http<CR>n", (6, 4)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn searches_and_big_motions_leave_the_jump_mark() {
    moves(WORDS, (1, 7), "/last<CR>''", (1, 0)).await;
    moves(WORDS, (2, 4), "*``", (2, 4)).await;
    moves(WORDS, (1, 0), "}''", (1, 0)).await;
    // A failed search stops a macro's playback.
    let mut v = vim(WORDS, 1, 0).await;
    v.keys("qax/zzz<CR>xq@a");
    assert_eq!(
        v.lines()[0],
        "lo world foo",
        "the x after the search did not run"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn n_and_capital_n_follow_the_search_direction() {
    moves(WORDS, (1, 0), "?o<CR>n", (1, 13)).await;
    moves(WORDS, (1, 7), "?o<CR>n", (1, 14)).await;
    moves(WORDS, (1, 0), "/o<CR>N", (1, 14)).await;
    moves(WORDS, (1, 0), "/o<CR>nn", (1, 13)).await;
    moves(WORDS, (1, 0), "/zzz<CR>", (1, 0)).await;
    let mut v = vim(WORDS, 1, 0).await;
    v.keys("n");
    assert!(v.app.status_message.is_some(), "no previous search");
    v.keys("/<CR>");
    assert_eq!(v.pos(), (1, 0), "an empty pattern with none before");
    v.keys("d/<CR>");
    assert_eq!(v.app.vim.edit.search_operator, None);
    assert_eq!(v.lines(), WORDS);
}

#[tokio::test(flavor = "multi_thread")]
async fn regex_patterns_and_offsets() {
    moves(WORDS, (1, 0), "/[a-z]d<CR>", (1, 9)).await;
    moves(WORDS, (1, 0), "/\\<line\\><CR>", (2, 11)).await;
    moves(WORDS, (1, 0), "/l\\+o<CR>", (1, 2)).await;
    moves(WORDS, (1, 0), "/\\(foo\\|here\\)<CR>", (1, 12)).await;
    moves(WORDS, (1, 0), "/^last<CR>", (4, 0)).await;
    moves(WORDS, (1, 0), "/o/e<CR>", (1, 4)).await;
    moves(WORDS, (1, 7), "/o/e<CR>", (1, 13)).await;
    moves(WORDS, (1, 0), "/world/e<CR>", (1, 10)).await;
    moves(WORDS, (1, 0), "/world/s+1<CR>", (1, 7)).await;
    moves(WORDS, (1, 0), "/world/+1<CR>", (2, 2)).await;
    moves(WORDS, (1, 0), "/o/e<CR>n", (1, 7)).await;
    moves(WORDS, (1, 0), "/o<CR>//e<CR>", (1, 7)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn star_and_hash_search_the_word_under_the_cursor() {
    let lines = &["foo bar foo", "foobar foo"];
    moves(lines, (1, 1), "*", (1, 8)).await;
    moves(lines, (1, 8), "*", (2, 7)).await;
    moves(lines, (1, 8), "#", (1, 0)).await;
    moves(lines, (1, 0), "*n", (2, 7)).await;
    moves(lines, (1, 0), "*N", (1, 0)).await;
    moves(lines, (1, 0), "g*", (1, 8)).await;
    moves(lines, (1, 8), "g*", (2, 0)).await;
    moves(lines, (1, 3), "*", (1, 4)).await;
    let mut v = vim(&["   "], 1, 0).await;
    v.keys("*");
    assert!(v.app.status_message.is_some(), "no word under the cursor");
}

#[tokio::test(flavor = "multi_thread")]
async fn search_as_an_operator_motion() {
    check(
        WORDS,
        (1, 0),
        "d/o<CR>",
        &["o world foo", "  indented line here", "", "last line."],
        (1, 0),
    )
    .await;
    check(
        WORDS,
        (1, 7),
        "d/o<CR>",
        &["hello woo", "  indented line here", "", "last line."],
        (1, 7),
    )
    .await;
    check(
        WORDS,
        (1, 0),
        "c/o<CR>Z<Esc>",
        &["Zo world foo", "  indented line here", "", "last line."],
        (1, 0),
    )
    .await;
    check(
        WORDS,
        (1, 14),
        "d?w<CR>",
        &["hello o", "  indented line here", "", "last line."],
        (1, 6),
    )
    .await;
    check(
        WORDS,
        (1, 0),
        "d/o/e<CR>",
        &[" world foo", "  indented line here", "", "last line."],
        (1, 0),
    )
    .await;
    check(
        WORDS,
        (1, 0),
        "/o<CR>0dn",
        &["o world foo", "  indented line here", "", "last line."],
        (1, 0),
    )
    .await;
    check(
        WORDS,
        (1, 0),
        "d/o<CR>.",
        &["orld foo", "  indented line here", "", "last line."],
        (1, 0),
    )
    .await;
    check(WORDS, (1, 0), "d/zzz<CR>", WORDS, (1, 0)).await;
    let mut v = vim(WORDS, 1, 0).await;
    v.keys("d/o<Esc>");
    assert_eq!(
        v.app.vim.edit.search_operator, None,
        "cancel drops the operator"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn gn_selects_and_operates_on_the_next_match() {
    check(
        WORDS,
        (1, 0),
        "/o<CR>dgn",
        &["hell world foo", "  indented line here", "", "last line."],
        (1, 4),
    )
    .await;
    check(
        WORDS,
        (1, 0),
        "/wor<CR>cgnX<Esc>",
        &["hello Xld foo", "  indented line here", "", "last line."],
        (1, 6),
    )
    .await;
    check(
        WORDS,
        (1, 0),
        "/o<CR>cgnX<Esc>.",
        &["hellX wXrld foo", "  indented line here", "", "last line."],
        (1, 7),
    )
    .await;
    let mut v = vim(WORDS, 1, 0).await;
    v.keys("/wor<CR>0gn");
    assert_eq!(v.app.vim.mode, crate::vim::mode::Mode::Visual);
    assert_eq!(v.pos(), (1, 8));
    v.keys("d");
    assert_eq!(v.lines()[0], "hello ld foo");
    let mut v = vim(WORDS, 1, 14).await;
    v.keys("/o<CR>gNd");
    assert_eq!(v.lines()[0], "hell world foo");
}
