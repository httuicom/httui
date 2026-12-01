//! Key and key-sequence grammar shared by both profiles' bindings.
//!
//! A binding is a sequence of keys separated by spaces (`"g s"`,
//! `"ctrl+w v"`, `"alt+r"`). Each key is modifier tokens joined to one
//! key token by `+`. Modifiers and key names are case-insensitive; a
//! bare single character keeps its case (`"K"` is not `"k"`), while a
//! letter held with Ctrl/Alt/Cmd is lowercase unless `shift` is spelled
//! out (`"alt+shift+t"`), because terminals cannot be trusted to report
//! the case of a modified letter. `cmd` (macOS Command, `super`
//! elsewhere) only arrives from terminals speaking the kitty keyboard
//! protocol.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// One key of a binding. A `Char` code folds Shift into the character
/// (`'K'`, `'?'`), so `shift` only carries meaning for other codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Key {
    pub code: KeyCode,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub cmd: bool,
}

/// A whole binding: the keys pressed one after the other.
pub type Seq = Vec<Key>;

/// Modifiers a binding cannot express; a key held with one never matches.
const FOREIGN_MODS: KeyModifiers = KeyModifiers::HYPER.union(KeyModifiers::META);

impl Key {
    /// `true` when `ev` is this key. The event is canonicalized first so
    /// legacy and kitty encodings of a shifted chord agree.
    pub fn matches(&self, ev: KeyEvent) -> bool {
        let ev = crate::input::keynorm::normalize(ev);
        let m = ev.modifiers;
        if m.intersects(FOREIGN_MODS)
            || m.contains(KeyModifiers::CONTROL) != self.ctrl
            || m.contains(KeyModifiers::ALT) != self.alt
            || m.contains(KeyModifiers::SUPER) != self.cmd
        {
            return false;
        }
        match (self.code, ev.code) {
            (KeyCode::Char(a), KeyCode::Char(b)) => a == b || (a == ' ' && b == '\0' && self.ctrl),
            (KeyCode::BackTab, KeyCode::BackTab) => true,
            (KeyCode::BackTab, KeyCode::Tab) => m.contains(KeyModifiers::SHIFT),
            (a, b) => a == b && m.contains(KeyModifiers::SHIFT) == self.shift,
        }
    }

    /// `false` for a key that types text (a character with no
    /// Ctrl/Alt/Cmd); only command keys may start a binding where the
    /// user is typing.
    pub fn is_command(&self) -> bool {
        !matches!(self.code, KeyCode::Char(_)) || self.modified()
    }

    fn modified(&self) -> bool {
        self.ctrl || self.alt || self.cmd
    }

    /// The key a binding capture records for `ev`. Esc stays the cancel
    /// key everywhere and is refused, as are codes no binding can name.
    pub fn from_event(ev: KeyEvent) -> Option<Key> {
        let ev = crate::input::keynorm::normalize(ev);
        let m = ev.modifiers;
        if m.intersects(FOREIGN_MODS) {
            return None;
        }
        let (ctrl, alt, shift, cmd) = (
            m.contains(KeyModifiers::CONTROL),
            m.contains(KeyModifiers::ALT),
            m.contains(KeyModifiers::SHIFT),
            m.contains(KeyModifiers::SUPER),
        );
        let key = |code, shift| Key {
            code,
            ctrl,
            alt,
            shift,
            cmd,
        };
        Some(match ev.code {
            KeyCode::Esc | KeyCode::Null => return None,
            KeyCode::Char('\0') if ctrl => key(KeyCode::Char(' '), false),
            KeyCode::Char(c) => key(KeyCode::Char(c), false),
            KeyCode::Tab if shift => key(KeyCode::BackTab, false),
            KeyCode::BackTab => key(KeyCode::BackTab, false),
            KeyCode::F(n) if (1..=12).contains(&n) => key(KeyCode::F(n), shift),
            code if named_token(code).is_some() => key(code, shift),
            _ => return None,
        })
    }
}

/// Parse a binding string. `None` for empty or malformed input.
pub fn parse_seq(s: &str) -> Option<Seq> {
    let keys: Option<Seq> = s.split_whitespace().map(parse_key).collect();
    keys.filter(|k| !k.is_empty())
}

