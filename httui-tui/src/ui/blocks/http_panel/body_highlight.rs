//! Per-line JSON / XML / HTML colorers for response bodies. Results
//! aren't part of the note, so the language server never sees them;
//! block source is colored from its semantic tokens instead.

use ratatui::{
    style::{Modifier, Style},
    text::Span,
};

use crate::ui::palette;

/// Cheap per-line XML/HTML highlighter: angle brackets + tag names in
/// cyan, attribute names in yellow, attribute values in green, text
/// content default. Doesn't try to track nesting or quote escapes —
/// enough for an eyeball read.
pub(super) fn highlight_xml_line(line: &str) -> Vec<Span<'static>> {
    let mut spans: Vec<Span<'static>> = Vec::new();
    let bytes = line.as_bytes();
    let mut i = 0usize;
    let punct = Style::default().fg(palette::muted());
    let tag = Style::default().fg(palette::syntax_type());
    let attr = Style::default().fg(palette::syntax_property());
    let val = Style::default().fg(palette::syntax_string());
    while i < bytes.len() {
        if bytes[i] == b'<' {
            spans.push(Span::styled("<".to_string(), punct));
            i += 1;
            if i < bytes.len() && bytes[i] == b'/' {
                spans.push(Span::styled("/".to_string(), punct));
                i += 1;
            }
            let name_start = i;
            while i < bytes.len() && !matches!(bytes[i], b' ' | b'\t' | b'>' | b'/' | b'?' | b'!') {
                i += 1;
            }
            if i > name_start {
                spans.push(Span::styled(line[name_start..i].to_string(), tag));
            }
            while i < bytes.len() && bytes[i] != b'>' {
                if bytes[i] == b' ' || bytes[i] == b'\t' {
                    spans.push(Span::raw((bytes[i] as char).to_string()));
                    i += 1;
                } else if bytes[i] == b'=' {
                    spans.push(Span::styled("=".to_string(), punct));
                    i += 1;
                } else if bytes[i] == b'"' || bytes[i] == b'\'' {
                    let quote = bytes[i];
                    let start = i;
                    i += 1;
                    while i < bytes.len() && bytes[i] != quote {
                        i += 1;
                    }
                    if i < bytes.len() {
                        i += 1;
                    }
                    spans.push(Span::styled(line[start..i].to_string(), val));
                } else {
                    let start = i;
                    while i < bytes.len()
                        && !matches!(bytes[i], b'=' | b' ' | b'\t' | b'>' | b'"' | b'\'')
                    {
                        i += 1;
                    }
                    if i > start {
                        spans.push(Span::styled(line[start..i].to_string(), attr));
                    }
                }
            }
            if i < bytes.len() {
                spans.push(Span::styled(">".to_string(), punct));
                i += 1;
            }
        } else {
            let start = i;
            while i < bytes.len() && bytes[i] != b'<' {
                i += 1;
            }
            if i > start {
                spans.push(Span::raw(line[start..i].to_string()));
            }
        }
    }
    spans
}

