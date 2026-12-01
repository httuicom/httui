use super::*;
use crate::lsp::{Diagnostic, Range, SemanticToken, Severity};
use crate::ui::palette;
use ratatui::style::{Color, Modifier};

const URI: &str = "file:///v/n.md";
const MD: &str = "intro\n\n```http alias=a\nGET https://ñ.test/🎉/{{a.b}}\n```\n";

fn tok(line: u32, start: u32, length: u32, kind: &str) -> SemanticToken {
    SemanticToken {
        line,
        start,
        length,
        token_type: kind.into(),
        modifiers: Vec::new(),
    }
}

fn diag(start: (u32, u32), end: (u32, u32), severity: Severity) -> Diagnostic {
    Diagnostic {
        range: Range {
            start: Position::new(start.0, start.1),
            end: Position::new(end.0, end.1),
        },
        severity,
        message: "m".into(),
        source: None,
    }
}

/// The request line's tokens in UTF-16 columns: `🎉` takes two units,
/// so `a` sits at unit 24 but char 23.
fn request_tokens() -> Vec<SemanticToken> {
    vec![
        tok(0, 0, 5, "keyword"), // prose: no block there
        tok(2, 3, 4, "httui.fence_lang"),
        tok(3, 0, 3, "httui.http_method"),
        tok(3, 24, 1, "httui.alias"),
        tok(3, 26, 1, "httui.ref_path"),
    ]
}

fn doc() -> Document {
    Document::from_markdown(MD).unwrap()
}

fn block_idx(d: &Document) -> usize {
    d.segments().iter().position(Segment::is_block).unwrap()
}

fn host_with(text: &str, tokens: Vec<SemanticToken>) -> LspHost {
    let mut lsp = LspHost::default();
    lsp.seed_text(URI, 1, text);
    lsp.seed_tokens(URI, 1, tokens);
    lsp
}

/// `(text, fg)` runs of raw line `line` of the block.
fn runs(d: &Document, marks: &DocMarks, line: usize) -> Vec<(String, Option<Color>)> {
    let Segment::Block(b) = &d.segments()[block_idx(d)] else {
        unreachable!()
    };
    let text = line_text(&b.raw, line);
    source_line(marks.get(&block_idx(d)), line, &text, Style::default())
        .spans
        .iter()
        .map(|s| (s.content.to_string(), s.style.fg))
        .collect()
}

fn owned(runs: &[(&str, Option<Color>)]) -> Vec<(String, Option<Color>)> {
    runs.iter().map(|(t, c)| (t.to_string(), *c)).collect()
}

#[test]
fn tokens_land_on_the_right_chars_past_multi_byte_text() {
    let d = doc();
    let marks = doc_marks(&d, URI, &host_with(&d.source_text(), request_tokens()));
    let method = Some(super::super::http_panel::method_color("GET"));
    assert_eq!(
        runs(&d, &marks, 1),
        owned(&[
            ("GET", method),
            (" https://ñ.test/🎉/{{", None),
            ("a", Some(palette::syntax_variable())),
            (".", None),
            ("b", Some(palette::syntax_property())),
            ("}}", None),
        ])
    );
    assert_eq!(runs(&d, &marks, 0)[1].1, Some(palette::syntax_keyword()));
    assert_eq!(marks.len(), 1, "the prose token marks nothing");
}

#[test]
fn nothing_sent_means_no_marks() {
    let d = doc();
    assert!(doc_marks(&d, URI, &LspHost::default()).is_empty());
    let mut lsp = host_with(&d.source_text(), request_tokens());
    lsp.seed_tokens(URI, 99, request_tokens());
    assert!(
        doc_marks(&d, URI, &lsp).is_empty(),
        "a version whose text is gone is dropped"
    );
}

#[test]
fn an_edit_elsewhere_shifts_the_tokens_with_their_text() {
    let mut d = doc();
    let lsp = host_with(&d.source_text(), request_tokens());
    d.insert_text_in_segment(0, 0, "new ");
    let marks = doc_marks(&d, URI, &lsp);
    assert_eq!(
        runs(&d, &marks, 1)[2],
        ("a".into(), Some(palette::syntax_variable()))
    );
}

