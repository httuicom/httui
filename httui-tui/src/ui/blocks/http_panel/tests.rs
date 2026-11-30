use super::response::{content_type_of, http_response_raw_lines, lang_from_content_type, BodyLang};
use super::*;
use crate::buffer::block::{BlockId, ExecutionState};
use crate::ui::blocks::CardHints;
use ratatui::{backend::TestBackend, Terminal};
use serde_json::json;

fn http_block() -> BlockNode {
    BlockNode {
        id: BlockId(0),
        raw: ropey::Rope::new(),
        block_type: "http".into(),
        alias: Some("login".into()),
        display_mode: None,
        params: json!({
            "method": "POST",
            "url": "https://api.test.com/login",
            "params": [],
            "headers": [{"key": "Content-Type", "value": "application/json"}],
            "body": "{\"u\":\"a\"}"
        }),
        state: ExecutionState::Idle,
        cached_result: None,
        result_idx: 0,
    }
}

fn host_block(method: &str, url: &str) -> BlockNode {
    BlockNode {
        id: BlockId(0),
        raw: ropey::Rope::new(),
        block_type: "http".into(),
        alias: Some("a".into()),
        display_mode: None,
        params: json!({
            "method": method,
            "url": url,
            "headers": [],
            "params": [],
            "body": "",
        }),
        state: ExecutionState::Idle,
        cached_result: None,
        result_idx: 0,
    }
}

fn parsed(md: &str) -> BlockNode {
    let doc = crate::buffer::Document::from_markdown(md).unwrap();
    doc.segments()
        .iter()
        .find_map(|s| match s {
            crate::buffer::Segment::Block(b) => Some(b.clone()),
            _ => None,
        })
        .unwrap()
}

/// Rows of `render_http_inner` over a 50×14 area, trailing blanks cut.
fn rows(b: &BlockNode, selected: bool, selected_row: Option<usize>) -> Vec<String> {
    let hints = CardHints::default();
    let view = CardView {
        selected,
        focused: selected,
        selected_row,
        result_tab: crate::app::ResultPanelTab::Result,
        body_left: 0,
        marks: None,
        hints: &hints,
    };
    let mut t = Terminal::new(TestBackend::new(50, 14)).unwrap();
    t.draw(|f| render_http_inner(f, f.area(), b, &view))
        .unwrap();
    let buf = t.backend().buffer().clone();
    (0..14)
        .map(|y| {
            (0..50)
                .map(|x| buf[(x, y)].symbol())
                .collect::<String>()
                .trim_end()
                .to_string()
        })
        .collect()
}

#[test]
fn the_request_paints_as_typed_whether_or_not_the_cursor_is_on_it() {
    let b =
        parsed("```http alias=q\nGET https://x.com/users?page=1\nAccept: */*\n\n{\"a\": 1}\n```\n");
    let typed = [
        "GET https://x.com/users?page=1",
        "Accept: */*",
        "",
        "{\"a\": 1}",
    ];
    let off = rows(&b, false, None);
    assert_eq!(off[..4], typed, "{off:#?}");
    assert_eq!(off[4], "", "no closer off-cursor");
    let on = rows(&b, true, None);
    assert_eq!(on[..4], typed, "{on:#?}");
    assert_eq!(on[4], "```", "closer under the request");
}

#[test]
fn a_cached_response_adds_the_panel_and_its_focus_cue() {
    let mut b = parsed("```http alias=q\nGET https://x.com\n```\n");
    b.cached_result = Some(json!({"status": 200, "body": "hello"}));
    let text = rows(&b, true, Some(0)).join("\n");
    assert!(text.contains("hello"), "{text}");
    assert!(text.contains("<CR>"), "focus hint: {text}");
    let mut t = Terminal::new(TestBackend::new(10, 4)).unwrap();
    let hints = CardHints::default();
    let view = CardView {
        selected: false,
        focused: false,
        selected_row: None,
        result_tab: crate::app::ResultPanelTab::Result,
        body_left: 0,
        marks: None,
        hints: &hints,
    };
    t.draw(|f| render_http_inner(f, Rect::new(0, 0, 0, 0), &b, &view))
        .unwrap();
}

#[test]
fn lang_from_content_type_routes_json_xml_html_and_plain() {
    assert_eq!(
        lang_from_content_type(Some("application/json")),
        BodyLang::Json
    );
    assert_eq!(
        lang_from_content_type(Some("application/json; charset=utf-8")),
        BodyLang::Json
    );
    assert_eq!(
        lang_from_content_type(Some("application/xml")),
        BodyLang::Xml
    );
    assert_eq!(lang_from_content_type(Some("image/svg+xml")), BodyLang::Xml);
    assert_eq!(
        lang_from_content_type(Some("text/html; charset=utf-8")),
        BodyLang::Html
    );
    assert_eq!(lang_from_content_type(Some("text/plain")), BodyLang::Plain);
    assert_eq!(lang_from_content_type(None), BodyLang::Plain);
}

