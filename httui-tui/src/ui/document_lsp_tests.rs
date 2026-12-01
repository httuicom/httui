//! Block cards painted from the raw text plus what `httui-lsp` sent:
//! the same text in both cursor states, token colors on the right
//! cells past multi-byte chars, stale tokens dropped, diagnostics
//! underlined.

use super::*;
use crate::lsp::{Diagnostic, LspHost, Position, Range, SemanticToken, Severity};
use crate::ui::palette;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::style::{Color, Modifier};
use ratatui::Terminal;
use std::collections::HashMap;
use unicode_width::UnicodeWidthChar;

const URI: &str = "file:///v/n.md";
/// `ñ` and `🎉` outside the ref, inside its path, and after it.
const LINE: &str = "GET https://ñ.test/🎉/{{a.ñ🎉}}?q=ñ";

fn md() -> String {
    format!("intro\n\n```http alias=a\n{LINE}\n```\n")
}

/// In UTF-16 units: `🎉` takes two, so `a` is unit 24 but char 23.
fn tokens() -> Vec<SemanticToken> {
    let tok = |start, length, kind: &str| SemanticToken {
        line: 3,
        start,
        length,
        token_type: kind.into(),
        modifiers: Vec::new(),
    };
    vec![
        tok(0, 3, "httui.http_method"),
        tok(24, 1, "httui.alias"),
        tok(26, 3, "httui.ref_path"),
    ]
}

fn seeded(d: &Document) -> LspHost {
    let mut lsp = LspHost::default();
    lsp.seed_text(URI, 1, &d.source_text());
    lsp.seed_tokens(URI, 1, tokens());
    lsp
}

fn block_seg(d: &Document) -> usize {
    d.segments().iter().position(Segment::is_block).unwrap()
}

/// Put the cursor on the request line (`true`) or in the prose.
fn place(d: &mut Document, on_block: bool) {
    let cursor = if on_block {
        Cursor::InBlock {
            segment_idx: block_seg(d),
            offset: "```http alias=a\nGE".chars().count(),
        }
    } else {
        Cursor::InProse {
            segment_idx: 0,
            offset: 0,
        }
    };
    d.set_cursor(cursor);
}

fn paint(d: &Document, lsp: &LspHost, with_cursor: bool) -> Buffer {
    let (w, h) = (60, 12);
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    let names = blocks::ConnectionNames::new();
    let result_tabs = HashMap::new();
    let marks = blocks::source::doc_marks(d, URI, lsp);
    let hints = blocks::CardHints::default();
    let cards = CardInputs {
        names: &names,
        result_tabs: &result_tabs,
        marks: &marks,
        hints: &hints,
    };
    let mut rvt = HashMap::new();
    terminal
        .draw(|f| {
            let area = Rect::new(0, 0, w, h);
            if with_cursor {
                render_document(f, area, d, 0, 0, None, &cards, &mut rvt);
            } else {
                render_document_no_cursor(f, area, d, 0, 0, None, &cards, &mut rvt);
            }
        })
        .unwrap();
    terminal.backend().buffer().clone()
}

/// Row `y` as text, a wide char counted once.
fn row(buf: &Buffer, y: u16) -> String {
    let mut out = String::new();
    let mut x = 0;
    while x < buf.area.width {
        let s = buf[(x, y)].symbol();
        out.push_str(s);
        x += s.chars().next().and_then(|c| c.width()).unwrap_or(1).max(1) as u16;
    }
    out
}

fn line_row(buf: &Buffer, text: &str) -> u16 {
    (0..buf.area.height)
        .find(|&y| row(buf, y).contains(text))
        .unwrap_or_else(|| panic!("no row with {text:?}"))
}

/// Screen column of char `i` of the request line (after the border).
fn x_of(i: usize) -> u16 {
    1 + LINE
        .chars()
        .take(i)
        .map(|c| c.width().unwrap_or(0) as u16)
        .sum::<u16>()
}

fn fg_at(buf: &Buffer, y: u16, i: usize) -> Color {
    buf[(x_of(i), y)].fg
}

#[test]
fn the_request_line_is_painted_as_typed_in_both_cursor_states() {
    let mut d = Document::from_markdown(&md()).unwrap();
    for on_block in [false, true] {
        place(&mut d, on_block);
        let buf = paint(&d, &seeded(&d), true);
        let y = line_row(&buf, LINE);
        let inside = row(&buf, y).trim_end_matches(['│', ' ']).to_string();
        assert_eq!(inside, format!("│{LINE}"), "on={on_block}");
        let fence = (0..12).any(|y| row(&buf, y).contains("```http alias=a"));
        assert_eq!(fence, on_block, "fence header only while selected");
    }
}

