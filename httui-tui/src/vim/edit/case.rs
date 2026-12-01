//! Case changes — `~`, `g~`, `gu`, `gU` and their visual forms.

use ropey::Rope;

use super::Splice;
use crate::input::types::Transform;

/// `text` with every char's case changed by `t` (a case transform).
pub(crate) fn convert(text: &str, t: Transform) -> String {
    text.chars()
        .flat_map(|c| -> Vec<char> {
            match t {
                Transform::Upper => c.to_uppercase().collect(),
                Transform::Lower => c.to_lowercase().collect(),
                _ if c.is_lowercase() => c.to_uppercase().collect(),
                _ => c.to_lowercase().collect(),
            }
        })
        .collect()
}

/// Change the case of chars `[start, end)` and park the cursor at
/// `cursor`.
pub(crate) fn plan(
    rope: &Rope,
    segment_idx: usize,
    (start, end): (usize, usize),
    t: Transform,
    cursor: usize,
) -> Splice {
    let text = convert(&rope.slice(start..end).to_string(), t);
    Splice {
        segment_idx,
        start,
        end,
        cursor,
        text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_case() {
        assert_eq!(convert("aB1-é", Transform::ToggleCase), "Ab1-É");
        assert_eq!(convert("aB1", Transform::Upper), "AB1");
        assert_eq!(convert("aB1", Transform::Lower), "ab1");
        assert_eq!(convert("ß", Transform::Upper), "SS");
    }

    #[test]
    fn plans_over_a_range() {
        let rope = Rope::from_str("hello world");
        let s = plan(&rope, 0, (6, 11), Transform::Upper, 6);
        assert_eq!(
            (s.start, s.end, s.text.as_str(), s.cursor),
            (6, 11, "WORLD", 6)
        );
    }
}