#[test]
fn content_type_of_extracts_case_insensitively() {
    let result = json!({
        "headers": [
            {"key": "X-Trace", "value": "abc"},
            {"key": "content-type", "value": "application/xml"},
        ],
    });
    assert_eq!(
        content_type_of(&result),
        Some("application/xml".to_string())
    );
}

#[test]
fn http_response_raw_lines_paints_status_headers_and_body() {
    let mut b = http_block();
    b.cached_result = Some(json!({
        "status": 200,
        "status_text": "OK",
        "headers": [
            {"key": "Content-Type", "value": "text/plain"},
        ],
        "body": "hello"
    }));
    let lines = http_response_raw_lines(&b);
    let text: String = lines
        .iter()
        .map(|l| l.to_string())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(text.contains("HTTP/1.1 200 OK"));
    assert!(text.contains("Content-Type"));
    assert!(text.contains("hello"));
}

#[test]
fn host_of_extracts_host_with_port_and_strips_path() {
    assert_eq!(
        http_host_of("https://api.x.com:8443/v1/foo"),
        "api.x.com:8443"
    );
    assert_eq!(http_host_of("http://h/"), "h");
    assert_eq!(http_host_of("h.example.com?q=1"), "h.example.com");
    assert_eq!(http_host_of(""), "—");
    assert_eq!(http_host_of("h.example.com#frag"), "h.example.com");
}

#[test]
fn path_of_returns_path_or_slash_for_root() {
    assert_eq!(http_path_of("https://x.com/abc?q=1"), "/abc?q=1");
    assert_eq!(http_path_of("https://x.com"), "/");
    assert_eq!(http_path_of(""), "/");
}

#[test]
fn format_byte_size_chooses_b_kb_mb_gb_units() {
    assert_eq!(format_byte_size(100), "100 B");
    assert!(format_byte_size(2048).ends_with("KB"));
    assert!(format_byte_size(5 * 1024 * 1024).ends_with("MB"));
    assert!(format_byte_size(2u64 * 1024 * 1024 * 1024).ends_with("GB"));
}

#[test]
fn method_color_picks_distinct_colors_per_verb() {
    assert_eq!(method_color("GET"), Color::Green);
    assert_eq!(method_color("POST"), Color::Blue);
    assert_eq!(method_color("PATCH"), Color::Yellow);
    assert_eq!(method_color("DELETE"), Color::Red);
    assert_eq!(method_color("HEAD"), Color::Magenta);
    assert_eq!(method_color("WHO"), Color::Gray);
}

#[test]
fn http_summary_assembles_status_elapsed_and_size() {
    let mut b = http_block();
    b.cached_result = Some(json!({
        "status": 200,
        "status_text": "OK",
        "timing": {"total_ms": 12},
        "size_bytes": 256,
    }));
    assert_eq!(http_summary(&b).unwrap(), "200 OK · 12ms · 256 B");
    b.cached_result = Some(json!({"status": 204}));
    assert_eq!(http_summary(&b).unwrap(), "204");
}

#[test]
fn http_summary_falls_back_to_body_len_when_size_missing() {
    let mut b = http_block();
    b.cached_result = Some(json!({"body": "abcde"}));
    let s = http_summary(&b).unwrap();
    assert!(s.contains("5 B"));
}

#[test]
fn http_summary_returns_none_without_a_usable_result() {
    let mut b = http_block();
    assert!(http_summary(&b).is_none());
    b.cached_result = Some(json!({}));
    assert!(http_summary(&b).is_none());
}

#[test]
fn header_left_spans_includes_alias_method_and_host() {
    let b = host_block("PUT", "https://api.x.com/v1/foo");
    let spans = http_header_left_spans(&b, Style::default());
    let text: String = spans.iter().map(|s| s.content.as_ref()).collect();
    assert!(text.contains("PUT"));
    assert!(text.contains("api.x.com"));
    assert!(text.contains("a")); // alias
}

#[test]
fn footer_parts_carry_the_status_and_ask_for_the_run_hint() {
    let b = host_block("GET", "https://api.x.com/v1");
    let parts = http_footer_spans(&b, Style::default(), Color::Green, "idle");
    let left: String = parts.left.iter().map(|s| s.content.as_ref()).collect();
    assert!(left.contains("GET") && left.contains("idle"), "{left}");
    assert_eq!(parts.left[parts.flex.unwrap()].content, "/v1");
    assert!(parts.right.is_empty());
    assert!(parts.run_hint);
}

#[test]
fn footer_parts_surface_the_summary_and_cached_label() {
    let mut b = host_block("GET", "https://api.x.com/v1");
    b.state = ExecutionState::Cached;
    b.cached_result = Some(json!({"status": 200}));
    let parts = http_footer_spans(&b, Style::default(), Color::Cyan, "ok");
    let right: Vec<&str> = parts.right.iter().map(|s| s.content.as_ref()).collect();
    assert_eq!(right, ["200", "cached"]);
}