#[test]
fn token_colors_land_on_their_chars_past_multi_byte_text() {
    let mut d = Document::from_markdown(&md()).unwrap();
    for on_block in [false, true] {
        place(&mut d, on_block);
        let buf = paint(&d, &seeded(&d), true);
        let y = line_row(&buf, LINE);
        let method = crate::ui::blocks::http_panel::method_color("GET");
        assert_eq!(fg_at(&buf, y, 0), method);
        assert_eq!(fg_at(&buf, y, 2), method);
        assert_ne!(fg_at(&buf, y, 3), method);
        assert_eq!(fg_at(&buf, y, 23), palette::syntax_variable(), "a");
        assert_eq!(
            fg_at(&buf, y, 25),
            palette::syntax_property(),
            "ñ in the path"
        );
        assert_eq!(
            fg_at(&buf, y, 26),
            palette::syntax_property(),
            "🎉 in the path"
        );
        assert_ne!(fg_at(&buf, y, 27), palette::syntax_property(), "}}");
        assert_ne!(
            fg_at(&buf, y, 12),
            palette::syntax_property(),
            "ñ in the host"
        );
        assert_ne!(
            fg_at(&buf, y, 32),
            palette::syntax_property(),
            "ñ after the ref"
        );
        assert!(buf[(x_of(23), y)].modifier.contains(Modifier::BOLD));
    }
}

#[test]
fn without_tokens_the_raw_text_is_plain() {
    let d = Document::from_markdown(&md()).unwrap();
    let buf = paint(&d, &LspHost::default(), true);
    let y = line_row(&buf, LINE);
    assert_eq!(fg_at(&buf, y, 0), Color::Reset);
    assert_eq!(fg_at(&buf, y, 23), Color::Reset);
}

#[test]
fn tokens_of_a_text_that_changed_under_them_are_not_painted() {
    let mut d = Document::from_markdown(&md()).unwrap();
    let lsp = seeded(&d);
    place(&mut d, true);
    d.insert_char_at_cursor('S');
    let buf = paint(&d, &lsp, true);
    let y = line_row(&buf, "GEST https://");
    let method = crate::ui::blocks::http_panel::method_color("GET");
    assert_ne!(
        fg_at(&buf, y, 0),
        method,
        "the method token covers the edit"
    );
    // Unchanged text after the edit keeps its color, one char over.
    assert_eq!(buf[(x_of(24), y)].fg, palette::syntax_variable());

    let mut stale = LspHost::default();
    stale.seed_text(
        URI,
        1,
        &Document::from_markdown(&md()).unwrap().source_text(),
    );
    stale.seed_tokens(URI, 7, tokens());
    let clean = Document::from_markdown(&md()).unwrap();
    let buf = paint(&clean, &stale, true);
    let y = line_row(&buf, LINE);
    assert_eq!(
        fg_at(&buf, y, 0),
        Color::Reset,
        "a version with no text is dropped"
    );
}

#[test]
fn diagnostics_underline_their_range() {
    let d = Document::from_markdown(&md()).unwrap();
    let mut lsp = seeded(&d);
    let range = Range {
        start: Position::new(3, 12),
        end: Position::new(3, 18),
    };
    lsp.seed_diagnostics(
        URI,
        1,
        vec![Diagnostic {
            range,
            severity: Severity::Error,
            message: "bad host".into(),
            source: None,
        }],
    );
    let buf = paint(&d, &lsp, true);
    let y = line_row(&buf, LINE);
    for i in 12..18 {
        let cell = &buf[(x_of(i), y)];
        assert!(cell.modifier.contains(Modifier::UNDERLINED), "char {i}");
        assert_eq!(cell.underline_color, palette::error());
    }
    assert!(!buf[(x_of(11), y)].modifier.contains(Modifier::UNDERLINED));
    assert!(!buf[(x_of(18), y)].modifier.contains(Modifier::UNDERLINED));
}

#[test]
fn a_prompt_over_the_cursor_block_keeps_its_fence_rows() {
    let mut d = Document::from_markdown(&md()).unwrap();
    place(&mut d, true);
    let lsp = seeded(&d);
    let with_caret = paint(&d, &lsp, true);
    let under_prompt = paint(&d, &lsp, false);
    for y in 0..12 {
        assert_eq!(row(&under_prompt, y), row(&with_caret, y), "row {y}");
    }
    assert!(row(&under_prompt, line_row(&under_prompt, LINE) + 1).starts_with("│```"));
}