/// Parse one key token (`"ctrl+w"`, `"K"`, `"pagedown"`).
pub fn parse_key(token: &str) -> Option<Key> {
    let (mut ctrl, mut alt, mut shift, mut cmd) = (false, false, false, false);
    let mut code: Option<KeyCode> = None;
    for raw in token.split('+') {
        let lower = raw.trim().to_ascii_lowercase();
        match lower.as_str() {
            "" => return None,
            "ctrl" | "control" => ctrl = true,
            "alt" | "opt" | "option" => alt = true,
            "shift" => shift = true,
            "cmd" | "command" | "super" => cmd = true,
            _ if code.is_some() => return None,
            _ => code = Some(parse_code(raw.trim(), &lower)?),
        }
    }
    let key = |code, shift| Key {
        code,
        ctrl,
        alt,
        shift,
        cmd,
    };
    Some(match code? {
        KeyCode::Tab if shift => key(KeyCode::BackTab, false),
        KeyCode::BackTab => key(KeyCode::BackTab, false),
        KeyCode::Char(c) => key(
            KeyCode::Char(fold_char(c, ctrl || alt || cmd, shift)),
            false,
        ),
        code => key(code, shift),
    })
}

/// Case of a character key: a modified letter is lowercase unless Shift
/// is spelled out; Shift on a digit or punctuation key is its US symbol.
fn fold_char(c: char, modified: bool, shift: bool) -> char {
    if c.is_ascii_alphabetic() {
        if shift {
            c.to_ascii_uppercase()
        } else if modified {
            c.to_ascii_lowercase()
        } else {
            c
        }
    } else if shift {
        crate::input::keynorm::shifted_symbol(c).unwrap_or(c)
    } else {
        c
    }
}

fn parse_code(raw: &str, lower: &str) -> Option<KeyCode> {
    let named = match lower {
        "enter" | "return" => Some(KeyCode::Enter),
        "tab" => Some(KeyCode::Tab),
        "esc" | "escape" => Some(KeyCode::Esc),
        "space" => Some(KeyCode::Char(' ')),
        "plus" => Some(KeyCode::Char('+')),
        "backspace" => Some(KeyCode::Backspace),
        "delete" | "del" => Some(KeyCode::Delete),
        "insert" => Some(KeyCode::Insert),
        "up" => Some(KeyCode::Up),
        "down" => Some(KeyCode::Down),
        "left" => Some(KeyCode::Left),
        "right" => Some(KeyCode::Right),
        "home" => Some(KeyCode::Home),
        "end" => Some(KeyCode::End),
        "pageup" | "pgup" => Some(KeyCode::PageUp),
        "pagedown" | "pgdn" => Some(KeyCode::PageDown),
        _ => None,
    };
    if named.is_some() {
        return named;
    }
    if let Some(n) = lower.strip_prefix('f').and_then(|d| d.parse::<u8>().ok()) {
        return (1..=12).contains(&n).then_some(KeyCode::F(n));
    }
    let mut chars = raw.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => Some(KeyCode::Char(c)),
        _ => None,
    }
}

fn named_token(code: KeyCode) -> Option<&'static str> {
    Some(match code {
        KeyCode::Enter => "enter",
        KeyCode::Tab => "tab",
        KeyCode::BackTab => "tab",
        KeyCode::Esc => "esc",
        KeyCode::Backspace => "backspace",
        KeyCode::Delete => "delete",
        KeyCode::Insert => "insert",
        KeyCode::Up => "up",
        KeyCode::Down => "down",
        KeyCode::Left => "left",
        KeyCode::Right => "right",
        KeyCode::Home => "home",
        KeyCode::End => "end",
        KeyCode::PageUp => "pageup",
        KeyCode::PageDown => "pagedown",
        _ => return None,
    })
}