#[test]
fn tokens_touching_the_edit_are_dropped_and_the_rest_kept() {
    let mut d = doc();
    let lsp = host_with(&d.source_text(), request_tokens());
    let seg = block_idx(&d);
    // Inside `GET`: the method token now covers changed text.
    d.set_cursor(crate::buffer::Cursor::InBlock {
        segment_idx: seg,
        offset: "```http alias=a\nGE".chars().count(),
    });
    d.insert_char_at_cursor('S');
    let marks = doc_marks(&d, URI, &lsp);
    let line = runs(&d, &marks, 1);
    assert_eq!(line[0], ("GEST https://ñ.test/🎉/{{".into(), None));
    assert_eq!(line[1], ("a".into(), Some(palette::syntax_variable())));
    assert_eq!(runs(&d, &marks, 0)[1].1, Some(palette::syntax_keyword()));
}

#[test]
fn diagnostics_underline_their_range_by_severity_across_lines() {
    let d = doc();
    let mut lsp = host_with(&d.source_text(), Vec::new());
    lsp.seed_diagnostics(
        URI,
        1,
        vec![
            diag((3, 12), (3, 18), Severity::Error),
            diag((3, 12), (3, 14), Severity::Hint),
            diag((2, 8), (3, 3), Severity::Warning),
            diag((4, 0), (4, 0), Severity::Information),
            diag((0, 0), (0, 3), Severity::Error),
        ],
    );
    let marks = doc_marks(&d, URI, &lsp);
    let seg = block_idx(&d);
    let Segment::Block(b) = &d.segments()[seg] else {
        unreachable!()
    };
    let underline = |line: usize, col: usize| -> Option<Color> {
        let text = line_text(&b.raw, line);
        let l = source_line(marks.get(&seg), line, &text, Style::default());
        let mut at = 0;
        for s in &l.spans {
            let n = s.content.chars().count();
            if col < at + n {
                return s
                    .style
                    .add_modifier
                    .contains(Modifier::UNDERLINED)
                    .then(|| s.style.underline_color.unwrap());
            }
            at += n;
        }
        None
    };
    assert_eq!(
        underline(1, 12),
        Some(palette::error()),
        "ñ, error over hint"
    );
    assert_eq!(underline(1, 17), Some(palette::error()));
    assert_eq!(underline(1, 18), None);
    assert_eq!(underline(0, 8), Some(palette::amber()), "fence line");
    assert_eq!(underline(1, 2), Some(palette::amber()), "next line");
    assert_eq!(underline(1, 3), None);
    assert_eq!(
        underline(2, 0),
        Some(palette::accent()),
        "empty range marks a char"
    );
}

#[test]
fn raw_line_helpers_follow_the_layout() {
    let raw = Rope::from_str("```sh\r\nls\r\n\r\n```\n");
    assert_eq!(body_lines(&raw), ["ls", ""]);
    assert_eq!(closer_line(&raw), Some(3));
    assert_eq!(line_text(&raw, 3), "```");
    let bare = Rope::from_str("```sh");
    assert!(body_lines(&bare).is_empty());
    assert_eq!(closer_line(&bare), None);
}

#[test]
fn an_unmarked_line_is_one_span_in_the_base_style() {
    let base = Style::default().fg(Color::Red);
    let l = source_line(None, 0, "plain", base);
    assert_eq!(l.spans.len(), 1);
    assert_eq!(l.spans[0].style, base);
    let mut m = BlockMarks::default();
    m.push(0, 0, 1, Style::default().fg(Color::Blue));
    assert!(source_line(Some(&m), 0, "", base).spans.is_empty());
}

#[test]
fn a_windowed_line_shifts_its_marks() {
    let mut m = BlockMarks::default();
    m.push(0, 3, 5, Style::default().fg(Color::Blue));
    let l = source_line_from(Some(&m), 0, 2, "cdefg", Style::default());
    let runs: Vec<_> = l
        .spans
        .iter()
        .map(|s| (s.content.to_string(), s.style.fg))
        .collect();
    assert_eq!(
        runs,
        [
            ("c".to_string(), None),
            ("de".to_string(), Some(Color::Blue)),
            ("fg".to_string(), None)
        ]
    );
}
