//! Key hints for the BLOCKS view status bar, per state (NAV, EDIT) and
//! input profile. A hint names either a chord the user can rebind
//! (looked up in the configured keymap by its action name, so a remap
//! shows up here) or a fixed key of the BLOCKS NAV resolver or the vim
//! engine, which are not rebindable.

use crate::app::{App, AppView, EditSubMode};
use crate::config::EditorMode;
use crate::vim::mode::Mode;

#[derive(Clone, Copy)]
enum Key {
    /// `[keymap]` action name, resolved against the user's config.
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
    both("region", Key::Fixed("Tab")),
    both("edit", Key::Fixed("Enter")),
    both("run", Key::Bound("blocks_run")),
    Hint {
        label: "result tab",
        vim: Key::Fixed("gt"),
        standard: Key::Fixed("Alt-T"),
    },
    Hint {
        label: "doc",
        vim: Key::Fixed("go"),
        standard: Key::Bound("block_other_view"),
    },
    Hint {
        label: "help",
        vim: Key::Fixed("g?"),
        standard: Key::Bound("open_help"),
    },
];

const EDIT_VIM_NORMAL: &[Hint] = &[
    both("insert", Key::Fixed("i")),
    both("done", Key::Fixed("Esc")),
    both("save", Key::Fixed("Ctrl-S")),
];

const EDIT_VIM_INSERT: &[Hint] = &[
    both("normal", Key::Fixed("Esc")),
    both("save", Key::Fixed("Ctrl-S")),
];

const EDIT_STANDARD: &[Hint] = &[
    both("done", Key::Fixed("Esc")),
    both("save", Key::Fixed("Ctrl-S")),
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
    let mut hints: Vec<(String, &'static str)> = table
        .iter()
        .map(|h| (key_text(app, if vim { h.vim } else { h.standard }), h.label))
        .collect();
    let on_http = crate::app::selected_block_segment(app).is_some_and(|(_, t)| t == "http");
    if pane.block_edit.is_none() && on_http {
        hints.insert(2.min(hints.len()), ("m".into(), "method"));
    }
    hints
}

/// The BLOCKS run chord as displayed (`r` unless remapped).
pub fn run_key(app: &App) -> String {
    bound_key(app, "blocks_run")
}

/// The chord of the `[keymap]` action `name` as displayed, honoring a
/// remap (`open_envs_page` → `Alt-I`).
pub fn bound_key(app: &App, name: &'static str) -> String {
    key_text(app, Key::Bound(name))
}

fn key_text(app: &App, key: Key) -> String {
    match key {
        Key::Fixed(k) => k.to_string(),
        Key::Bound(name) => {
            let default = crate::input::keymap::standard_actions()
                .into_iter()
                .find(|s| s.name == name)
                .map(|s| s.default_chord)
                .unwrap_or("");
            display_chord(app.config.keymap.chord_for(name).unwrap_or(default))
        }
    }
}

/// `alt+o` → `Alt-O`, `ctrl+shift+tab` → `Ctrl-Shift-Tab`, `r` → `r`.
fn display_chord(raw: &str) -> String {
    let parts: Vec<&str> = raw.split('+').collect();
    let has_mods = parts.len() > 1;
    parts
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let last = i == parts.len() - 1;
            if last && p.chars().count() == 1 {
                if has_mods {
                    p.to_uppercase()
                } else {
                    p.to_string()
                }
            } else {
                let mut c = p.chars();
                c.next()
                    .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
                    .unwrap_or_default()
            }
        })
        .collect::<Vec<_>>()
        .join("-")
}

#[cfg(test)]
mod tests {
    use super::display_chord;

    #[test]
    fn chords_read_like_the_help_modal() {
        assert_eq!(display_chord("alt+o"), "Alt-O");
        assert_eq!(display_chord("alt+?"), "Alt-?");
        assert_eq!(display_chord("ctrl+shift+tab"), "Ctrl-Shift-Tab");
        assert_eq!(display_chord("r"), "r");
        assert_eq!(display_chord("pagedown"), "Pagedown");
        assert_eq!(display_chord(""), "");
    }
}
