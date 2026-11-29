//! The one rule for closing a modal. `Esc` and `Ctrl+C` close every
//! modal, and a plain `q` closes it too unless it would be typed (a
//! query or prompt line, a form field being edited, a rebind capture).
//!
//! A close request is rewritten to the modal's own close key before
//! its handler sees it, so each modal keeps its cancel semantics: a
//! confirm cancels, the unsaved-blocks prompt keeps the drafts.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::{Modal, ModalKeyCtx};
use crate::config::EditorMode;
use crate::vim::mode::Mode;

pub(super) fn normalize(modal: &Modal, key: KeyEvent, ctx: &ModalKeyCtx<'_>) -> KeyEvent {
    let esc = key.code == KeyCode::Esc;
    let q = key.code == KeyCode::Char('q')
        && !key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
    if !(esc || q) {
        return key;
    }
    if vim_detail(modal, ctx) {
        // The read-only vim engine keeps `Esc` / `q` for a pending
        // chord; once idle they close like `Ctrl+C`, its close key.
        if super::form_keys::engine_busy(ctx.vim) {
            return key;
        }
        return KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
    }
    if q && q_closes(modal, ctx) {
        return KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE);
    }
    key
}

/// A detail modal under the vim profile, with the engine on its own
/// mode (not a transient Visual / search it forwards to the editor).
fn vim_detail(modal: &Modal, ctx: &ModalKeyCtx<'_>) -> bool {
    ctx.editor_mode == EditorMode::Vim
        && matches!(
            (modal, ctx.vim.mode),
            (Modal::DbRowDetail(_), Mode::DbRowDetail)
                | (Modal::HttpResponseDetail(_), Mode::HttpResponseDetail)
        )
}

fn q_closes(modal: &Modal, ctx: &ModalKeyCtx<'_>) -> bool {
    match modal {
        Modal::Prompt(..)
        | Modal::ContentSearch(_)
        | Modal::QuickOpen(_)
        | Modal::CompletionPopup(_) => false,
        Modal::Settings(s) => s.capture.is_none(),
        Modal::VaultMissingSecrets(s) if !s.editing => true,
        Modal::EnvForm(_)
        | Modal::VarForm(_)
        | Modal::EnvCloneForm(_)
        | Modal::ConnectionForm(_)
        | Modal::VaultCreateForm(_)
        | Modal::VaultCloneForm(_)
        | Modal::VaultMissingSecrets(_)
        | Modal::DbSettings(_) => {
            // Standard mode types into the field; vim types only while
            // the engine is inserting or mid-command.
            ctx.editor_mode == EditorMode::Vim && !super::form_keys::engine_busy(ctx.vim)
        }
        Modal::DbRowDetail(_) | Modal::HttpResponseDetail(_) => {
            // Vim profile on a forwarded transient mode (Visual): `q`
            // stays with the engine.
            ctx.editor_mode == EditorMode::Standard
        }
        _ => true,
    }
}

#[cfg(test)]
#[path = "close_keys_tests.rs"]
mod tests;
