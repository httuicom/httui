use super::*;
use crate::lsp::Range;
use ratatui::backend::TestBackend;
use ratatui::Terminal;
use serde_json::json;

const URI: &str = "file:///v/n.md#blocks";
const NOTE: &str = "```http alias=login\nPOST https://x.test/login\n```\n\n\
```http alias=me\nGET https://x.test/users/{{login.response.body.id}}\n\
X-Session: {{login.response.body.session}}\n```\n\n\
```shell alias=s\necho {{login}} {{login.response.body.id}}\n```\n";

/// Range of the `n`-th `{{login` alias token of `text`, as the server
/// sends it.
fn alias_range(text: &str, n: usize) -> Range {
    let idx = crate::lsp::LineIndex::new(text);
    let byte = text.match_indices("{{login").nth(n).unwrap().0 + 2;
    let start = text[..byte].chars().count();
    Range {
        start: idx.position_of(start),
        end: idx.position_of(start + "login".len()),
    }
}

fn doc() -> (String, BlocksDoc) {
    let doc = BlocksDoc::build(NOTE, 0, "http", None, None).unwrap();
    (URI.to_string(), doc)
}

fn host(text: &str, ranges: Vec<Range>) -> LspHost {
    let mut lsp = LspHost::default();
    lsp.seed_text(URI, 1, text);
    lsp.seed_references(URI, 1, ranges);
    lsp
}

fn parsed_with_json(json: Option<serde_json::Value>) -> ParsedView {
    let mut v = ParsedView::empty();
    v.cached_json = json;
    v
}

