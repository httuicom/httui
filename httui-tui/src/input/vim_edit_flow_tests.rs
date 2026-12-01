//! Vim edits, text objects and visual-mode commands through real keys,
//! checked against neovim (`--clean`) where the app follows it.

use super::vim_flow_support_tests::{check, vim};

const WORDS: &[&str] = &["hello world foo", "  indented line here", "", "last line."];
const NUMS: &[&str] = &["x 41 y", "count=7 and -3", "0x0f end"];
const PARA: &[&str] = &[
    "para one a",
    "para one b",
    "",
    "para two a",
    "",
    "",
    "para three",
];
const QUOTES: &[&str] = &[
    "say \"hello there\" and 'bye now' ok",
    "call(f(a, b), [1, 2], {k: v})",
    "<a href=\"x\">text</a> end",
];
const BLOCK: &[&str] = &[
    "intro",
    "",
    "```http alias=r1",
    "GET https://api.example.com/users",
    "X-Trace: abc def",
    "```",
    "",
    "tail",
];

fn with(lines: &[&str], line: usize, text: &str) -> Vec<String> {
    let mut out: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
    out[line - 1] = text.into();
    out
}

#[tokio::test(flavor = "multi_thread")]
async fn join_lines() {
    let joined = ["hello world foo indented line here", "", "last line."];
    check(WORDS, (1, 0), "J", &joined, (1, 15)).await;
    check(
        WORDS,
        (1, 0),
        "3J",
        &["hello world foo indented line here", "last line."],
        (1, 33),
    )
    .await;
    let raw = ["hello world foo  indented line here", "", "last line."];
    check(WORDS, (1, 0), "gJ", &raw, (1, 15)).await;
    check(WORDS, (4, 0), "J", WORDS, (4, 0)).await;
    let twice = ["hello world foo indented line here last line."];
    check(WORDS, (1, 0), "JJ.", &twice, (1, 34)).await;
    check(WORDS, (1, 0), "Ju", WORDS, (1, 0)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn replace_chars_and_lines() {
    check(
        WORDS,
        (1, 0),
        "3rX",
        &with(WORDS, 1, "XXXlo world foo"),
        (1, 2),
    )
    .await;
    check(WORDS, (2, 19), "3rX", WORDS, (2, 19)).await;
    check(
        WORDS,
        (1, 0),
        "rXw.",
        &with(WORDS, 1, "Xello Xorld foo"),
        (1, 6),
    )
    .await;
    let split = [
        "hello world foo",
        "",
        "indented line here",
        "",
        "last line.",
    ];
    check(WORDS, (2, 0), "r<CR>", &split, (3, 0)).await;
    check(WORDS, (1, 0), "r<Esc>", WORDS, (1, 0)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn replace_mode_overwrites_backspace_restores_and_dot_repeats() {
    check(
        WORDS,
        (1, 0),
        "Rxyz<BS><Esc>",
        &with(WORDS, 1, "xyllo world foo"),
        (1, 1),
    )
    .await;
    let ext = with(WORDS, 2, "  indented line herxy");
    check(WORDS, (2, 19), "Rxyz<BS><Esc>", &ext, (2, 20)).await;
    check(
        WORDS,
        (1, 0),
        "Rab<Esc>w.",
        &with(WORDS, 1, "abllo abrld foo"),
        (1, 7),
    )
    .await;
    check(WORDS, (1, 0), "Rab<Esc>u", WORDS, (1, 0)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn case_operators() {
    check(
        WORDS,
        (1, 0),
        "3~",
        &with(WORDS, 1, "HELlo world foo"),
        (1, 3),
    )
    .await;
    check(
        WORDS,
        (1, 0),
        "~~~",
        &with(WORDS, 1, "HELlo world foo"),
        (1, 3),
    )
    .await;
    check(
        WORDS,
        (1, 0),
        "g~w",
        &with(WORDS, 1, "HELLO world foo"),
        (1, 0),
    )
    .await;
    check(
        WORDS,
        (1, 6),
        "gUiw",
        &with(WORDS, 1, "hello WORLD foo"),
        (1, 6),
    )
    .await;
    check(
        WORDS,
        (2, 10),
        "gUU",
        &with(WORDS, 2, "  INDENTED LINE HERE"),
        (2, 2),
    )
    .await;
    check(
        WORDS,
        (2, 10),
        "gUgU",
        &with(WORDS, 2, "  INDENTED LINE HERE"),
        (2, 2),
    )
    .await;
    check(
        WORDS,
        (2, 10),
        "g~~",
        &with(WORDS, 2, "  INDENTED LINE HERE"),
        (2, 2),
    )
    .await;
    let upper = &["HELLO WORLD"];
    check(upper, (1, 0), "guu", &["hello world"], (1, 0)).await;
    check(upper, (1, 0), "guw", &["hello WORLD"], (1, 0)).await;
    check(upper, (1, 0), "guiww.", &["hello world"], (1, 6)).await;
    check(WORDS, (1, 0), "gUwu", WORDS, (1, 0)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn shift_lines_by_the_indent_unit() {
    check(
        WORDS,
        (1, 0),
        ">>",
        &with(WORDS, 1, "  hello world foo"),
        (1, 2),
    )
    .await;
    let two = [
        "  hello world foo",
        "    indented line here",
        "",
        "last line.",
    ];
    check(WORDS, (1, 0), "2>>", &two, (1, 2)).await;
    check(WORDS, (1, 0), ">j", &two, (1, 2)).await;
    check(
        WORDS,
        (2, 5),
        "<lt><lt>",
        &with(WORDS, 2, "indented line here"),
        (2, 0),
    )
    .await;
    check(
        WORDS,
        (1, 0),
        ">>.",
        &with(WORDS, 1, "    hello world foo"),
        (1, 4),
    )
    .await;
    check(WORDS, (1, 0), ">>u", WORDS, (1, 0)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn increment_and_decrement_numbers() {
    check(NUMS, (1, 0), "<C-a>", &with(NUMS, 1, "x 42 y"), (1, 3)).await;
    check(NUMS, (1, 0), "5<C-a>", &with(NUMS, 1, "x 46 y"), (1, 3)).await;
    check(
        NUMS,
        (2, 7),
        "5<C-a>",
        &with(NUMS, 2, "count=7 and 2"),
        (2, 12),
    )
    .await;
    check(
        NUMS,
        (2, 0),
        "3<C-x>",
        &with(NUMS, 2, "count=4 and -3"),
        (2, 6),
    )
    .await;
    check(NUMS, (3, 0), "<C-a>", &with(NUMS, 3, "0x10 end"), (3, 3)).await;
    check(NUMS, (3, 0), "3<C-x>", &with(NUMS, 3, "0x0c end"), (3, 3)).await;
    check(NUMS, (1, 5), "<C-a>", NUMS, (1, 5)).await;
    check(NUMS, (1, 0), "<C-a>.", &with(NUMS, 1, "x 43 y"), (1, 3)).await;
    check(NUMS, (1, 0), "<C-a>u", NUMS, (1, 0)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn word_sentence_paragraph_and_tag_objects() {
    check(
        QUOTES,
        (1, 0),
        "diW",
        &with(QUOTES, 1, " \"hello there\" and 'bye now' ok"),
        (1, 0),
    )
    .await;
    check(
        QUOTES,
        (1, 17),
        "daW",
        &with(QUOTES, 1, "say \"hello there\" 'bye now' ok"),
        (1, 17),
    )
    .await;
    let rest = ["", "para two a", "", "", "para three"];
    check(PARA, (1, 5), "dip", &rest, (1, 0)).await;
    check(PARA, (1, 5), "dap", &rest[1..], (1, 0)).await;
    let tags = with(QUOTES, 3, "<a href=\"x\"></a> end");
    check(QUOTES, (3, 13), "dit", &tags, (3, 12)).await;
    check(QUOTES, (3, 13), "dat", &with(QUOTES, 3, " end"), (3, 0)).await;
    let mut v = vim(&["One two.  Three? Four"], 1, 12).await;
    v.keys("dis");
    assert_eq!(v.lines(), ["One two.   Four"]);
    let mut v = vim(&["One two.  Three? Four"], 1, 4).await;
    v.keys("das");
    assert_eq!(v.lines(), ["Three? Four"]);
    let mut v = vim(PARA, 1, 0).await;
    v.keys("yip");
    assert_eq!(v.reg(), "para one a\npara one b\n");
    assert!(v.app.vim.unnamed.linewise);
}

#[tokio::test(flavor = "multi_thread")]
async fn objects_and_edits_inside_a_block() {
    let x_trace = |t: &str| with(BLOCK, 5, t);
    check(BLOCK, (5, 10), "diW", &x_trace("X-Trace:  def"), (5, 9)).await;
    check(BLOCK, (5, 0), "gUiW", &x_trace("X-TRACE: abc def"), (5, 0)).await;
    check(BLOCK, (5, 9), "rZ", &x_trace("X-Trace: Zbc def"), (5, 9)).await;
    check(BLOCK, (5, 9), "viwd", &x_trace("X-Trace:  def"), (5, 9)).await;
    check(BLOCK, (5, 9), "vi\"d", &x_trace("X-Trace: bc def"), (5, 9)).await;
    let joined = with(
        BLOCK,
        4,
        "GET https://api.example.com/users X-Trace: abc def",
    );
    let mut joined = joined;
    joined.remove(4);
    check(BLOCK, (4, 0), "J", &joined, (4, 33)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn visual_motions_switches_and_reselect() {
    check(WORDS, (1, 0), "vfod", &with(WORDS, 1, " world foo"), (1, 0)).await;
    check(
        WORDS,
        (1, 0),
        "vtod",
        &with(WORDS, 1, "o world foo"),
        (1, 0),
    )
    .await;
    check(WORDS, (1, 0), "vfo;d", &with(WORDS, 1, "rld foo"), (1, 0)).await;
    check(QUOTES, (2, 0), "v%d", &with(QUOTES, 2, ""), (2, 0)).await;
    check(WORDS, (1, 0), "v}d", &["last line."], (1, 0)).await;
    check(
        WORDS,
        (2, 0),
        "Vvd",
        &with(WORDS, 2, " indented line here"),
        (2, 0),
    )
    .await;
    let rest = ["hello world foo", "", "last line."];
    check(WORDS, (2, 0), "vVd", &rest, (2, 0)).await;
    check(
        WORDS,
        (1, 0),
        "vl<Esc>gvd",
        &with(WORDS, 1, "llo world foo"),
        (1, 0),
    )
    .await;
    check(WORDS, (1, 0), "vipd", &["", "last line."], (1, 0)).await;
    let mut v = vim(WORDS, 1, 0).await;
    v.keys("vip");
    assert_eq!(v.pos(), (2, 0), "linewise object: last line start");
    assert_eq!(v.app.vim.mode, crate::vim::mode::Mode::VisualLine);
}

#[tokio::test(flavor = "multi_thread")]
async fn visual_edits_and_their_repeat() {
    check(
        WORDS,
        (1, 0),
        "vll~",
        &with(WORDS, 1, "HELlo world foo"),
        (1, 0),
    )
    .await;
    check(
        WORDS,
        (1, 0),
        "vllU",
        &with(WORDS, 1, "HELlo world foo"),
        (1, 0),
    )
    .await;
    check(&["ABC"], (1, 0), "vlu", &["abC"], (1, 0)).await;
    let joined = ["hello world foo indented line here", "", "last line."];
    check(WORDS, (1, 0), "vjJ", &joined, (1, 15)).await;
    let dashed = ["---------------", "- indented line here", "", "last line."];
    check(WORDS, (1, 0), "vjr-", &dashed, (1, 0)).await;
    let shifted = [
        "  hello world foo",
        "    indented line here",
        "",
        "last line.",
    ];
    check(WORDS, (1, 0), "Vj>", &shifted, (1, 2)).await;
    check(
        WORDS,
        (1, 0),
        "vld.",
        &with(WORDS, 1, "o world foo"),
        (1, 0),
    )
    .await;
    check(WORDS, (1, 0), "viwd.", &with(WORDS, 1, "d foo"), (1, 0)).await;
    check(WORDS, (1, 0), "Vd.", &["", "last line."], (1, 0)).await;
    check(
        WORDS,
        (1, 0),
        "vlcZ<Esc>w.",
        &with(WORDS, 1, "Zllo Zrld foo"),
        (1, 5),
    )
    .await;
    check(
        WORDS,
        (1, 0),
        "vlU.",
        &with(WORDS, 1, "HEllo world foo"),
        (1, 0),
    )
    .await;
    check(
        WORDS,
        (2, 0),
        "VjD",
        &["hello world foo", "last line."],
        (2, 0),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn edits_meet_the_operator_rules() {
    let punct = ["foo.bar(baz, qux);", "x = a+b*c; // end", "z"];
    // A visual `j` / `k` may stop on a shorter line's end and take its
    // line break; a block cursor on a tab aims from the tab's last cell.
    check(&punct, (1, 17), "vjd", &["foo.bar(baz, qux)z"], (1, 17)).await;
    let tabs = ["trailing   ", "\ttabbed\tline", "   "];
    check(
        &tabs,
        (2, 0),
        "vkd",
        &["trailintabbed\tline", "   "],
        (1, 7),
    )
    .await;
    // `ge` that cannot move fails under an operator; so does a count
    // reaching past the last line.
    check(WORDS, (1, 0), "dge", WORDS, (1, 0)).await;
    check(WORDS, (4, 5), "2>>", WORDS, (4, 5)).await;
    // `g~~` ends on the first non-blank or the cursor, whichever comes
    // first; with a count the cursor stays.
    check(WORDS, (2, 0), "guu", WORDS, (2, 0)).await;
    check(WORDS, (2, 10), "guu", WORDS, (2, 2)).await;
    check(&["  AB", "CD"], (1, 3), "2guu", &["  ab", "cd"], (1, 3)).await;
    // `aw` on blanks takes the punctuation after them.
    let joined = with(QUOTES, 2, "call(f(a, b),1, 2], {k: v})");
    check(QUOTES, (2, 13), "daw", &joined, (2, 13)).await;
    // Undo returns to the change's line though the blank lines around
    // it repeat.
    check(PARA, (4, 5), "Ju", PARA, (4, 5)).await;
    let moved = [
        "para one a",
        "para one b",
        "para two a",
        "",
        "",
        "para three",
    ];
    check(PARA, (3, 0), "ddpu", &moved, (3, 0)).await;
}
