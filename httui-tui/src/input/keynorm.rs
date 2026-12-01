//! Key-event canonicalization and the plain-typing predicate shared by
//! every key consumer.
//!
//! Terminals encode a modified printable key two ways. The legacy
//! scheme sends the produced character (`Alt+Shift+0` arrives as
//! `Char(')')` + ALT). The kitty keyboard protocol sends the base key
//! plus the modifiers (`Char('0')` + ALT|SHIFT), unless the terminal
//! also honors alternate-key reporting, in which case crossterm already
//! hands over the layout's shifted character. [`normalize`] folds every
//! form into the legacy one so chords written as `alt+)` match
//! everywhere.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// Modifiers whose presence turns a printable key into a chord.
const CHORD_MODS: KeyModifiers = KeyModifiers::CONTROL
    .union(KeyModifiers::ALT)
    .union(KeyModifiers::SUPER)
    .union(KeyModifiers::HYPER)
    .union(KeyModifiers::META);

/// Chord modifiers no text field or vim command binds on a printable key.
const META_MODS: KeyModifiers = KeyModifiers::ALT
    .union(KeyModifiers::SUPER)
    .union(KeyModifiers::HYPER)
    .union(KeyModifiers::META);

/// The character `key` types into a text field, or `None` when the key
/// is not plain typing. Shift is part of typing; any other modifier
/// makes the key a chord, and a chord nobody bound must not fall
/// through as text.
pub fn typed_char(key: KeyEvent) -> Option<char> {
    match key.code {
        KeyCode::Char(c) if !key.modifiers.intersects(CHORD_MODS) => Some(c),
        _ => None,
    }
}

/// `true` for a printable key held with Alt / Super / Hyper / Meta.
pub fn is_meta_chord(key: KeyEvent) -> bool {
    matches!(key.code, KeyCode::Char(_)) && key.modifiers.intersects(META_MODS)
}

/// Canonical (legacy-encoded) form of `key`.
///
/// Only chords are rewritten — a printable key with no modifier besides
/// Shift is left untouched, because there the character is what the
/// active layout produced and remapping it would corrupt typing on
/// non-US layouts. Within a chord:
///
/// - a lowercase letter with Shift becomes the uppercase letter, and an
///   uppercase letter always carries Shift;
/// - a base digit / punctuation key with Shift becomes its US-layout
///   shifted symbol, without Shift (`0` → `)`);
/// - an already-shifted symbol drops a redundant Shift.
pub fn normalize(key: KeyEvent) -> KeyEvent {
    let KeyCode::Char(c) = key.code else {
        return key;
    };
    if !key.modifiers.intersects(CHORD_MODS) {
        return key;
    }
    let shift = key.modifiers.contains(KeyModifiers::SHIFT);
    let mut out = key;
    if c.is_ascii_lowercase() {
        if shift {
            out.code = KeyCode::Char(c.to_ascii_uppercase());
        }
    } else if c.is_ascii_uppercase() {
        out.modifiers.insert(KeyModifiers::SHIFT);
    } else if shift {
        if let Some(sym) = shifted_symbol(c) {
            out.code = KeyCode::Char(sym);
            out.modifiers.remove(KeyModifiers::SHIFT);
        } else if is_shifted_symbol(c) {
            out.modifiers.remove(KeyModifiers::SHIFT);
        }
    }
    out
}

/// US-layout symbol that Shift produces on the base key `c`.
pub fn shifted_symbol(c: char) -> Option<char> {
    let i = US_BASE.chars().position(|b| b == c)?;
    US_SHIFTED.chars().nth(i)
}

fn is_shifted_symbol(c: char) -> bool {
    US_SHIFTED.contains(c)
}

