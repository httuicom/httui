//! SQL lexer for the BLOCKS view's query field. DOC cards color block
//! source from `httui-lsp` semantic tokens instead.
//!
//! A flat byte-level lexer: keywords, strings, numbers and `--`
//! comments. Stateless across lines (multi-line strings and `/* */`
//! are not tracked).

use ratatui::{
    style::{Color, Modifier, Style},
    text::Span,
};

/// Highlight an entire SQL document. Returns one `Vec<Span>` per
/// source line, in the same order as `query.lines()`. Empty / blank
/// queries yield a single empty line so the renderer still has
/// something to draw.
pub fn highlight(query: &str) -> Vec<Vec<Span<'static>>> {
    let bytes = query.as_bytes();
    let line_starts = compute_line_starts(query);
    let spans = lex(query);

    let mut out: Vec<Vec<Span<'static>>> = Vec::new();
    for line_idx in 0..line_starts.len() {
        let line_start = line_starts[line_idx];
        let line_end = line_starts
            .get(line_idx + 1)
            .copied()
            .unwrap_or(bytes.len());
        // Trim the trailing newline so the span doesn't emit an extra
        // blank cell at end-of-line.
        let content_end = if line_end > line_start && bytes.get(line_end - 1) == Some(&b'\n') {
            line_end - 1
        } else {
            line_end
        };
        out.push(line_spans(bytes, line_start, content_end, &spans));
    }
    out
}

#[derive(Debug, Clone, Copy)]
struct StyledSpan {
    start: usize,
    end: usize,
    style: Style,
}

/// Styled byte ranges in source order.
fn lex(query: &str) -> Vec<StyledSpan> {
    let kw = Style::default()
        .fg(Color::Cyan)
        .add_modifier(Modifier::BOLD);
    let string = Style::default().fg(Color::Yellow);
    let number = Style::default().fg(Color::LightBlue);
    let comment = Style::default()
        .fg(Color::DarkGray)
        .add_modifier(Modifier::ITALIC);
    let bytes = query.as_bytes();
    let mut out: Vec<StyledSpan> = Vec::new();
    let mut push = |start, end, style| out.push(StyledSpan { start, end, style });
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        let start = i;
        if b == b'-' && bytes.get(i + 1) == Some(&b'-') {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            push(start, i, comment);
        } else if b == b'\'' || b == b'"' {
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b {
                    // A doubled quote is an escaped one.
                    if bytes.get(i + 1) == Some(&b) {
                        i += 2;
                        continue;
                    }
                    i += 1;
                    break;
                }
                if bytes[i] == b'\n' {
                    break;
                }
                i += 1;
            }
            push(start, i, string);
        } else if b.is_ascii_digit() {
            while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
                i += 1;
            }
            push(start, i, number);
        } else if b.is_ascii_alphabetic() || b == b'_' {
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            if is_keyword(&query[start..i]) {
                push(start, i, kw);
            }
        } else {
            i += 1;
        }
    }
    out
}

/// A SQL reserved word, in any case.
fn is_keyword(word: &str) -> bool {
    if word.is_empty() || word.len() > 16 || !word.chars().all(|c| c.is_ascii_alphabetic()) {
        return false;
    }
    KEYWORDS.contains(&word.to_ascii_uppercase().as_str())
}

