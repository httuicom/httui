//! Sentence, paragraph, tag and search-match text objects. Sentence
//! and paragraph reuse the motion modules' vim algorithms over the
//! segment's text.

use ropey::Rope;

use crate::buffer::{Cursor, Document};
use crate::input::types::TextObject;
use crate::vim::motions::flat::Flat;
use crate::vim::motions::{env, paragraph, sentence};

/// `[start, end)` of `textobj` around `cursor` in one prose rope.
pub(crate) fn range(
    rope: &Rope,
    cursor: usize,
    textobj: TextObject,
    count: usize,
) -> Option<(usize, usize)> {
    let f = Flat::from_text(&rope.to_string());
    match textobj {
        TextObject::Sentence { around } => Some(sentence::object(&f, cursor, count, around)),
        TextObject::Paragraph { around } => {
            let (first, last) = paragraph::object_lines(&f, f.line_of(cursor), count, around)?;
            let end = if last + 1 < f.line_count() {
                f.line_start(last + 1)
            } else {
                f.len()
            };
            Some((f.line_start(first), end))
        }
        TextObject::Tag { around } => tag(&f.chars, cursor, around),
        _ => None,
    }
}

/// `it` / `at`: the innermost `<name ...>…</name>` holding `cursor`.
fn tag(chars: &[char], cursor: usize, around: bool) -> Option<(usize, usize)> {
    let mut best: Option<(usize, usize, usize, usize)> = None;
    for open in (0..=cursor.min(chars.len().saturating_sub(1))).rev() {
        if chars[open] != '<' || matches!(chars.get(open + 1), Some('/') | None) {
            continue;
        }
        let Some((name, open_end)) = open_tag(chars, open) else {
            continue;
        };
        let Some((close_start, close_end)) = close_tag(chars, open_end, &name) else {
            continue;
        };
        if cursor < close_end {
            best = Some((open, open_end, close_start, close_end));
            break;
        }
    }
    let (open, open_end, close_start, close_end) = best?;
    Some(if around {
        (open, close_end)
    } else {
        (open_end, close_start)
    })
}

/// Name of the opening tag at `open` and the index past its `>`;
/// `None` for a self-closing tag.
fn open_tag(chars: &[char], open: usize) -> Option<(String, usize)> {
    let name: String = chars[open + 1..]
        .iter()
        .take_while(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | ':'))
        .collect();
    if name.is_empty() {
        return None;
    }
    let gt = open + chars[open..].iter().position(|&c| c == '>')?;
    (chars[gt - 1] != '/').then_some((name, gt + 1))
}

/// The `</name>` balancing an opening tag that ends at `from`.
fn close_tag(chars: &[char], from: usize, name: &str) -> Option<(usize, usize)> {
    let open: Vec<char> = format!("<{name}").chars().collect();
    let close: Vec<char> = format!("</{name}>").chars().collect();
    let mut depth = 1;
    let mut i = from;
    while i < chars.len() {
        if chars[i..].starts_with(&close) {
            depth -= 1;
            if depth == 0 {
                return Some((i, i + close.len()));
            }
            i += close.len();
            continue;
        }
        if chars[i..].starts_with(&open) {
            depth += 1;
        }
        i += 1;
    }
    None
}

/// `gn` / `gN`: the last search's match under or after (before) the
/// cursor, as `(segment, start, end)` when it lies in one prose run.
pub(crate) fn search_match(doc: &Document, forward: bool) -> Option<(usize, usize, usize)> {
    let search = env::get().search?;
    let pos = Flat::pos_of(doc)?;
    let f = Flat::new(doc);
    let (start, end) = crate::vim::search::match_around(&f, pos, &search.pattern, forward)?;
    let (
        Cursor::InProse {
            segment_idx,
            offset: s,
        },
        Cursor::InProse {
            segment_idx: e_seg,
            offset: e,
        },
    ) = (Flat::cursor(doc, start), Flat::cursor(doc, end))
    else {
        return None;
    };
    (segment_idx == e_seg && e > s).then_some((segment_idx, s, e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vim::motions::env::{MotionEnv, SearchEnv};
    use crate::vim::search::Offset;

    #[test]
    fn tags_select_inner_and_outer() {
        let chars: Vec<char> = "<a href=\"x\"><b>hi</b> t</a> end".chars().collect();
        assert_eq!(tag(&chars, 16, false), Some((15, 17)));
        assert_eq!(tag(&chars, 16, true), Some((12, 21)));
        assert_eq!(tag(&chars, 22, false), Some((12, 23)));
        assert_eq!(tag(&chars, 29, true), None);
        let selfclose: Vec<char> = "<br/> x".chars().collect();
        assert_eq!(tag(&selfclose, 6, false), None);
    }

    #[test]
    fn paragraph_and_sentence_ranges() {
        let rope = Rope::from_str("a b. c d.\nx\n\ny");
        assert_eq!(
            range(&rope, 0, TextObject::Paragraph { around: false }, 1),
            Some((0, 12))
        );
        assert_eq!(
            range(&rope, 13, TextObject::Paragraph { around: true }, 1),
            Some((12, 14))
        );
        assert_eq!(
            range(&rope, 0, TextObject::Sentence { around: false }, 1),
            Some((0, 4))
        );
        assert_eq!(range(&rope, 0, TextObject::Word { around: false }, 1), None);
    }

    #[test]
    fn search_match_needs_a_pattern() {
        let mut d = Document::from_plain("foo bar foo");
        env::set(MotionEnv::default());
        assert_eq!(search_match(&d, true), None);
        env::set(MotionEnv {
            search: Some(SearchEnv {
                pattern: "foo".into(),
                forward: true,
                offset: Offset::None,
            }),
            ..MotionEnv::default()
        });
        d.set_cursor(Cursor::InProse {
            segment_idx: 0,
            offset: 4,
        });
        assert_eq!(search_match(&d, true), Some((0, 8, 11)));
        assert_eq!(search_match(&d, false), Some((0, 0, 3)));
    }
}
