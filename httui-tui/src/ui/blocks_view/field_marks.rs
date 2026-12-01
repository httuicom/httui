//! Styles over the fields of a BLOCKS card: the semantic tokens and
//! diagnostics `httui-lsp` sent for the pane's document (see
//! [`crate::lsp::blocks`]), cut per field and per field line.

use ratatui::style::Style;
use ratatui::text::Line;

use crate::app::EditField;
use crate::lsp::blocks_doc::BlocksDoc;
use crate::lsp::LspHost;
use crate::ui::blocks::source::{mapped_ranges, source_line_from, BlockMarks};

#[derive(Debug, Default, Clone, PartialEq)]
pub(crate) struct FieldMarks {
    fields: Vec<(EditField, BlockMarks)>,
}

impl FieldMarks {
    /// The marks of every field of `doc`, synced as `uri`, from what
    /// the server sent for that URI.
    pub(crate) fn of(doc: &BlocksDoc, uri: &str, lsp: &LspHost) -> Self {
        let ranges = mapped_ranges(lsp, uri, &doc.text);
        let mut fields = Vec::new();
        if ranges.is_empty() {
            return Self { fields };
        }
        for (field, span, text) in doc.fields() {
            let starts = line_starts(text);
            let mut marks = BlockMarks::default();
            for (a, b, kind) in &ranges {
                let (from, to) = ((*a).max(span.start), (*b).min(span.end));
                if from >= to {
                    continue;
                }
                let (from, to) = (from - span.start, to - span.start);
                let style = kind.style(&chars(text, from, to));
                for (line, &start) in starts.iter().enumerate() {
                    let end = starts.get(line + 1).map_or(span.len(), |next| next - 1);
                    let (s, e) = (from.max(start), to.min(end));
                    if s < e {
                        marks.push(line, s - start, e - start, style);
                    }
                }
            }
            fields.push((field.clone(), marks));
        }
        Self { fields }
    }

    pub(crate) fn get(&self, field: &EditField) -> Option<&BlockMarks> {
        self.fields.iter().find(|(f, _)| f == field).map(|(_, m)| m)
    }

    /// Line `line` of `field`, whose text from char `skip` on is `text`,
    /// in `base` with the field's marks over it.
    pub(crate) fn line(
        &self,
        field: &EditField,
        line: usize,
        skip: usize,
        text: &str,
        base: Style,
    ) -> Line<'static> {
        source_line_from(self.get(field), line, skip, text, base)
    }
}

/// Char offset where each line of `text` starts.
fn line_starts(text: &str) -> Vec<usize> {
    let mut starts = vec![0];
    starts.extend(
        text.chars()
            .enumerate()
            .filter(|(_, c)| *c == '\n')
            .map(|(i, _)| i + 1),
    );
    starts
}

fn chars(text: &str, from: usize, to: usize) -> String {
    text.chars().skip(from).take(to - from).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lsp::{Diagnostic, Position, Range, SemanticToken, Severity};
    use crate::ui::palette;
    use ratatui::style::{Color, Modifier};

    const URI: &str = "file:///v/n.md#blocks";
    const NOTE: &str = "```db-sqlite alias=q\nSELECT 1,\n  {{a.b}}\n```\n";

    fn tok(line: u32, start: u32, length: u32, kind: &str) -> SemanticToken {
        SemanticToken {
            line,
            start,
            length,
            token_type: kind.into(),
            modifiers: Vec::new(),
        }
    }

    fn fg_runs(marks: &FieldMarks, line: usize, text: &str) -> Vec<(String, Option<Color>)> {
        marks
            .line(&EditField::DbQuery, line, 0, text, Style::default())
            .spans
            .iter()
            .map(|s| (s.content.to_string(), s.style.fg))
            .collect()
    }

    fn doc() -> BlocksDoc {
        BlocksDoc::build(NOTE, 0, "db-sqlite", None, None).unwrap()
    }

    #[test]
    fn tokens_split_per_field_line() {
        let doc = doc();
        let mut lsp = LspHost::default();
        lsp.seed_text(URI, 1, &doc.text);
        lsp.seed_tokens(
            URI,
            1,
            vec![
                tok(0, 3, 9, "httui.fence_lang"),
                tok(1, 0, 6, "httui.sql_keyword"),
                tok(2, 4, 1, "httui.alias"),
                tok(2, 6, 1, "httui.ref_path"),
            ],
        );
        let marks = FieldMarks::of(&doc, URI, &lsp);
        assert_eq!(
            fg_runs(&marks, 0, "SELECT 1,"),
            [
                ("SELECT".to_string(), Some(palette::syntax_keyword())),
                (" 1,".to_string(), None)
            ]
        );
        assert_eq!(
            fg_runs(&marks, 1, "  {{a.b}}"),
            [
                ("  {{".to_string(), None),
                ("a".to_string(), Some(palette::syntax_variable())),
                (".".to_string(), None),
                ("b".to_string(), Some(palette::syntax_property())),
                ("}}".to_string(), None),
            ]
        );
        assert!(marks.get(&EditField::HttpUrl).is_none());
    }

    #[test]
    fn a_diagnostic_across_lines_underlines_both_parts() {
        let doc = doc();
        let mut lsp = LspHost::default();
        lsp.seed_text(URI, 3, &doc.text);
        lsp.seed_diagnostics(
            URI,
            3,
            vec![Diagnostic {
                range: Range {
                    start: Position::new(1, 7),
                    end: Position::new(2, 3),
                },
                severity: Severity::Error,
                message: "m".into(),
                source: None,
            }],
        );
        let marks = FieldMarks::of(&doc, URI, &lsp);
        let line = marks.line(&EditField::DbQuery, 1, 0, "  {{a.b}}", Style::default());
        let first = &line.spans[0];
        assert_eq!(first.content, "  {");
        assert!(first.style.add_modifier.contains(Modifier::UNDERLINED));
        assert_eq!(first.style.underline_color, Some(palette::error()));
        let top = marks.line(&EditField::DbQuery, 0, 0, "SELECT 1,", Style::default());
        assert_eq!(top.spans[1].content, "1,");
    }

    #[test]
    fn nothing_sent_marks_nothing() {
        let doc = doc();
        let marks = FieldMarks::of(&doc, URI, &LspHost::default());
        assert_eq!(marks, FieldMarks::default());
        assert_eq!(fg_runs(&marks, 0, "SELECT 1,").len(), 1);
    }
}
