//! Editor-scope key routing over the registry.
//!
//! Every key the editor scope receives is matched against the bindings
//! live where it lands ([`situation`]): a full match runs its action, a
//! prefix waits for the next key (`g` of `g s`), and a key nothing binds
//! falls back to the built-in handlers — BLOCKS digits / field keys, the
//! file tree, the vim grammar or Standard typing.
//!
//! A sequence that stops matching is undone the way vim undoes a failed
//! mapping: its first key runs unmapped and the rest are routed again,
//! so `g g` still reaches the grammar after `g` waited for `g s`. A
//! prefix that started with a command key (`ctrl+w x`) is dropped
//! whole — its keys were never meant as text.

use crossterm::event::{KeyCode, KeyEvent};

use super::keymap::{Hit, Layer, Situation};
use super::seq::unmap_macos_option;
use super::{Ctx, Profile};
use crate::app::{App, AppView};
use crate::config::EditorMode;
use crate::input::action::Action;
use crate::input::apply::blocks_view as blocks_keys;
use crate::vim::mode::Mode;
use crate::vim::state::VimState;

/// The layers and filters for a key arriving now.
pub(crate) fn situation(app: &App) -> Situation {
    let vim = app.config.editor.mode == EditorMode::Vim;
    if matches!(app.vim.mode, Mode::Tree | Mode::TreePrompt) {
        return Situation {
            layers: vec![Layer::Ctx(Ctx::TREE), Layer::TreeGlobal],
            blocks_layers: 0,
            typing: app.vim.mode == Mode::TreePrompt,
            global_only: false,
            insert: false,
        };
    }
    let mut layers = Vec::new();
    if matches!(app.view(), AppView::Blocks) {
        if app.active_pane().is_some_and(|p| p.block_edit.is_some()) {
            layers.push(Layer::Ctx(Ctx::EDIT));
        } else {
            if blocks_keys::focused_http_table(app).is_some() {
                layers.push(Layer::Ctx(Ctx::TABLE));
            }
            layers.push(Layer::Ctx(Ctx::NAV));
        }
    }
    let blocks_layers = layers.len();
    let in_edit = layers.first() == Some(&Layer::Ctx(Ctx::EDIT));
    layers.push(Layer::Ctx(Ctx::EDITOR));
    let (typing, global_only, insert) = if vim {
        let normal = app.vim.mode == Mode::Normal && !grammar_busy(&app.vim);
        (!normal, !normal, app.vim.mode == Mode::Insert)
    } else {
        // Standard types into the document and into an open field.
        (blocks_layers == 0 || in_edit, false, true)
    };
    Situation {
        layers,
        blocks_layers,
        typing,
        global_only,
        insert,
    }
}

/// The vim grammar is mid-command: its next key belongs to it.
pub(crate) fn grammar_busy(vim: &VimState) -> bool {
    vim.pending_g
        || vim.pending_z
        || vim.pending_operator.is_some()
        || vim.pending_find_kind.is_some()
        || vim.pending_textobj_inner.is_some()
        || vim.pending_arg.is_some()
        || vim.register.is_some()
        || vim.edit.busy()
}

/// Route one key through the registry, then the built-in handlers.
pub(crate) fn handle_editor_key(app: &mut App, key: KeyEvent) {
    let profile = Profile::from(app.config.editor.mode);
    let sit = situation(app);
    let mut keys = std::mem::take(&mut app.key_pending);
    if key.code == KeyCode::Esc {
        keys.clear();
    }
    keys.push(key);
    let mut hit = app.keymap.lookup(profile, &sit, &keys);
    if hit.is_none() && keys.len() == 1 {
        if let Some(alt) = unmap_macos_option(key) {
            hit = app.keymap.lookup(profile, &sit, &[alt]);
        }
    }
    let blocks_claimed = hit.is_some_and(|(li, _)| li < sit.blocks_layers);
    if keys.len() == 1 && !blocks_claimed {
        if let Some(action) = blocks_builtin(app, &sit, key) {
            crate::input::dispatch::apply_action(app, action, false);
            return;
        }
    }
    match hit {
        Some((li, Hit::Exact(action))) => apply_hit(app, action, sit.layers[li]),
        Some((_, Hit::Prefix)) => app.key_pending = keys,
        None => {
            let first = keys.remove(0);
            let chord_prefix = crate::input::keynorm::typed_char(first).is_none();
            if keys.is_empty() || !chord_prefix {
                fallback(app, first);
                for k in keys {
                    handle_editor_key(app, k);
                }
            }
        }
    }
}