#[test]
fn consumers_group_by_path_on_their_note_lines() {
    let source = doc();
    let ranges = (0..4).map(|n| alias_range(NOTE, n)).collect();
    let lsp = host(NOTE, ranges);
    let parsed = parsed_with_json(Some(json!({"body": {"id": "usr_1", "session": "s"}})));
    let lines = compute_footer_lines(Some(&source), &lsp, &parsed);
    let got: Vec<(&str, Option<&str>, &[usize])> = lines
        .iter()
        .map(|l| (l.path.as_str(), l.value.as_deref(), l.consumers.as_slice()))
        .collect();
    assert_eq!(
        got,
        [
            ("", Some(r#"{"body":{"id":"usr_1","session":…"#), &[11][..]),
            ("response.body.id", Some("usr_1"), &[6, 11][..]),
            ("response.body.session", Some("s"), &[7][..]),
        ]
    );
}

#[test]
fn a_draft_that_grows_the_block_keeps_disk_line_numbers() {
    let mut draft = httui_core::blocks::parse_blocks(NOTE).remove(0);
    draft.params["headers"] = json!([{"key": "A", "value": "1"}, {"key": "B", "value": "2"}]);
    let doc = BlocksDoc::build(NOTE, 0, "http", Some(&draft), None).unwrap();
    let lsp = host(&doc.text, vec![alias_range(&doc.text, 0)]);
    let source = (URI.to_string(), doc);
    let lines = compute_footer_lines(Some(&source), &lsp, &ParsedView::empty());
    assert_eq!(
        lines[0].consumers,
        [6],
        "the line on disk, not in the draft"
    );
}

#[test]
fn stale_or_missing_replies_show_nothing() {
    let source = doc();
    let empty = ParsedView::empty();
    assert!(compute_footer_lines(None, &LspHost::default(), &empty).is_empty());
    assert!(compute_footer_lines(Some(&source), &LspHost::default(), &empty).is_empty());
    let mut lsp = LspHost::default();
    lsp.seed_references(URI, 4, vec![alias_range(NOTE, 0)]);
    assert!(
        compute_footer_lines(Some(&source), &lsp, &empty).is_empty(),
        "its text is gone"
    );
}

#[test]
fn references_about_another_alias_show_nothing() {
    let source = doc();
    let mut lsp = host(NOTE, vec![alias_range(NOTE, 0)]);
    let empty = ParsedView::empty();
    assert!(!compute_footer_lines(Some(&source), &lsp, &empty).is_empty());
    // The pane moved to a block whose document text is the same.
    lsp.seed_reference_anchor(URI, NOTE.find("alias=me").unwrap() + 6);
    assert!(compute_footer_lines(Some(&source), &lsp, &empty).is_empty());
}

#[test]
fn references_after_an_edit_shift_with_their_text() {
    let old = NOTE.replace(
        "{{login.response.body.id}}\nX",
        "{{login.response.body.id}}\n\nX",
    );
    let lsp = host(&old, vec![alias_range(&old, 0), alias_range(&old, 1)]);
    let source = doc();
    let lines = compute_footer_lines(Some(&source), &lsp, &ParsedView::empty());
    let all: Vec<usize> = lines.iter().flat_map(|l| l.consumers.clone()).collect();
    assert_eq!(all, [6, 7], "the later ref shifted back a line");
}

#[test]
fn caps_paths_at_three() {
    let note = "```http alias=a\nGET https://x\n```\n\n```shell\necho {{a.p1}} {{a.p2}} {{a.p3}} {{a.p4}}\n```\n";
    let doc = BlocksDoc::build(note, 0, "http", None, None).unwrap();
    let ranges = (0..4)
        .map(|n| {
            let idx = crate::lsp::LineIndex::new(note);
            let byte = note.match_indices("{{a.").nth(n).unwrap().0 + 2;
            let start = note[..byte].chars().count();
            Range {
                start: idx.position_of(start),
                end: idx.position_of(start + 1),
            }
        })
        .collect();
    let lsp = host(note, ranges);
    let source = (URI.to_string(), doc);
    let lines = compute_footer_lines(Some(&source), &lsp, &ParsedView::empty());
    assert_eq!(lines.len(), MAX_PATHS);
    assert_eq!(lines[0].path, "p1");
}

#[test]
fn consumer_reads_the_path_after_the_alias() {
    let text = "x {{a.b.c}} {{a}}\n{{a.d e}}";
    assert_eq!(consumer(text, 4, 5), (0, "b.c".to_string()));
    assert_eq!(consumer(text, 14, 15), (0, String::new()));
    assert_eq!(consumer(text, 20, 21), (1, "d".to_string()));
}

#[test]
fn resolve_value_navigates_dot_path() {
    let json = json!({"body": {"id": "abc", "n": 7}});
    assert_eq!(resolve_value(Some(&json), "body.id"), Some("abc".into()));
    assert_eq!(resolve_value(Some(&json), "body.n"), Some("7".into()));
    assert_eq!(
        resolve_value(Some(&json), "response.body.id"),
        Some("abc".into())
    );
    assert_eq!(resolve_value(Some(&json), "missing"), None);
    assert_eq!(resolve_value(Some(&json), "responses"), None);
    assert_eq!(resolve_value(None, "body"), None);
    assert_eq!(resolve_value(Some(&json!(null)), ""), Some("null".into()));
}

#[test]
fn resolve_value_truncates_long_strings() {
    let long = "x".repeat(VALUE_MAX_CHARS + 20);
    let json = json!({"v": long});
    let v = resolve_value(Some(&json), "v").unwrap();
    assert!(v.ends_with('…'));
    assert_eq!(v.chars().count(), VALUE_MAX_CHARS + 1);
}

fn render(lines: &[UsageLine], w: u16, h: u16) -> String {
    let backend = TestBackend::new(w, h);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal
        .draw(|f| {
            render_block_usage_footer(f, ratatui::layout::Rect::new(0, 0, w, h), lines);
        })
        .unwrap();
    let buf = terminal.backend().buffer().clone();
    (0..h)
        .map(|y| {
            let line: String = (0..w)
                .map(|x| buf.cell((x, y)).unwrap().symbol().to_string())
                .collect();
            line.trim_end().to_string()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn renders_arrow_path_value_and_consumer_lines() {
    let lines = vec![UsageLine {
        path: "body.id".into(),
        value: Some("usr_abc123".into()),
        consumers: vec![5, 12],
    }];
    let text = render(&lines, 80, 1);
    assert_eq!(text, "↓ body.id = usr_abc123 used by L5 · L12");
}

#[test]
fn renders_plus_more_when_consumers_exceed_cap() {
    let lines = vec![UsageLine {
        path: String::new(),
        value: None,
        consumers: (1..=5).collect(),
    }];
    let text = render(&lines, 80, 1);
    assert_eq!(text, "↓  used by L1 · L2 · L3 · +2 more");
}

#[test]
fn empty_lines_paints_nothing() {
    assert_eq!(render(&[], 40, 1).trim(), "");
    let lines = vec![UsageLine {
        path: "p".into(),
        value: None,
        consumers: vec![1],
    }];
    assert_eq!(render(&lines, 40, 0), "");
}