const KEYWORDS: &[&str] = &[
    "SELECT",
    "FROM",
    "WHERE",
    "JOIN",
    "INNER",
    "OUTER",
    "LEFT",
    "RIGHT",
    "FULL",
    "CROSS",
    "ON",
    "USING",
    "AND",
    "OR",
    "NOT",
    "IN",
    "BETWEEN",
    "LIKE",
    "ILIKE",
    "IS",
    "NULL",
    "AS",
    "ORDER",
    "BY",
    "GROUP",
    "HAVING",
    "LIMIT",
    "OFFSET",
    "INSERT",
    "INTO",
    "VALUES",
    "UPDATE",
    "SET",
    "DELETE",
    "CREATE",
    "TABLE",
    "INDEX",
    "VIEW",
    "DROP",
    "ALTER",
    "ADD",
    "COLUMN",
    "PRIMARY",
    "KEY",
    "FOREIGN",
    "REFERENCES",
    "CONSTRAINT",
    "UNIQUE",
    "CHECK",
    "DEFAULT",
    "BEGIN",
    "COMMIT",
    "ROLLBACK",
    "TRANSACTION",
    "IF",
    "EXISTS",
    "CASE",
    "WHEN",
    "THEN",
    "ELSE",
    "END",
    "UNION",
    "ALL",
    "DISTINCT",
    "WITH",
    "RETURNING",
    "RECURSIVE",
    "EXCEPT",
    "INTERSECT",
    "ASC",
    "DESC",
    "TRUE",
    "FALSE",
    "EXPLAIN",
    "ANALYZE",
    "VACUUM",
    "PRAGMA",
    "TEMP",
    "TEMPORARY",
    "BOOLEAN",
    "INTEGER",
    "BIGINT",
    "SMALLINT",
    "DECIMAL",
    "NUMERIC",
    "VARCHAR",
    "CHAR",
    "TEXT",
    "DATE",
    "TIME",
    "TIMESTAMP",
    "INTERVAL",
    "AUTOINCREMENT",
    "SERIAL",
];

/// Byte index of the first char of each line in `s`. Index 0 is
/// always present (start of doc); indices after match the byte
/// following each `\n`.
fn compute_line_starts(s: &str) -> Vec<usize> {
    let mut out = vec![0usize];
    for (i, b) in s.bytes().enumerate() {
        if b == b'\n' {
            out.push(i + 1);
        }
    }
    out
}

/// The spans of one source line: styled ranges intersected with it,
/// plain text in between.
fn line_spans(
    bytes: &[u8],
    line_start: usize,
    line_end: usize,
    spans: &[StyledSpan],
) -> Vec<Span<'static>> {
    let mut out: Vec<Span<'static>> = Vec::new();
    let text = |a: usize, b: usize| String::from_utf8_lossy(&bytes[a..b]).into_owned();
    let mut cursor = line_start;
    for sp in spans {
        if sp.end <= cursor {
            continue;
        }
        if sp.start >= line_end {
            break;
        }
        let s_start = sp.start.max(cursor);
        let s_end = sp.end.min(line_end);
        if s_start > cursor {
            out.push(Span::raw(text(cursor, s_start)));
        }
        out.push(Span::styled(text(s_start, s_end), sp.style));
        cursor = s_end;
    }
    if cursor < line_end {
        out.push(Span::raw(text(cursor, line_end)));
    }
    if out.is_empty() {
        out.push(Span::raw(""));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn styled(lines: &[Vec<Span<'static>>], text: &str) -> Style {
        lines
            .iter()
            .flatten()
            .find(|s| s.content == text)
            .unwrap_or_else(|| panic!("no span {text:?} in {lines:?}"))
            .style
    }

    #[test]
    fn keywords_strings_numbers_and_comments_are_styled() {
        let lines = highlight("select 'it''s', 4.2 -- note\nFROM t");
        assert_eq!(lines.len(), 2);
        let kw = styled(&lines, "select");
        assert_eq!(kw.fg, Some(Color::Cyan));
        assert!(kw.add_modifier.contains(Modifier::BOLD));
        assert_eq!(styled(&lines, "'it''s'").fg, Some(Color::Yellow));
        assert_eq!(styled(&lines, "4.2").fg, Some(Color::LightBlue));
        assert!(styled(&lines, "-- note")
            .add_modifier
            .contains(Modifier::ITALIC));
        assert_eq!(styled(&lines, " t").fg, None, "identifiers stay plain");
    }

    #[test]
    fn an_unterminated_string_stops_at_the_line_end() {
        let lines = highlight("'open\nSELECT");
        assert_eq!(styled(&lines, "'open").fg, Some(Color::Yellow));
        assert_eq!(styled(&lines, "SELECT").fg, Some(Color::Cyan));
    }

    #[test]
    fn empty_query_yields_one_empty_line() {
        let lines = highlight("");
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0][0].content, "");
        assert!(!is_keyword("averyveryverylongword"));
    }

    #[test]
    fn multiline_query_splits_by_lines() {
        let lines = highlight("SELECT *\nFROM users\n");
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[1][0].content, "FROM");
    }
}
