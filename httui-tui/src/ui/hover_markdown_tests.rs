use ratatui::style::Modifier;
use ratatui::text::{Line, Span};

use super::*;

fn text(lines: &[Line]) -> Vec<String> {
    lines
        .iter()
        .map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect())
        .collect()
}

fn span<'a>(lines: &'a [Line<'static>], content: &str) -> &'a Span<'static> {
    lines
        .iter()
        .flat_map(|l| l.spans.iter())
        .find(|s| s.content == content)
        .unwrap_or_else(|| panic!("no span {content:?} in {:?}", text(lines)))
}

#[test]
fn paragraphs_reflow_to_the_width_and_soft_breaks_join() {
    let lines = render("one two three\nfour five", 9);
    assert_eq!(text(&lines), ["one two", "three", "four five"]);
    assert!(lines.iter().all(|l| l.width() <= 9));
}

#[test]
fn blank_lines_separate_blocks_once() {
    let lines = render("first\n\n\n\nsecond\n\n", 40);
    assert_eq!(text(&lines), ["first", "", "second"]);
}

#[test]
fn bold_italic_and_code_become_styles() {
    let lines = render("**req1** is __big__, _inferred_ and *maybe* `{{a.b}}`", 80);
    assert_eq!(text(&lines), ["req1 is big, inferred and maybe {{a.b}}"]);
    assert!(span(&lines, "req1")
        .style
        .add_modifier
        .contains(Modifier::BOLD));
    assert!(span(&lines, "big")
        .style
        .add_modifier
        .contains(Modifier::BOLD));
    let italic = span(&lines, "inferred").style;
    assert!(italic.add_modifier.contains(Modifier::ITALIC));
    assert_eq!(italic.fg, Some(palette::muted()));
    assert!(span(&lines, "maybe")
        .style
        .add_modifier
        .contains(Modifier::ITALIC));
    assert_eq!(span(&lines, "{{a.b}}").style.fg, Some(palette::accent()));
    assert_eq!(span(&lines, "is").style.fg, Some(palette::foreground()));
}

#[test]
fn underscores_and_stars_inside_words_stay_literal() {
    let lines = render("snake_case and 2*3*4 stay", 80);
    assert_eq!(text(&lines), ["snake_case and 2*3*4 stay"]);
}

#[test]
fn code_spans_follow_backtick_runs_and_never_break() {
    let lines = render("(` ```http `) and ``a ` b``", 80);
    assert_eq!(text(&lines), ["(```http) and a ` b"]);
    let lines = render("x `a b c d`", 8);
    assert_eq!(text(&lines), ["x", "a b c d"]);
}

#[test]
fn unmatched_backticks_and_escapes_are_literal() {
    assert_eq!(text(&render("a ` b", 80)), ["a ` b"]);
    assert_eq!(text(&render("\\*not italic\\*", 80)), ["*not italic*"]);
    assert_eq!(text(&render("` `", 80)), [" "]);
}

#[test]
fn list_items_get_bullets_and_hanging_indents() {
    let lines = render("intro\n- `id`: number\n* name: a long string\n+ x", 14);
    assert_eq!(
        text(&lines),
        ["intro", "• id: number", "• name: a long", "  string", "• x"]
    );
    assert_eq!(span(&lines, "• ").style.fg, Some(palette::muted()));
}

#[test]
fn headings_are_bold_accent_and_need_a_space() {
    let lines = render("## Title\n#tag\n####### seven", 80);
    assert_eq!(text(&lines), ["Title", "#tag ####### seven"]);
    let title = span(&lines, "Title").style;
    assert_eq!(title.fg, Some(palette::accent()));
    assert!(title.add_modifier.contains(Modifier::BOLD));
}

#[test]
fn fenced_code_stays_verbatim_indented_and_chopped() {
    let md = "before\n```json\n{\"a\": **1**}\n\n\tx\n0123456789\n```\nafter";
    let lines = render(md, 8);
    assert_eq!(
        text(&lines),
        [
            "before",
            "  {\"a\": ",
            "  **1**}",
            "  ",
            "      x",
            "  012345",
            "  6789",
            "after"
        ]
    );
    assert_eq!(span(&lines, "6789").style.fg, Some(palette::accent()));
}

#[test]
fn an_unclosed_fence_still_shows_its_code() {
    assert_eq!(text(&render("```\nlet x", 20)), ["  let x"]);
}

#[test]
fn words_wider_than_a_line_are_hard_broken() {
    let lines = render("ab abcdefghij", 4);
    assert_eq!(text(&lines), ["ab", "abcd", "efgh", "ij"]);
    let lines = render("🎉🎉🎉", 4);
    assert_eq!(text(&lines), ["🎉🎉", "🎉"]);
    assert_eq!(text(&render("abc", 0)), ["a", "b", "c"]);
}

#[test]
fn chop_splits_by_cells() {
    assert_eq!(chop("abcde", 2), ["ab", "cd", "e"]);
    assert_eq!(chop("🎉a", 1), ["🎉", "a"]);
    assert!(chop("", 3).is_empty());
}
