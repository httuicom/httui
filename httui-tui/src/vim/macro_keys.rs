//! Macro keys as register text. A recording is stored as text in its
//! register (so `"ap` shows it and `"ayy@a` runs a line), the way vim
//! does: typed chars as themselves, control keys as control chars, and
//! keys with no character (arrows, Home, …) as private-use code points.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

const SPECIAL: [KeyCode; 9] = [
    KeyCode::Up,
    KeyCode::Down,
    KeyCode::Left,
    KeyCode::Right,
    KeyCode::Home,
    KeyCode::End,
    KeyCode::PageUp,
    KeyCode::PageDown,
    KeyCode::BackTab,
];
const SPECIAL_BASE: u32 = 0xE000;

fn encode_key(key: &KeyEvent) -> Option<char> {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    match key.code {
        KeyCode::Char(c) if ctrl && c.is_ascii_alphabetic() => {
            char::from_u32(c.to_ascii_lowercase() as u32 & 0x1f)
        }
        KeyCode::Char(_)
            if key
                .modifiers
                .intersects(KeyModifiers::ALT | KeyModifiers::SUPER) =>
        {
            None
        }
        KeyCode::Char(c) => Some(c),
        KeyCode::Enter => Some('\r'),
        KeyCode::Esc => Some('\x1b'),
        KeyCode::Tab => Some('\t'),
        KeyCode::Backspace => Some('\x08'),
        KeyCode::Delete => Some('\x7f'),
        code => SPECIAL
            .iter()
            .position(|s| *s == code)
            .and_then(|i| char::from_u32(SPECIAL_BASE + i as u32)),
    }
}

/// Keys as register text; keys with no encoding are dropped.
pub fn encode(keys: &[KeyEvent]) -> String {
    keys.iter().filter_map(encode_key).collect()
}

fn decode_char(c: char) -> KeyEvent {
    let plain = |code| KeyEvent::new(code, KeyModifiers::NONE);
    match c {
        '\r' | '\n' => plain(KeyCode::Enter),
        '\x1b' => plain(KeyCode::Esc),
        '\t' => plain(KeyCode::Tab),
        '\x08' => plain(KeyCode::Backspace),
        '\x7f' => plain(KeyCode::Delete),
        '\x01'..='\x1a' => KeyEvent::new(
            KeyCode::Char((b'a' + c as u8 - 1) as char),
            KeyModifiers::CONTROL,
        ),
        c if (SPECIAL_BASE..SPECIAL_BASE + SPECIAL.len() as u32).contains(&(c as u32)) => {
            plain(SPECIAL[(c as u32 - SPECIAL_BASE) as usize])
        }
        c if c.is_uppercase() => KeyEvent::new(KeyCode::Char(c), KeyModifiers::SHIFT),
        c => plain(KeyCode::Char(c)),
    }
}

/// Register text back to the keys it replays.
pub fn decode(text: &str) -> Vec<KeyEvent> {
    text.chars().map(decode_char).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(code: KeyCode, mods: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, mods)
    }

    #[test]
    fn keys_round_trip_through_register_text() {
        let keys = vec![
            k(KeyCode::Char('x'), KeyModifiers::NONE),
            k(KeyCode::Char('A'), KeyModifiers::SHIFT),
            k(KeyCode::Char('r'), KeyModifiers::CONTROL),
            k(KeyCode::Enter, KeyModifiers::NONE),
            k(KeyCode::Esc, KeyModifiers::NONE),
            k(KeyCode::Tab, KeyModifiers::NONE),
            k(KeyCode::Backspace, KeyModifiers::NONE),
            k(KeyCode::Delete, KeyModifiers::NONE),
            k(KeyCode::Up, KeyModifiers::NONE),
            k(KeyCode::BackTab, KeyModifiers::NONE),
        ];
        let text = encode(&keys);
        assert_eq!(text.chars().count(), keys.len());
        assert!(text.starts_with("xA\x12\r\x1b\t\x08\x7f"));
        assert_eq!(decode(&text), keys);
    }

    #[test]
    fn unencodable_keys_are_dropped_and_newline_replays_as_enter() {
        let alt = k(KeyCode::Char('x'), KeyModifiers::ALT);
        let f1 = k(KeyCode::F(1), KeyModifiers::NONE);
        assert_eq!(encode(&[alt, f1]), "");
        assert_eq!(decode("\n"), vec![k(KeyCode::Enter, KeyModifiers::NONE)]);
    }
}
