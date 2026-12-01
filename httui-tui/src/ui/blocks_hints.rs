//! Key hints for the BLOCKS view status bar, per state (NAV, EDIT) and
//! input profile. A hint names either a registry binding (looked up by
//! id, so a remap shows up here) or a built-in key of the BLOCKS view
//! or the vim engine.

use crate::app::{App, AppView, EditSubMode};
use crate::config::EditorMode;
use crate::vim::mode::Mode;

#[derive(Clone, Copy)]
enum Key {
    /// Registry id, resolved against the user's keymap.
    Bound(&'static str),
    Fixed(&'static str),
}

struct Hint {
    label: &'static str,
    vim: Key,
    standard: Key,
}

const fn both(label: &'static str, key: Key) -> Hint {
    Hint {
        label,
        vim: key,
        standard: key,
    }
}

const NAV: &[Hint] = &[
    both("region", Key::Bound("blocks_next_region")),
    both("edit", Key::Bound("blocks_enter_edit")),
    both("run", Key::Bound("blocks_run")),
    Hint {
        label: "result tab",
        vim: Key::Bound("tab_next"),
        standard: Key::Bound("blocks_response_next_tab"),
    },
    both("doc", Key::Bound("block_other_view")),
    both("help", Key::Bound("open_help")),
];

const EDIT_VIM_NORMAL: &[Hint] = &[
    both("insert", Key::Fixed("i")),
    both("done", Key::Fixed("Esc")),
    both("save", Key::Bound("blocks_save_draft")),
];

const EDIT_VIM_INSERT: &[Hint] = &[
    both("normal", Key::Fixed("Esc")),
    both("save", Key::Bound("blocks_save_draft")),
];

const EDIT_STANDARD: &[Hint] = &[
    both("done", Key::Fixed("Esc")),
    both("save", Key::Bound("blocks_save_draft")),
];

/// `(key, label)` pairs for the focused BLOCKS pane, in display order.
/// Empty outside BLOCKS view and while the sidebar has focus.
pub fn blocks_key_hints(app: &App) -> Vec<(String, &'static str)> {
    if app.view() != AppView::Blocks || app.vim.mode == Mode::Tree {
        return Vec::new();
    }
    let Some(pane) = app.active_pane() else {
        return Vec::new();
    };
    let vim = app.config.editor.mode == EditorMode::Vim;
    let table: &[Hint] = match (pane.block_edit.is_some(), vim) {
        (false, _) => NAV,
        (true, false) => EDIT_STANDARD,
        (true, true) => match crate::input::apply::blocks_view::effective_sub_mode(app) {
            EditSubMode::Normal => EDIT_VIM_NORMAL,
            EditSubMode::Insert => EDIT_VIM_INSERT,
        },
    };
    table
        .iter()
        .map(|h| (key_text(app, if vim { h.vim } else { h.standard }), h.label))
        .filter(|(k, _)| !k.is_empty())
        .collect()
}

/// The BLOCKS run binding as displayed (`r` unless remapped).
pub fn run_key(app: &App) -> String {
    bound_key(app, "blocks_run")
}

/// The first binding of registry entry `id` in the active profile, as
/// displayed (`open_envs_page` → `Alt-I` / `gV`).
pub fn bound_key(app: &App, id: &'static str) -> String {
    crate::input::registry::hints::key(app, id)
}

fn key_text(app: &App, key: Key) -> String {
    match key {
        Key::Fixed(k) => k.to_string(),
        Key::Bound(id) => bound_key(app, id),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_uses_one_key_for_the_two_profiles() {
        let h = both("save", Key::Fixed("Ctrl-S"));
        assert_eq!(h.label, "save");
        assert!(matches!(
            (h.vim, h.standard),
            (Key::Fixed("Ctrl-S"), Key::Fixed("Ctrl-S"))
        ));
    }
}