/// Tiny JSON-aware lexer: highlights string keys / values, numbers,
/// booleans, nulls, and structural punctuation. Per-line so it
/// composes with ratatui's line-by-line rendering. Strings split
/// across lines (multi-line escape sequences) are rare in
/// pretty-printed JSON; if they happen, the second half just
/// renders default.
pub(crate) fn highlight_json_line(line: &str) -> Vec<Span<'static>> {
    let mut spans: Vec<Span<'static>> = Vec::new();
    let key_style = Style::default().fg(palette::syntax_property());
    let str_style = Style::default().fg(palette::syntax_string());
    let num_style = Style::default().fg(palette::syntax_number());
    let kw_style = Style::default()
        .fg(palette::syntax_keyword())
        .add_modifier(Modifier::BOLD);
    let punct_style = Style::default().fg(palette::muted());

    let bytes = line.as_bytes();
    let mut i = 0usize;
    let mut last_string: Option<String> = None; // tracks key-vs-value context

    while i < bytes.len() {
        let c = bytes[i] as char;
        if c == '"' {
            let start = i;
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                    continue;
                }
                if bytes[i] == b'"' {
                    i += 1;
                    break;
                }
                i += 1;
            }
            let chunk = &line[start..i];
            // Look ahead skipping spaces — `:` after a string means
            // it's a key.
            let mut j = i;
            while j < bytes.len() && (bytes[j] == b' ' || bytes[j] == b'\t') {
                j += 1;
            }
            let is_key = j < bytes.len() && bytes[j] == b':';
            spans.push(Span::styled(
                chunk.to_string(),
                if is_key { key_style } else { str_style },
            ));
            last_string = Some(chunk.to_string());
        } else if c.is_ascii_digit()
            || (c == '-' && i + 1 < bytes.len() && (bytes[i + 1] as char).is_ascii_digit())
        {
            let start = i;
            if c == '-' {
                i += 1;
            }
            while i < bytes.len()
                && ((bytes[i] as char).is_ascii_digit()
                    || bytes[i] == b'.'
                    || bytes[i] == b'e'
                    || bytes[i] == b'E'
                    || bytes[i] == b'+'
                    || bytes[i] == b'-')
            {
                i += 1;
            }
            spans.push(Span::styled(line[start..i].to_string(), num_style));
        } else if line[i..].starts_with("true") {
            spans.push(Span::styled("true".to_string(), kw_style));
            i += 4;
        } else if line[i..].starts_with("false") {
            spans.push(Span::styled("false".to_string(), kw_style));
            i += 5;
        } else if line[i..].starts_with("null") {
            spans.push(Span::styled("null".to_string(), kw_style));
            i += 4;
        } else if matches!(c, '{' | '}' | '[' | ']' | ',' | ':') {
            spans.push(Span::styled(c.to_string(), punct_style));
            i += 1;
        } else {
            let start = i;
            while i < bytes.len() {
                let ch = bytes[i] as char;
                if ch == '"'
                    || ch == '{'
                    || ch == '}'
                    || ch == '['
                    || ch == ']'
                    || ch == ','
                    || ch == ':'
                    || ch.is_ascii_digit()
                    || (ch == '-' && i + 1 < bytes.len() && (bytes[i + 1] as char).is_ascii_digit())
                    || line[i..].starts_with("true")
                    || line[i..].starts_with("false")
                    || line[i..].starts_with("null")
                {
                    break;
                }
                i += 1;
            }
            if i > start {
                spans.push(Span::raw(line[start..i].to_string()));
            }
        }
    }
    let _ = last_string;
    spans
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span_text(spans: &[Span<'static>]) -> String {
        spans.iter().map(|s| s.content.as_ref()).collect()
    }

    #[test]
    fn xml_line_marks_tag_attrs_and_value() {
        let spans = highlight_xml_line(r#"<a href="x" />"#);
        assert_eq!(span_text(&spans), r#"<a href="x" />"#);
    }

    #[test]
    fn json_line_marks_keys_and_values_and_punct() {
        let spans = highlight_json_line("{\"a\": 1, \"b\": true, \"c\": null}");
        let text = span_text(&spans);
        assert!(text.contains("\"a\""));
        assert!(text.contains("\"b\""));
        assert!(text.contains("true"));
        assert!(text.contains("null"));
        assert!(text.contains("1"));
    }

    #[test]
    fn json_colors_follow_the_theme_like_request_tokens() {
        let spans = highlight_json_line("{\"a\": \"s\", \"b\": true}");
        let fg = |text: &str| {
            spans
                .iter()
                .find(|s| s.content == text)
                .and_then(|s| s.style.fg)
        };
        assert_eq!(fg("\"a\""), Some(palette::syntax_property()));
        assert_eq!(fg("\"s\""), Some(palette::syntax_string()));
        assert_eq!(fg("true"), Some(palette::syntax_keyword()));
        assert_eq!(
            crate::ui::blocks::token_style::token_style("boolean", &[], "true").fg,
            fg("true"),
            "a request body literal matches the response body"
        );
    }

    #[test]
    fn json_line_handles_negative_numbers_and_decimals() {
        let spans = highlight_json_line("[1.5, -3.2e2]");
        let text = span_text(&spans);
        assert!(text.contains("1.5"));
        assert!(text.contains("-3.2e2"));
    }

    #[test]
    fn json_line_handles_escaped_quotes_in_strings() {
        let spans = highlight_json_line(r#""he said \"hi\"""#);
        let text = span_text(&spans);
        assert!(text.contains("he said"));
    }

    #[test]
    fn json_line_falls_through_on_unknown_text() {
        let spans = highlight_json_line("plain text only");
        assert_eq!(span_text(&spans), "plain text only");
    }

    #[test]
    fn json_line_recognizes_false_keyword() {
        let spans = highlight_json_line("false");
        assert_eq!(span_text(&spans), "false");
        assert_eq!(
            spans[0].style.add_modifier,
            Style::default().add_modifier(Modifier::BOLD).add_modifier
        );
    }

    #[test]
    fn xml_line_handles_self_closing_tag() {
        let spans = highlight_xml_line(r#"<br/>"#);
        assert_eq!(span_text(&spans).chars().count(), "<br/>".chars().count());
    }

    #[test]
    fn xml_line_handles_close_tag() {
        let spans = highlight_xml_line(r#"</div>"#);
        let text = span_text(&spans);
        assert!(text.contains("/"));
        assert!(text.contains("div"));
    }

    #[test]
    fn xml_line_handles_attr_with_single_quotes() {
        let spans = highlight_xml_line(r#"<a href='x'>"#);
        let text = span_text(&spans);
        assert!(text.contains("href"));
        assert!(text.contains("'x'"));
    }

    #[test]
    fn xml_line_handles_text_content_outside_tags() {
        let spans = highlight_xml_line("hello <b>world</b>");
        let text = span_text(&spans);
        assert!(text.starts_with("hello "));
        assert!(text.contains("world"));
    }
}
