use super::*;
use crate::buffer::Document;
use ratatui::{backend::TestBackend, Terminal};
use serde_json::json;

fn shell_block(md: &str) -> BlockNode {
    let doc = Document::from_markdown(md).unwrap();
    doc.segments()
        .iter()
        .find_map(|s| match s {
            crate::buffer::Segment::Block(b) => Some(b.clone()),
            _ => None,
        })
        .expect("a block")
}

fn text(spans: &[Span<'_>]) -> String {
    spans.iter().map(|s| s.content.as_ref()).collect()
}

fn draw(b: &BlockNode, selected: bool, tab: crate::app::ResultPanelTab) -> String {
    let mut t = Terminal::new(TestBackend::new(60, 16)).unwrap();
    t.draw(|f| render_shell_inner(f, f.area(), b, tab, selected, false, 0))
        .unwrap();
    let buf = t.backend().buffer().clone();
    (0..16)
        .map(|y| {
            (0..60)
                .map(|x| buf[(x, y)].symbol().to_string())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn the_header_names_the_block_and_its_cwd_or_warns() {
    let bg = Style::default();
    let b = shell_block("```shell alias=pods cwd=~/infra\nkubectl get pods\n```\n");
    let spans = shell_header_left_spans(&b, bg);
    assert_eq!(text(&spans), "  SH   pods  ~/infra");
    let bare = shell_block("```shell\nls\n```\n");
    let spans = shell_header_left_spans(&bare, bg);
    assert!(text(&spans).contains("—"));
    assert!(text(&spans).ends_with("cwd= required"));
    assert_eq!(spans.last().unwrap().style.fg, Some(palette::amber()));
}

#[test]
fn the_footer_reads_the_state_and_the_last_run() {
    let bg = Style::default();
    let mut b = shell_block("```shell cwd=.\nls\n```\n");
    let (left, right) = shell_footer_spans(&b, bg, Color::Green);
    assert!(text(&left).contains("ready"));
    assert_eq!(text(&right), "press `r` to run ");
    b.state = ExecutionState::Success;
    b.cached_result = Some(json!({"exit_code": 0, "duration_ms": 7}));
    let (left, right) = shell_footer_spans(&b, bg, Color::Green);
    assert!(text(&left).contains("done"));
    assert_eq!(text(&right), "exit 0 · 7ms ");
    assert_eq!(right[0].style.fg, Some(palette::success()));
    b.state = ExecutionState::Error("exit 1".into());
    b.cached_result = Some(json!({"exit_code": 1}));
    let (left, right) = shell_footer_spans(&b, bg, Color::Red);
    assert!(text(&left).contains("failed"));
    assert_eq!(right[0].style.fg, Some(palette::error()));
    b.state = ExecutionState::Running;
    b.cached_result = Some(json!({"running": true}));
    let (left, right) = shell_footer_spans(&b, bg, Color::Yellow);
    assert!(text(&left).contains("running"));
    assert_eq!(text(&right), "press `r` to run ");
}

#[test]
fn the_card_shows_the_command_then_the_output_tabs() {
    let mut b = shell_block("```shell alias=a cwd=.\n# list\nls {{DIR}}\n```\n");
    let idle = draw(&b, false, crate::app::ResultPanelTab::Result);
    assert!(idle.contains("# list") && idle.contains("ls"), "{idle}");
    assert!(!idle.contains("Output"), "no panel before a run:\n{idle}");
    b.cached_result = Some(json!({"stdout": "file-a\n", "stderr": "", "raw": "file-a\n"}));
    let done = draw(&b, true, crate::app::ResultPanelTab::Result);
    assert!(
        done.lines().any(|l| l.trim() == "```"),
        "closer shown while selected:\n{done}"
    );
    assert!(done.contains("Output") && done.contains("Stderr") && done.contains("Raw"));
    assert!(done.contains("file-a"), "{done}");
    let empty = shell_block("```shell cwd=.\n```\n");
    assert!(draw(&empty, false, crate::app::ResultPanelTab::Result).contains("(empty command)"));
}

#[test]
fn a_zero_sized_area_paints_nothing() {
    let b = shell_block("```shell cwd=.\nls\n```\n");
    let mut t = Terminal::new(TestBackend::new(10, 4)).unwrap();
    t.draw(|f| {
        render_shell_inner(
            f,
            Rect::new(0, 0, 0, 0),
            &b,
            crate::app::ResultPanelTab::Result,
            false,
            false,
            0,
        )
    })
    .unwrap();
}
