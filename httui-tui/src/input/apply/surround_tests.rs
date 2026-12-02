//! Surround through real keys; expectations come from neovim with
//! mini.surround set up like httui's (see `tests/vim_diff`).

use super::*;
use crate::input::vim_flow_support_tests::{check, vim};
use crate::vim::surround::Redo;

const LINE: &[&str] = &["hello world foo"];
const WORDS: &[&str] = &["hello world foo", "  indented line here", "", "last line."];

#[tokio::test(flavor = "multi_thread")]
async fn ys_adds_around_motions_text_objects_and_lines() {
    check(LINE, (1, 6), "ysiw)", &["hello (world) foo"], (1, 7)).await;
    check(LINE, (1, 6), "ysiw(", &["hello ( world ) foo"], (1, 8)).await;
    check(LINE, (1, 6), "2ysiw)", &["hello ((world)) foo"], (1, 8)).await;
    check(LINE, (1, 6), "ys2w]", &["hello [world foo]"], (1, 7)).await;
    check(
        &["  hello world  "],
        (1, 6),
        "yss)",
        &["  (hello world)  "],
        (1, 3),
    )
    .await;
    check(&["   "], (1, 1), "yss)", &[")  ( "], (1, 4)).await;
    check(&["   "], (1, 1), "yssé", &["é é  "], (1, 3)).await;
    check(
        &["a b", "c d", "", "e"],
        (1, 2),
        "ysj)",
        &["(a b", "c d)", "", "e"],
        (1, 1),
    )
    .await;
    check(
        &["a b", "c d", "", "e"],
        (1, 2),
        "ysap)",
        &["(a b", "c d", ")", "e"],
        (1, 1),
    )
    .await;
    check(&[""], (1, 0), "ysip)", &["()"], (1, 1)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn empty_targets_follow_vims_marks() {
    check(LINE, (1, 0), "ys0)", &["(h)ello world foo"], (1, 1)).await;
    check(
        &["abc", "hello"],
        (2, 0),
        "ys0)",
        &["abc)", "(hello"],
        (2, 1),
    )
    .await;
    check(
        &["hello", "world"],
        (2, 0),
        "ysh)",
        &["hello)", "(world"],
        (2, 1),
    )
    .await;
    check(WORDS, (3, 0), "ysiw)", &with(WORDS, 3, "()"), (3, 1)).await;
    check(WORDS, (3, 0), "ysiW)", &with(WORDS, 3, "()"), (3, 1)).await;
    check(WORDS, (3, 0), "ys$)", &with(WORDS, 3, "()"), (3, 1)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_motion_or_unknown_key_runs_nothing() {
    check(LINE, (1, 6), "ysfz)", LINE, (1, 14)).await;
    check(LINE, (1, 6), "ysiw<Esc>", LINE, (1, 6)).await;
    check(&["one two"], (1, 0), "ysy)", &["one two"], (1, 6)).await;
    check(&["one two"], (1, 0), "dsx", &["one two"], (1, 0)).await;
    let mut v = vim(LINE, 1, 8).await;
    v.keys("ysiw");
    assert_eq!(v.pos(), (1, 6), "parked on the start like g@");
    assert_eq!(v.app.vim.edit.surround, Some(Keys::Char));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_job_left_behind_by_a_note_switch_is_dropped() {
    for keys in ["ysiw", "cs)"] {
        let mut v = vim(&["x (a) y"], 1, 3).await;
        v.keys(keys);
        assert!(v.app.vim.edit.surround_job.is_some(), "{keys}");
        v.app
            .document_mut()
            .unwrap()
            .insert_text_in_segment(0, 0, "zz ");
        v.keys("]");
        assert_eq!(v.lines(), ["zz x (a) y"], "{keys}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn prompts_build_tags_calls_and_custom_pairs() {
    check(
        LINE,
        (1, 6),
        "ysiwtdiv<CR>",
        &["hello <div>world</div> foo"],
        (1, 11),
    )
    .await;
    let tag = ["hello <p class=\"a\">world</p> foo"];
    check(LINE, (1, 6), "ysiwtp class=\"a\"<CR>", &tag, (1, 19)).await;
    check(
        LINE,
        (1, 6),
        "ysiwfgo<CR>",
        &["hello go(world) foo"],
        (1, 9),
    )
    .await;
    check(
        LINE,
        (1, 6),
        "ysiw?L<CR>R<CR>",
        &["hello LworldR foo"],
        (1, 7),
    )
    .await;
    check(LINE, (1, 6), "ysiwt<Esc>", LINE, (1, 6)).await;
    check(LINE, (1, 6), "ysiwt<BS>", LINE, (1, 6)).await;
    let mut v = vim(LINE, 1, 6).await;
    v.keys("ysiwt");
    assert_eq!(v.app.vim.mode, Mode::CommandLine);
    let prompt = v
        .app
        .modal
        .as_ref()
        .and_then(|m| m.as_prompt())
        .map(|p| p.0);
    assert_eq!(prompt, Some(PromptKind::Surround(Ask::Tag)));
}

#[tokio::test(flavor = "multi_thread")]
async fn ds_deletes_the_covering_or_next_surrounding() {
    check(&["a ( b ) c"], (1, 4), "ds(", &["a b c"], (1, 2)).await;
    check(&["a ( b ) c"], (1, 4), "ds)", &["a  b  c"], (1, 2)).await;
    check(&["(a(b(c)b)a)"], (1, 5), "2ds)", &["(ab(c)ba)"], (1, 2)).await;
    check(&["foo(", "  a", ")"], (2, 2), "ds(", &["fooa"], (1, 3)).await;
    check(&["a", "b", "(c)"], (1, 0), "ds)", &["a", "b", "c"], (3, 0)).await;
    check(
        &["x 'a' \"b\" ok"],
        (1, 0),
        "dsq",
        &["x a \"b\" ok"],
        (1, 2),
    )
    .await;
    check(&["<a><b>x</b></a>"], (1, 6), "dst", &["<a>x</a>"], (1, 3)).await;
    check(&["f(a, b) end"], (1, 3), "dsf", &["a, b end"], (1, 0)).await;
    check(
        &["x <<a>> y"],
        (1, 4),
        "ds?<lt><lt><CR>>><CR>",
        &["x a y"],
        (1, 2),
    )
    .await;
    check(&["x <<a>> y"], (1, 4), "ds?<CR>", &["x <<a>> y"], (1, 4)).await;
    let mut v = vim(&["x ab y"], 1, 0).await;
    v.keys("ds)");
    let status = v.app.status_message.as_ref().map(|m| m.text.clone());
    assert_eq!(status.as_deref(), Some("no surrounding ) found"));
    v.keys("ds?c<CR>d<CR>");
    let status = v.app.status_message.as_ref().map(|m| m.text.clone());
    assert_eq!(status.as_deref(), Some("no surrounding c…d found"));
}

#[tokio::test(flavor = "multi_thread")]
async fn cs_replaces_once_the_old_one_is_found() {
    check(&["x (a) y"], (1, 3), "cs)]", &["x [a] y"], (1, 3)).await;
    check(&["a [b] {c}"], (1, 3), "csb{", &["a { b } {c}"], (1, 4)).await;
    check(&["x (a) y"], (1, 3), "cs)tb<CR>", &["x <b>a</b> y"], (1, 5)).await;
    check(
        &["x (a) y"],
        (1, 3),
        "cs)?<lt><CR>><CR>",
        &["x <a> y"],
        (1, 3),
    )
    .await;
    check(&["x (a) y"], (1, 3), "cs?(<CR>)<CR>]", &["x [a] y"], (1, 3)).await;
    check(&["x (a) y"], (1, 3), "cs)<Esc>", &["x (a) y"], (1, 3)).await;
    check(
        &["a (", "  b", "  ) c"],
        (2, 2),
        "cs([",
        &["a [ b ] c"],
        (1, 4),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn visual_s_adds_around_the_selection() {
    check(LINE, (1, 6), "viwS)", &["hello (world) foo"], (1, 7)).await;
    check(LINE, (1, 6), "v2S)", &["hello ((w))orld foo"], (1, 8)).await;
    check(LINE, (1, 6), "v$S)", &["hello (world foo)"], (1, 7)).await;
    let two = ["hello world foo", "bar baz"];
    check(
        &two,
        (1, 6),
        "VjS)",
        &["(hello world foo", "bar baz)"],
        (1, 1),
    )
    .await;
    check(LINE, (1, 6), "vllS<Esc>", LINE, (1, 6)).await;
    check(LINE, (1, 8), "vhhS<Esc>", LINE, (1, 6)).await;
    check(&two, (1, 6), "VjS<Esc>", &two, (1, 0)).await;
    check(&two, (2, 4), "VkS<Esc>", &two, (1, 4)).await;
    check(
        LINE,
        (1, 6),
        "viwStb<CR>",
        &["hello <b>world</b> foo"],
        (1, 9),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn dot_repeats_like_minis_cache() {
    check(
        LINE,
        (1, 6),
        "ysiw).w.",
        &["hello ((world())) foo"],
        (1, 14),
    )
    .await;
    check(
        &["a b c d e"],
        (1, 0),
        "ysiw)w3.",
        &["(a() b) c d e"],
        (1, 3),
    )
    .await;
    let tags = ["hello <b>world<b></</b>b> foo"];
    check(LINE, (1, 6), "ysiwtb<CR>w.", &tags, (1, 17)).await;
    check(
        &["x (a) (b) y"],
        (1, 3),
        "cs)]f(.",
        &["x [a] [b] y"],
        (1, 7),
    )
    .await;
    check(&["x (a) (b) y"], (1, 3), "ds)f(.", &["x a b y"], (1, 4)).await;
    check(
        &["one two three"],
        (1, 0),
        "ysiw<Esc>ww.)",
        &["one two (three)"],
        (1, 9),
    )
    .await;
    check(
        &["x (a) (b)"],
        (1, 3),
        "cs)<Esc>f(.]",
        &["x (a) [b]"],
        (1, 7),
    )
    .await;
    check(&["x (a) y"], (1, 3), "cs)t<Esc>.]", &["x [a] y"], (1, 3)).await;
    check(&["x <<a>> y"], (1, 4), "ds?<CR>w.)", &["x <<a>> y"], (1, 5)).await;
    check(&["x a b", "y"], (1, 0), "xds].", &[" a b", "y"], (1, 0)).await;
    let three = ["(one) [ [ ]two] three"];
    check(
        &["one two three"],
        (1, 0),
        "ysiw)wwviwS]b.[",
        &three,
        (1, 8),
    )
    .await;
    check(
        &["one (two) three"],
        (1, 5),
        "ds)wviwS].(",
        &["one two [three]"],
        (1, 9),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn replays_without_parts_wait_for_them() {
    let mut v = vim(&["(a) (b) c"], 1, 5).await;
    v.app.vim.last_change = Some(ChangeRecord::Surround(Redo::ReplaceAskBoth { count: None }));
    v.keys(".)]");
    assert_eq!(v.lines(), ["(a) [b] c"]);
    let mut v = vim(&["(a) (b) c"], 1, 5).await;
    let redo = Redo::Replace {
        input: Input::Id(')'),
        count: 1,
        left: "<".into(),
        right: ">".into(),
    };
    v.app.vim.last_change = Some(ChangeRecord::Surround(redo));
    v.keys(".");
    assert_eq!(v.lines(), ["(a) <b> c"]);
    let mut v = vim(&["one two"], 1, 0).await;
    let iw = EditTarget::TextObject(TextObject::Word { around: false });
    let ask = Redo::AddAsk {
        target: iw,
        count: 1,
        times: None,
    };
    v.app.vim.last_change = Some(ChangeRecord::Surround(ask));
    v.keys("2.]");
    assert_eq!(
        v.lines(),
        ["[[one ]]two"],
        "a forgotten count comes from `.`"
    );
    let mut v = vim(&["a"], 1, 0).await;
    let failing = Redo::Add {
        target: EditTarget::Motion(Motion::FindForward('z')),
        count: 1,
        left: "(".into(),
        right: ")".into(),
    };
    v.app.vim.last_change = Some(ChangeRecord::Surround(failing));
    v.keys(".");
    assert_eq!(v.lines(), ["a"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn each_command_is_one_undo_step() {
    check(LINE, (1, 6), "ysiw)u", LINE, (1, 6)).await;
    check(
        &["  hello world  "],
        (1, 6),
        "yss)u",
        &["  hello world  "],
        (1, 2),
    )
    .await;
    check(
        &["a b", "c d", "", "e"],
        (2, 2),
        "ysk)u",
        &["a b", "c d", "", "e"],
        (1, 2),
    )
    .await;
    let ml = ["a (", "  b", "  ) c"];
    check(&ml, (2, 2), "ds(u", &ml, (2, 2)).await;
    check(&["x (a) (b)"], (1, 4), "cs)]u", &["x (a) (b)"], (1, 4)).await;
    check(LINE, (1, 6), "vllS)u", LINE, (1, 6)).await;
    let two = ["hello world foo", "bar baz"];
    check(&two, (1, 6), "VjS)u", &two, (1, 0)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn works_inside_a_block_body() {
    let note = [
        "intro (text) here",
        "",
        "```http alias=r1",
        "POST https://x.io/a?q=(1)",
        "X-Note: \"a b\" [c]",
        "```",
        "",
        "tail",
    ];
    let mut v = vim(&note, 5, 9).await;
    v.keys("ds\"");
    assert_eq!(v.lines()[4], "X-Note: a b [c]");
    v.keys("u");
    assert_eq!(v.lines()[4], "X-Note: \"a b\" [c]");
    let mut v = vim(&note, 4, 0).await;
    v.keys("ysiw]");
    assert_eq!(v.lines()[3], "[POST] https://x.io/a?q=(1)");
    v.keys("ds)");
    assert_eq!(v.lines()[3], "[POST] https://x.io/a?q=1");
    let mut v = vim(&note, 4, 0).await;
    v.keys("ysiwtb<CR>");
    assert_eq!(v.lines()[3], "<b>POST</b> https://x.io/a?q=(1)");
}

#[tokio::test(flavor = "multi_thread")]
async fn works_in_a_blocks_view_field() {
    let note = [
        "# api",
        "",
        "```http alias=p",
        "GET https://x.test/(a)/b",
        "```",
    ];
    let mut v = vim(&note, 4, 0).await;
    v.keys("go");
    assert_eq!(v.app.view(), crate::app::AppView::Blocks);
    v.keys("<CR>");
    assert!(v.app.active_pane().unwrap().block_edit.is_some());
    v.keys("ds)");
    let field = v.app.document().unwrap().source_text();
    assert!(field.contains("/a/b") && !field.contains('('), "{field}");
    v.keys("0ysiw\"");
    let field = v.app.document().unwrap().source_text();
    assert!(field.starts_with('"'), "{field}");
}

#[tokio::test(flavor = "multi_thread")]
async fn read_only_detail_modals_are_left_alone() {
    let mut v = vim(LINE, 1, 0).await;
    v.app.modal = Some(Modal::DbRowDetail(crate::app::DbRowDetailState {
        segment_idx: 0,
        row: 0,
        title: "t".into(),
        doc: crate::buffer::Document::from_markdown("(a) b\n").unwrap(),
        viewport_height: 4,
        viewport_top: 0,
    }));
    let before = v.app.document().unwrap().source_text();
    v.app.vim.mode = Mode::Visual;
    v.app.vim.visual_anchor = Some(v.app.document().unwrap().cursor());
    apply(&mut v.app, SurroundCmd::Visual, 1, true);
    assert_eq!(v.app.vim.mode, Mode::Normal);
    apply(&mut v.app, SurroundCmd::Delete(')'), 1, true);
    assert_eq!(v.app.document().unwrap().source_text(), before);
}

fn with(lines: &[&str], line: usize, text: &str) -> Vec<String> {
    let mut out: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
    out[line - 1] = text.into();
    out
}
