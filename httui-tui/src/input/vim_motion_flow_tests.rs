//! Vim motions through real keys, checked against what neovim
//! (`--clean`, `startofline`) does from the same starts.

use super::vim_flow_support_tests::moves;

const WORDS: &[&str] = &["hello world foo", "  indented line here", "", "last line."];
const QUOTES: &[&str] = &[
    "say \"hello there\" and 'bye now' ok",
    "call(f(a, b), [1, 2], {k: v})",
    "<a href=\"x\">text</a> end",
];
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

/// `(start, end)` cursors, `(line, col)` each.
type Case = ((usize, usize), (usize, usize));

async fn table(lines: &[&str], keys: &str, cases: &[Case]) {
    for &(start, end) in cases {
        moves(lines, start, keys, end).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn word_motions_stop_on_empty_lines_and_cross_lines() {
    let w = [
        ((1, 14), (2, 2)),
        ((2, 19), (3, 0)),
        ((3, 0), (4, 0)),
        ((4, 9), (4, 9)),
    ];
    table(WORDS, "w", &w).await;
    table(
        WORDS,
        "b",
        &[((4, 0), (3, 0)), ((3, 0), (2, 16)), ((1, 0), (1, 0))],
    )
    .await;
    table(WORDS, "e", &[((2, 19), (4, 3)), ((4, 9), (4, 9))]).await;
    table(WORDS, "2w", &[((1, 7), (2, 2)), ((2, 10), (2, 16))]).await;
    table(WORDS, "3b", &[((2, 10), (1, 6))]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn word_motions_over_words_and_back_to_word_ends() {
    table(
        WORDS,
        "W",
        &[((1, 0), (1, 6)), ((2, 19), (3, 0)), ((4, 5), (4, 9))],
    )
    .await;
    table(WORDS, "B", &[((2, 0), (1, 12)), ((4, 9), (4, 5))]).await;
    table(WORDS, "E", &[((1, 14), (2, 9)), ((2, 19), (4, 3))]).await;
    table(
        WORDS,
        "ge",
        &[((2, 0), (1, 14)), ((4, 0), (3, 0)), ((4, 9), (4, 8))],
    )
    .await;
    table(WORDS, "gE", &[((4, 9), (4, 3)), ((1, 0), (1, 0))]).await;
    table(
        BLOCK,
        "W",
        &[((6, 10), (7, 0)), ((8, 15), (9, 0)), ((3, 4), (3, 6))],
    )
    .await;
    table(BLOCK, "B", &[((6, 0), (5, 8)), ((9, 0), (8, 13))]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn paragraph_and_sentence_motions() {
    table(WORDS, "}", &[((1, 7), (3, 0)), ((3, 0), (4, 9))]).await;
    table(WORDS, "{", &[((4, 5), (3, 0)), ((2, 10), (1, 0))]).await;
    table(
        WORDS,
        ")",
        &[((1, 0), (3, 0)), ((3, 0), (4, 0)), ((4, 0), (4, 9))],
    )
    .await;
    table(
        WORDS,
        "(",
        &[((4, 5), (4, 0)), ((4, 0), (3, 0)), ((2, 10), (1, 0))],
    )
    .await;
    table(BLOCK, "}", &[((6, 10), (10, 0)), ((3, 4), (4, 0))]).await;
    table(BLOCK, "{", &[((7, 5), (4, 0))]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn match_pair_screen_and_line_motions() {
    table(
        QUOTES,
        "%",
        &[
            ((2, 0), (2, 28)),
            ((2, 14), (2, 19)),
            ((2, 28), (2, 4)),
            ((1, 0), (1, 0)),
        ],
    )
    .await;
    table(WORDS, "H", &[((2, 10), (1, 0))]).await;
    table(WORDS, "M", &[((1, 0), (2, 2))]).await;
    table(WORDS, "L", &[((1, 7), (4, 0))]).await;
    table(WORDS, "_", &[((2, 10), (2, 2))]).await;
    table(WORDS, "+", &[((1, 7), (2, 2)), ((2, 0), (3, 0))]).await;
    table(WORDS, "-", &[((2, 10), (1, 0)), ((1, 7), (1, 7))]).await;
    table(WORDS, "g_", &[((1, 0), (1, 14)), ((2, 0), (2, 19))]).await;
    table(WORDS, "3|", &[((1, 7), (1, 2))]).await;
    table(WORDS, "<BS>", &[((2, 0), (1, 14)), ((1, 7), (1, 6))]).await;
    table(WORDS, "<Space>", &[((1, 14), (2, 0)), ((1, 0), (1, 1))]).await;
    table(WORDS, "50%", &[((1, 0), (2, 2))]).await;
    table(BLOCK, "e%", &[((6, 0), (6, 2))]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn goto_line_counts_source_lines_through_a_block() {
    for keys in ["7G", ":7<CR>"] {
        table(BLOCK, keys, &[((1, 0), (7, 0)), ((6, 4), (7, 0))]).await;
    }
    for keys in ["10G", ":10<CR>"] {
        table(BLOCK, keys, &[((1, 0), (10, 0))]).await;
    }
    table(BLOCK, "6G", &[((11, 3), (6, 0))]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn vertical_moves_stop_on_the_last_char_and_dollar_sticks_to_ends() {
    let lines = &["abcdefghij", "ab", "abcdefghij"];
    table(lines, "j", &[((1, 8), (2, 1))]).await;
    table(lines, "$j", &[((2, 0), (3, 9))]).await;
    table(lines, "$jk", &[((1, 0), (1, 9))]).await;
    table(WORDS, "$j", &[((1, 0), (2, 19))]).await;
    table(BLOCK, "$j", &[((6, 0), (7, 24)), ((5, 3), (6, 39))]).await;
    table(
        &["trailing   ", "\ttabbed\tline"],
        "j",
        &[((1, 5), (2, 0)), ((1, 10), (2, 3))],
    )
    .await;
    table(&["\tab", "abcdefghij"], "j", &[((1, 0), (2, 7))]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn finds_need_every_counted_match() {
    table(&["a.b.c"], "3f.", &[((1, 0), (1, 0))]).await;
    table(&["a.b.c"], "2f.", &[((1, 0), (1, 3))]).await;
}
