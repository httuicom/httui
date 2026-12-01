//! Vim's registers: the unnamed register `"`, the last yank `0`, the
//! delete history `1`-`9`, the small delete `-`, the named registers
//! `a`-`z` (`A`-`Z` append), the black hole `_` and the system
//! clipboard `+` / `*`. The clipboard I/O itself stays with the caller;
//! this module only decides which register a write lands in and what
//! the clipboard should receive.
//!
//! `linewise` matters at paste time: a linewise register pasted via `p`
//! goes on the line **below** the cursor; a charwise register goes
//! immediately **after** the cursor.

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Register {
    pub text: String,
    pub linewise: bool,
}

impl Register {
    pub fn empty() -> Self {
        Self::default()
    }

    pub fn new(text: impl Into<String>, linewise: bool) -> Self {
        Self {
            text: text.into(),
            linewise,
        }
    }

    /// Clipboard text carries no register type: a trailing newline
    /// means whole lines, like vim reading `"+`.
    pub fn from_clipboard(text: String) -> Self {
        let linewise = text.ends_with('\n');
        Self { text, linewise }
    }

    pub fn set_linewise(&mut self, text: String) {
        self.text = text;
        self.linewise = true;
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// `"Ayy` semantics: charwise onto charwise concatenates; once
    /// either side is linewise the result is whole lines.
    fn append(&mut self, other: &Register) {
        if self.is_empty() {
            *self = other.clone();
            return;
        }
        if !self.linewise && !other.linewise {
            self.text.push_str(&other.text);
            return;
        }
        let mut text = self.text.trim_end_matches('\n').to_string();
        text.push('\n');
        text.push_str(other.text.trim_end_matches('\n'));
        text.push('\n');
        self.set_linewise(text);
    }
}

/// What produced the text being stored: vim routes yanks and deletes
/// to different numbered registers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegWrite {
    Yank,
    Delete,
}

/// A name accepted after `"`.
pub fn is_valid_name(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '"' | '-' | '_' | '+' | '*' | '.' | '/' | ':')
}

/// `"+` / `"*`: the OS clipboard.
pub fn is_clipboard(c: char) -> bool {
    matches!(c, '+' | '*')
}

/// Every register but the unnamed one, which callers keep at hand on
/// [`crate::vim::state::VimState::unnamed`].
#[derive(Debug, Default)]
pub struct Registers {
    numbered: [Register; 10],
    small_delete: Register,
    named: [Register; 26],
    /// Last clipboard content httui wrote or adopted. A different
    /// clipboard means another app copied something since.
    clip_seen: Option<Register>,
    /// Text typed in the last insert session — the `".` register.
    pub last_inserted: String,
    /// The last ex command line — the `":` register, and what `@:`
    /// runs again.
    pub last_cmdline: String,
}

impl Registers {
    /// Store `reg` into register `name` (`None` = no register given)
    /// the way vim does for `kind`, keeping `unnamed` pointed at it.
    /// Returns the text the OS clipboard should receive: an explicit
    /// `"+` / `"*`, or a yank into the unnamed register (httui keeps
    /// yanks on the clipboard so they paste outside the TUI).
    pub fn store(
        &mut self,
        unnamed: &mut Register,
        name: Option<char>,
        kind: RegWrite,
        reg: Register,
    ) -> Option<String> {
        match name {
            Some('_') => None,
            Some(c @ 'a'..='z') => {
                let slot = &mut self.named[c as usize - 'a' as usize];
                *slot = reg;
                *unnamed = slot.clone();
                None
            }
            Some(c @ 'A'..='Z') => {
                let slot = &mut self.named[c.to_ascii_lowercase() as usize - 'a' as usize];
                slot.append(&reg);
                *unnamed = slot.clone();
                None
            }
            Some(c @ '0'..='9') => {
                self.numbered[c as usize - '0' as usize] = reg.clone();
                *unnamed = reg;
                None
            }
            Some('-') => {
                self.small_delete = reg.clone();
                *unnamed = reg;
                None
            }
            Some(c) if is_clipboard(c) => {
                let text = reg.text.clone();
                self.clip_seen = Some(reg.clone());
                *unnamed = reg;
                Some(text)
            }
            Some(c) if c != '"' => None,
            _ => match kind {
                RegWrite::Yank => {
                    let text = reg.text.clone();
                    self.numbered[0] = reg.clone();
                    self.clip_seen = Some(reg.clone());
                    *unnamed = reg;
                    Some(text)
                }
                RegWrite::Delete => {
                    if reg.linewise || reg.text.contains('\n') {
                        self.numbered[1..].rotate_right(1);
                        self.numbered[1] = reg.clone();
                    } else {
                        self.small_delete = reg.clone();
                    }
                    *unnamed = reg;
                    None
                }
            },
        }
    }

    /// `q{name}…q`: the recording goes into a named or numbered
    /// register (`A`-`Z` append) and leaves the unnamed one alone.
    /// Returns `false` for a register a recording can't go into.
    pub fn record_macro(&mut self, name: char, text: String) -> bool {
        let reg = Register::new(text, false);
        match name {
            'a'..='z' => self.named[name as usize - 'a' as usize] = reg,
            'A'..='Z' => self.named[name.to_ascii_lowercase() as usize - 'a' as usize].append(&reg),
            '0'..='9' => self.numbered[name as usize - '0' as usize] = reg,
            _ => return false,
        }
        true
    }

    /// Contents of register `name` for a paste. The clipboard
    /// registers are resolved by the caller via [`Self::clipboard`];
    /// read-only registers other than `".` read as empty here.
    pub fn get(&self, unnamed: &Register, name: Option<char>) -> Register {
        match name {
            None | Some('"') => unnamed.clone(),
            Some(c @ 'a'..='z') => self.named[c as usize - 'a' as usize].clone(),
            Some(c @ 'A'..='Z') => {
                self.named[c.to_ascii_lowercase() as usize - 'a' as usize].clone()
            }
            Some(c @ '0'..='9') => self.numbered[c as usize - '0' as usize].clone(),
            Some('-') => self.small_delete.clone(),
            Some('.') => Register::new(self.last_inserted.clone(), false),
            Some(':') => Register::new(self.last_cmdline.clone(), false),
            _ => Register::empty(),
        }
    }

    /// `"+` / `"*` read: the clipboard text, keeping the register type
    /// when it is still what httui put there.
    pub fn clipboard(&self, clip: String) -> Register {
        match &self.clip_seen {
            Some(seen) if seen.text == clip => seen.clone(),
            _ => Register::from_clipboard(clip),
        }
    }

    /// Before an unnamed `p`: text another app copied since httui last
    /// touched the clipboard becomes the unnamed register, so copying
    /// elsewhere and pasting here just works. With no baseline yet the
    /// clipboard is adopted only while the unnamed register is empty;
    /// otherwise it becomes the baseline and the unnamed register wins.
    pub fn adopt_clipboard(&mut self, unnamed: &mut Register, clip: Option<String>) {
        let Some(clip) = clip.filter(|c| !c.is_empty()) else {
            return;
        };
        match &self.clip_seen {
            Some(seen) if seen.text == clip => {}
            None if !unnamed.is_empty() => {
                self.clip_seen = Some(Register::from_clipboard(clip));
            }
            _ => {
                let reg = Register::from_clipboard(clip);
                self.clip_seen = Some(reg.clone());
                *unnamed = reg;
            }
        }
    }
}

#[cfg(test)]
#[path = "register_tests.rs"]
mod tests;
