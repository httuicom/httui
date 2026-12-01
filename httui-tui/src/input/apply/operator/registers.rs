//! Register traffic of the operator appliers: where a yank / delete
//! lands, what a paste reads, and the OS clipboard behind `"+` / `"*`
//! and behind yanks into the unnamed register.

use crate::app::{App, StatusKind};
use crate::input::types::Operator;
use crate::vim::register::{is_clipboard, RegWrite, Register};

/// OS clipboard access. Test builds swap in a per-thread fake so the
/// suite never touches the user's clipboard.
#[cfg(not(test))]
pub(crate) mod os {
    pub fn get() -> Option<String> {
        crate::clipboard::get_text().ok()
    }

    pub fn set(text: &str) -> Result<(), String> {
        crate::clipboard::set_text(text)
    }
}

#[cfg(test)]
pub(crate) mod os {
    use std::cell::RefCell;

    thread_local! {
        static CLIP: RefCell<Option<String>> = const { RefCell::new(None) };
    }

    pub fn get() -> Option<String> {
        CLIP.with(|c| c.borrow().clone())
    }

    pub fn set(text: &str) -> Result<(), String> {
        CLIP.with(|c| *c.borrow_mut() = Some(text.to_string()));
        Ok(())
    }

    pub fn reset() {
        CLIP.with(|c| *c.borrow_mut() = None);
    }
}

/// Store the text an operator covered: `"{reg}` when one was typed,
/// else vim's unnamed / numbered / small-delete routing. Nothing is
/// stored for an empty scratch (the operator covered no text).
pub(crate) fn commit(app: &mut App, name: Option<char>, op: Operator, scratch: Register) {
    if scratch.is_empty() {
        return;
    }
    let kind = if op == Operator::Yank {
        RegWrite::Yank
    } else {
        RegWrite::Delete
    };
    let mut unnamed = std::mem::take(&mut app.vim.unnamed);
    let clip = app.vim.registers.store(&mut unnamed, name, kind, scratch);
    app.vim.unnamed = unnamed;
    if let Some(text) = clip {
        if let Err(msg) = os::set(&text) {
            app.set_status(StatusKind::Error, msg);
        }
    }
}

/// What `p` / `P` paste for register `name`. The unnamed register
/// first adopts text another app copied (see
/// [`crate::vim::register::Registers::adopt_clipboard`]).
pub(crate) fn for_paste(app: &mut App, name: Option<char>) -> Register {
    match name {
        Some(c) if is_clipboard(c) => app.vim.registers.clipboard(os::get().unwrap_or_default()),
        Some('/') => Register::new(app.vim.last_search.clone().unwrap_or_default(), false),
        None | Some('"') => {
            let mut unnamed = std::mem::take(&mut app.vim.unnamed);
            app.vim.registers.adopt_clipboard(&mut unnamed, os::get());
            app.vim.unnamed = unnamed;
            app.vim.unnamed.clone()
        }
        _ => app.vim.registers.get(&app.vim.unnamed, name),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fake_clipboard_round_trips_and_resets() {
        os::reset();
        assert_eq!(os::get(), None);
        os::set("x").unwrap();
        assert_eq!(os::get().as_deref(), Some("x"));
        os::reset();
        assert_eq!(os::get(), None);
    }
}