const US_BASE: &str = "1234567890-=[]\\;',./`";
const US_SHIFTED: &str = "!@#$%^&*()_+{}|:\"<>?~";

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(code: KeyCode, mods: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, mods)
    }

    fn ch(c: char, mods: KeyModifiers) -> KeyEvent {
        ev(KeyCode::Char(c), mods)
    }

    const ALT: KeyModifiers = KeyModifiers::ALT;
    const SHIFT: KeyModifiers = KeyModifiers::SHIFT;
    const CTRL: KeyModifiers = KeyModifiers::CONTROL;

    #[test]
    fn base_and_shifted_tables_line_up() {
        assert_eq!(US_BASE.chars().count(), US_SHIFTED.chars().count());
        for (b, s) in US_BASE.chars().zip(US_SHIFTED.chars()) {
            assert_eq!(shifted_symbol(b), Some(s), "{b}");
        }
        assert_eq!(shifted_symbol('a'), None);
        assert_eq!(shifted_symbol(')'), None);
    }

    #[test]
    fn kitty_base_key_digit_folds_to_the_shifted_symbol() {
        assert_eq!(normalize(ch('0', ALT | SHIFT)), ch(')', ALT));
        assert_eq!(normalize(ch('9', ALT | SHIFT)), ch('(', ALT));
        assert_eq!(normalize(ch('/', ALT | SHIFT)), ch('?', ALT));
        assert_eq!(normalize(ch('0', CTRL | SHIFT)), ch(')', CTRL));
    }

    #[test]
    fn legacy_shifted_symbol_is_already_canonical() {
        assert_eq!(normalize(ch(')', ALT)), ch(')', ALT));
        // Some terminals keep Shift on the produced symbol.
        assert_eq!(normalize(ch(')', ALT | SHIFT)), ch(')', ALT));
    }

    #[test]
    fn unshifted_chord_keys_are_untouched() {
        assert_eq!(normalize(ch('0', ALT)), ch('0', ALT));
        assert_eq!(normalize(ch('q', ALT)), ch('q', ALT));
        assert_eq!(normalize(ch(' ', ALT | SHIFT)), ch(' ', ALT | SHIFT));
    }

    #[test]
    fn letters_canonicalize_to_uppercase_with_shift() {
        // Kitty base key.
        assert_eq!(normalize(ch('t', ALT | SHIFT)), ch('T', ALT | SHIFT));
        // Alternate-key report: crossterm drops Shift.
        assert_eq!(normalize(ch('T', ALT)), ch('T', ALT | SHIFT));
        // Legacy.
        assert_eq!(normalize(ch('T', ALT | SHIFT)), ch('T', ALT | SHIFT));
    }

    #[test]
    fn plain_typing_is_never_rewritten() {
        // A non-US layout may produce `/` on Shift+7 and report Shift.
        assert_eq!(normalize(ch('/', SHIFT)), ch('/', SHIFT));
        assert_eq!(normalize(ch('t', SHIFT)), ch('t', SHIFT));
        assert_eq!(
            normalize(ch('a', KeyModifiers::NONE)),
            ch('a', KeyModifiers::NONE)
        );
        assert_eq!(
            normalize(ev(KeyCode::Up, ALT | SHIFT)),
            ev(KeyCode::Up, ALT | SHIFT)
        );
    }

    #[test]
    fn typed_char_accepts_plain_and_shifted_keys_only() {
        assert_eq!(typed_char(ch('a', KeyModifiers::NONE)), Some('a'));
        assert_eq!(typed_char(ch('A', SHIFT)), Some('A'));
        assert_eq!(typed_char(ch('q', ALT)), None);
        assert_eq!(typed_char(ch('Q', ALT | SHIFT)), None);
        assert_eq!(typed_char(ch('c', CTRL)), None);
        assert_eq!(typed_char(ch('x', KeyModifiers::SUPER)), None);
        assert_eq!(typed_char(ch('x', KeyModifiers::META)), None);
        assert_eq!(typed_char(ch('x', KeyModifiers::HYPER)), None);
        assert_eq!(typed_char(ev(KeyCode::Enter, KeyModifiers::NONE)), None);
    }

    #[test]
    fn meta_chord_is_a_printable_key_with_a_non_ctrl_chord_modifier() {
        assert!(is_meta_chord(ch('q', ALT)));
        assert!(is_meta_chord(ch('Q', ALT | SHIFT)));
        assert!(is_meta_chord(ch('x', KeyModifiers::SUPER)));
        assert!(!is_meta_chord(ch('d', CTRL)));
        assert!(!is_meta_chord(ch('q', KeyModifiers::NONE)));
        assert!(!is_meta_chord(ev(KeyCode::Down, ALT)));
    }
}