/// The config.toml spelling of `key` — the inverse of [`parse_key`].
pub fn format_key(key: &Key) -> String {
    let mut out = String::new();
    if key.cmd {
        out.push_str("cmd+");
    }
    if key.ctrl {
        out.push_str("ctrl+");
    }
    if key.alt {
        out.push_str("alt+");
    }
    let shift = key.shift || key.code == KeyCode::BackTab;
    match key.code {
        KeyCode::Char(c) if key.modified() && c.is_ascii_uppercase() => {
            out.push_str("shift+");
            out.push(c.to_ascii_lowercase());
        }
        KeyCode::Char(' ') => out.push_str("space"),
        KeyCode::Char('+') => out.push_str("plus"),
        KeyCode::Char(c) => out.push(c),
        KeyCode::F(n) => {
            if shift {
                out.push_str("shift+");
            }
            out.push_str(&format!("f{n}"));
        }
        code => {
            if shift {
                out.push_str("shift+");
            }
            out.push_str(named_token(code).unwrap_or("?"));
        }
    }
    out
}

/// The config.toml spelling of a whole binding (`"g s"`).
pub fn format_seq(seq: &[Key]) -> String {
    seq.iter().map(format_key).collect::<Vec<_>>().join(" ")
}

/// Help / hint spelling: `Alt-R`, `Ctrl-W v`, `gs`, `K`, `PgDn`.
pub fn display_seq(seq: &[Key]) -> String {
    let bare = |k: &Key| matches!(k.code, KeyCode::Char(c) if c != ' ') && !k.modified();
    if seq.len() > 1 && seq.iter().all(bare) {
        return seq.iter().map(display_key).collect();
    }
    seq.iter().map(display_key).collect::<Vec<_>>().join(" ")
}

pub fn display_key(key: &Key) -> String {
    let mut out = String::new();
    if key.cmd {
        out.push_str("Cmd-");
    }
    if key.ctrl {
        out.push_str("Ctrl-");
    }
    if key.alt {
        out.push_str("Alt-");
    }
    let modified = key.modified();
    let shift = key.shift || key.code == KeyCode::BackTab;
    let name = match key.code {
        KeyCode::Char(c) if modified && c.is_ascii_uppercase() => {
            out.push_str("Shift-");
            c.to_string()
        }
        KeyCode::Char(' ') => "Space".into(),
        KeyCode::Char(c) if modified => c.to_ascii_uppercase().to_string(),
        KeyCode::Char(c) => c.to_string(),
        code => {
            if shift {
                out.push_str("Shift-");
            }
            match code {
                KeyCode::F(n) => format!("F{n}"),
                KeyCode::PageUp => "PgUp".into(),
                KeyCode::PageDown => "PgDn".into(),
                KeyCode::Backspace => "Bksp".into(),
                KeyCode::Delete => "Del".into(),
                KeyCode::Insert => "Ins".into(),
                KeyCode::Up => "↑".into(),
                KeyCode::Down => "↓".into(),
                KeyCode::Left => "←".into(),
                KeyCode::Right => "→".into(),
                other => {
                    let t = named_token(other).unwrap_or("?");
                    let mut c = t.chars();
                    c.next()
                        .map(|f| f.to_ascii_uppercase().to_string() + c.as_str())
                        .unwrap_or_default()
                }
            }
        }
    };
    out.push_str(&name);
    out
}

/// macOS Option+letter compat: with "Use Option as Meta" off the
/// terminal sends the composed glyph instead of Alt+letter. The glyphs
/// of the letters bound by default map back to their Alt chord.
pub fn unmap_macos_option(key: KeyEvent) -> Option<KeyEvent> {
    if key.modifiers.contains(KeyModifiers::ALT) {
        return None;
    }
    let KeyCode::Char(c) = key.code else {
        return None;
    };
    let ascii = match c {
        'ˆ' => 'i',
        '√' => 'v',
        '®' => 'r',
        '†' => 't',
        '˙' => 'h',
        '©' => 'g',
        '≤' => ',',
        '˜' => 'n',
        'π' => 'p',
        '´' => 'e',
        '¿' => '?',
        '≈' => 'x',
        '…' => '.',
        _ => return None,
    };
    Some(KeyEvent::new(
        KeyCode::Char(ascii),
        key.modifiers | KeyModifiers::ALT,
    ))
}

#[cfg(test)]
#[path = "seq_tests.rs"]
mod tests;