/// Standard form fields: a single-key binding of the editor, else typing.
pub(crate) fn standard_form_key(app: &mut App, key: KeyEvent) {
    let sit = Situation {
        layers: vec![Layer::Ctx(Ctx::EDITOR)],
        blocks_layers: 0,
        typing: true,
        global_only: false,
        insert: true,
    };
    match app.keymap.lookup(Profile::Standard, &sit, &[key]) {
        Some((_, Hit::Exact(action))) => crate::input::route::finish_standard(app, action),
        _ => crate::input::route::route_standard(app, key),
    }
}

fn apply_hit(app: &mut App, action: Action, layer: Layer) {
    match app.config.editor.mode {
        EditorMode::Vim => {
            let action = with_count(app, action);
            crate::input::dispatch::apply_action(app, action, false);
        }
        EditorMode::Standard if layer == Layer::Ctx(Ctx::EDITOR) => {
            crate::input::route::finish_standard(app, action)
        }
        EditorMode::Standard => crate::input::dispatch::apply_action(app, action, false),
    }
}

/// A vim count typed before a binding: `3gt` goes to tab 3, any other
/// command drops it.
fn with_count(app: &mut App, action: Action) -> Action {
    if app.vim.mode != Mode::Normal {
        return action;
    }
    match (action, app.vim.take_count()) {
        (Action::TabNext, n) if n > 1 => Action::TabGoto(n),
        (a, _) => a,
    }
}

/// Built-in keys of the BLOCKS contexts: region digits in NAV, the
/// field lifecycle (Esc, one-line cell advance) in EDIT.
fn blocks_builtin(app: &App, sit: &Situation, key: KeyEvent) -> Option<Action> {
    if sit.blocks_layers == 0 {
        return None;
    }
    let vim = app.config.editor.mode == EditorMode::Vim;
    if vim && grammar_busy(&app.vim) {
        return None;
    }
    if sit.layers.first() == Some(&Layer::Ctx(Ctx::EDIT)) {
        let sub = blocks_keys::effective_sub_mode(app);
        return blocks_keys::resolve_single_line_advance(app, sub, key)
            .or_else(|| blocks_keys::edit_escape(key, sub, vim));
    }
    blocks_keys::region_digit(key)
}

/// No binding claimed the key: the tree, the vim engine or typing.
fn fallback(app: &mut App, key: KeyEvent) {
    if matches!(app.vim.mode, Mode::Tree | Mode::TreePrompt) {
        if app.vim.mode == Mode::Tree && matches!(app.view(), AppView::Blocks) {
            if let Some(action) = blocks_keys::resolve_tree_key(app, key) {
                crate::input::dispatch::apply_action(app, action, false);
                return;
            }
        }
        vim_engine(app, key);
        return;
    }
    match app.config.editor.mode {
        EditorMode::Vim => vim_engine(app, key),
        EditorMode::Standard => crate::input::route::route_standard(app, key),
    }
}

/// Hand `key` to the vim engine. Its grammar binds no Alt / Super /
/// Meta chord on a printable key, so one no binding claimed is dropped
/// here instead of reaching a command (`Alt+u` as `u`, undo) or the
/// insert-mode text fallback.
pub(crate) fn vim_engine(app: &mut App, key: KeyEvent) {
    if !crate::input::keynorm::is_meta_chord(key) {
        crate::input::dispatch::dispatch(app, key);
    }
}

#[cfg(test)]
#[path = "runtime_tests.rs"]
mod tests;
