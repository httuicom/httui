//! `{{ref}}` placeholders as chips in the BLOCKS view's fields. DOC
//! cards color refs from `httui-lsp` semantic tokens instead.

use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Span;

pub(crate) fn ref_style() -> Style {
    Style::default()
        .fg(Color::Cyan)
        .add_modifier(Modifier::BOLD)
}

/// `text` split into plain runs and `{{…}}` chips.
pub(crate) fn highlight_refs(text: &str) -> Vec<Span<'static>> {
    let mut spans: Vec<Span<'static>> = Vec::new();
    let mut plain_from = 0;
    for (start, end) in ref_ranges(text) {
        if start > plain_from {
            spans.push(Span::raw(text[plain_from..start].to_string()));
        }
        spans.push(Span::styled(text[start..end].to_string(), ref_style()));
        plain_from = end;
    }
    if plain_from < text.len() || spans.is_empty() {
        spans.push(Span::raw(text[plain_from..].to_string()));
    }
    spans
}

/// Stamp the ref chips over already-styled `spans` of one line. A
/// lexer can split `{{a.0.b}}` into several spans (digits styled as
/// numbers), so refs are found on the joined line and laid over the
/// per-byte styles positionally.
pub(crate) fn overlay_refs_on_spans(spans: Vec<Span<'static>>) -> Vec<Span<'static>> {
    let line: String = spans.iter().map(|s| s.content.as_ref()).collect();
    let ranges = ref_ranges(&line);
    if ranges.is_empty() {
        return spans;
    }
    let mut styles: Vec<Style> = spans
        .iter()
        .flat_map(|s| std::iter::repeat(s.style).take(s.content.len()))
        .collect();
    for (start, end) in ranges {
        styles[start..end].fill(ref_style());
    }
    let mut out: Vec<Span<'static>> = Vec::new();
    let mut run = 0;
    for (i, _) in line.char_indices().skip(1).chain([(line.len(), ' ')]) {
        if i == line.len() || styles[i] != styles[run] {
            out.push(Span::styled(line[run..i].to_string(), styles[run]));
            run = i;
        }
    }
    out
}

/// Byte ranges of the balanced `{{…}}` in `text`.
fn ref_ranges(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(open) = text[from..].find("{{").map(|i| from + i) {
        let Some(close) = text[open + 2..].find("}}").map(|i| open + 2 + i) else {
            break;
        };
        out.push((open, close + 2));
        from = close + 2;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text_yields_a_single_raw_span() {
        let spans = highlight_refs("just text");
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].content, "just text");
        assert_eq!(highlight_refs("")[0].content, "");
    }

    #[test]
    fn ref_in_middle_is_split_with_the_chip_style() {
        let spans = highlight_refs("before {{a.b}} afté");
        let parts: Vec<_> = spans.iter().map(|s| s.content.as_ref()).collect();
        assert_eq!(parts, ["before ", "{{a.b}}", " afté"]);
        assert_eq!(spans[1].style, ref_style());
    }

    #[test]
    fn unmatched_open_brace_falls_through_as_raw() {
        let spans = highlight_refs("oops {{ nope");
        let combined: String = spans.iter().map(|s| s.content.as_ref()).collect();
        assert_eq!(combined, "oops {{ nope");
        assert!(spans.iter().all(|s| s.style == Style::default()));
    }

    #[test]
    fn overlay_keeps_a_ref_whole_across_lexer_fragments() {
        let num = Style::default().fg(Color::Blue);
        let spans = vec![
            Span::raw("id = {{pg.results."),
            Span::styled("0", num),
            Span::raw(".id}} é"),
        ];
        let out = overlay_refs_on_spans(spans);
        let parts: Vec<_> = out.iter().map(|s| (s.content.as_ref(), s.style)).collect();
        assert_eq!(
            parts,
            [
                ("id = ", Style::default()),
                ("{{pg.results.0.id}}", ref_style()),
                (" é", Style::default()),
            ]
        );
        let plain = vec![Span::styled("1", num)];
        assert_eq!(overlay_refs_on_spans(plain.clone()), plain);
    }
}
