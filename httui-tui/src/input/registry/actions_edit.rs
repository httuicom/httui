//! Editor-wide entries: panes & tabs, search, environments, git, app
//! commands, and the Standard profile's editing primitives (vim covers
//! those with its built-in grammar, so they have no Vim binding).

use super::{Category as C, Ctx, Entry, Storage};
use crate::input::action::Action as A;
use crate::input::types::{Motion as M, WindowCmd as W};

const E: Ctx = Ctx::EDITOR;
const E_TREE: Ctx = Ctx::EDITOR.union(Ctx::TREE);

pub(super) static ENTRIES: &[Entry] = &[
    // Panes & tabs.
    Entry::new(
        "tab_next",
        "Next tab",
        "Next tab, note or block; on a block result, its next result tab. A count jumps to tab N",
        C::Panes,
        E,
        A::TabNext,
    )
    .std(&["ctrl+pagedown"])
    .vim(&["g t", "ctrl+pagedown"])
    .global(),
    Entry::new(
        "tab_prev",
        "Previous tab",
        "Previous tab, note or block; on a block result, its previous result tab",
        C::Panes,
        E,
        A::TabPrev,
    )
    .std(&["ctrl+pageup"])
    .vim(&["g T", "ctrl+pageup"])
    .global(),
    Entry::new(
        "tab_next_key",
        "Next tab (Tab key)",
        "Same as Next tab, on the Tab key",
        C::Panes,
        E,
        A::TabNext,
    )
    .both(&["tab"])
    .global(),
    Entry::new(
        "tab_prev_key",
        "Previous tab (Tab key)",
        "Same as Previous tab, on Shift+Tab",
        C::Panes,
        E,
        A::TabPrev,
    )
    .both(&["shift+tab"])
    .global(),
    Entry::new(
        "open_tab_picker",
        "Tab picker",
        "Pick an open tab from a list",
        C::Panes,
        E,
        A::OpenTabPicker,
    )
    .std(&["alt+t"])
    .vim(&["g b", "alt+t"])
    .global(),
    Entry::new(
        "tab_close",
        "Close tab",
        "Close the active tab, note or block, with every pane in it",
        C::Panes,
        E,
        A::TabClose,
    )
    .both(&["ctrl+q"])
    .global(),
    // Keeps its id from when block tabs lived inside the BLOCKS pane,
    // so configs that rebound it carry over.
    Entry::new(
        "blocks_tab_new",
        "New block tab",
        "Open a new tab on an empty BLOCKS pane; pick its block in the sidebar",
        C::Panes,
        E,
        A::NewBlockTab,
    )
    .both(&["ctrl+t"])
    .global(),
    Entry::new(
        "split_vertical",
        "Split right",
        "Split the focused pane side by side",
        C::Panes,
        E,
        A::Window(W::SplitVertical),
    )
    .both(&["ctrl+w v"]),
    Entry::new(
        "split_horizontal",
        "Split below",
        "Split the focused pane top / bottom",
        C::Panes,
        E,
        A::Window(W::SplitHorizontal),
    )
    .both(&["ctrl+w s"]),
    Entry::new(
        "focus_left",
        "Focus pane left",
        "Move focus to the pane (or sidebar) on the left",
        C::Panes,
        E_TREE,
        A::Window(W::FocusLeft),
    )
    .both(&["ctrl+w h"]),
    Entry::new(
        "focus_down",
        "Focus pane below",
        "Move focus to the pane below",
        C::Panes,
        E_TREE,
        A::Window(W::FocusDown),
    )
    .both(&["ctrl+w j"]),
    Entry::new(
        "focus_up",
        "Focus pane above",
        "Move focus to the pane above",
        C::Panes,
        E_TREE,
        A::Window(W::FocusUp),
    )
    .both(&["ctrl+w k"]),
    Entry::new(
        "focus_right",
        "Focus pane right",
        "Move focus to the pane on the right",
        C::Panes,
        E_TREE,
        A::Window(W::FocusRight),
    )
    .both(&["ctrl+w l"]),
    Entry::new(
        "window_cycle",
        "Cycle panes",
        "Move focus to the next pane",
        C::Panes,
        E,
        A::Window(W::Cycle),
    )
    .both(&["ctrl+w w", "ctrl+w ctrl+w"]),
    Entry::new(
        "window_close",
        "Close pane",
        "Close the focused pane",
        C::Panes,
        E,
        A::Window(W::Close),
    )
    .both(&["ctrl+w c", "ctrl+w q"]),
    Entry::new(
        "window_equalize",
        "Equalize panes",
        "Give every pane the same size",
        C::Panes,
        E,
        A::Window(W::Equalize),
    )
    .both(&["ctrl+w ="]),
    Entry::new(
        "tree_toggle",
        "File tree",
        "Show the file tree and focus it, or hide it",
        C::Panes,
        E,
        A::TreeToggle,
    )
    .std(&["ctrl+b"])
    .vim(&["ctrl+e", "ctrl+b"])
    .global(),
    // Search & navigation.
    Entry::new(
        "quick_open",
        "Quick open",
        "Fuzzy-find a note by name",
        C::Search,
        E,
        A::EnterQuickOpen,
    )
    .both(&["ctrl+p"])
    .global(),
    Entry::new(
        "content_search",
        "Search in vault",
        "Full-text search across every note",
        C::Search,
        E,
        A::OpenContentSearch,
    )
    .both(&["ctrl+f"])
    .global(),
    // Environments & connections.
    Entry::new(
        "open_environment_picker",
        "Switch environment",
        "Pick the active environment",
        C::Environments,
        E,
        A::OpenEnvironmentPicker,
    )
    .std(&["alt+e"])
    .vim(&["alt+e"])
    .global(),
    Entry::new(
        "open_connections_page",
        "Connections",
        "Create, edit and test database connections",
        C::Environments,
        E,
        A::OpenConnectionsPage,
    )
    .std(&["alt+p"])
    .vim(&["g C", "alt+p"])
    .global(),
    Entry::new(
        "open_envs_page",
        "Variables & environments",
        "Edit environments, variables and secrets",
        C::Environments,
        E,
        A::OpenEnvsPage,
    )
    .std(&["alt+i"])
    .vim(&["g V", "alt+i"])
    .global(),
    // Git.
    Entry::new(
        "git_panel_toggle",
        "Git panel",
        "Open or close the git side panel",
        C::Git,
        E,
        A::GitPanelToggle,
    )
    .both(&["ctrl+g"])
    .global(),
    // App.
    Entry::new(
        "save",
        "Save",
        "Write the current note to disk",
        C::App,
        E,
        A::WriteFile,
    )
    .both(&["ctrl+s"])
    .global(),
    Entry::new(
        "save_all",
        "Save all",
        "Write every note with unsaved changes",
        C::App,
        E,
        A::WriteAll,
    )
    .std(&["ctrl+alt+s"])
    .vim(&["g W", "ctrl+alt+s"])
    .global(),
    Entry::new(
        "open_help",
        "Help",
        "List every key binding of the active profile",
        C::App,
        E,
        A::OpenHelp,
    )
    .std(&["alt+?"])
    .vim(&["g ?", "alt+?"])
    .global(),
    Entry::new(
        "open_settings",
        "Settings",
        "Block settings when on a block, the Settings page elsewhere",
        C::App,
        E,
        A::OpenSettings,
    )
    .both(&["alt+,"])
    .global(),
    Entry::new(
        "open_vault_picker",
        "Switch vault",
        "Open, create or clone a vault",
        C::App,
        E,
        A::OpenVaultPicker,
    )
    .both(&["alt+;"])
    .global(),
    Entry::new(
        "toggle_editor_mode",
        "Toggle vim / standard",
        "Switch the editing profile; one chord shared by both profiles",
        C::App,
        Ctx::ALL,
        A::ToggleEditorMode,
    )
    .both(&[])
    .stored(Storage::EditorToggle),
    // Movement (Standard).
    Entry::new(
        "move_up",
        "Move up",
        "Cursor one line up",
        C::Movement,
        E,
        A::Motion(M::Up, 1),
    )
    .std(&["up"]),
    Entry::new(
        "move_down",
        "Move down",
        "Cursor one line down",
        C::Movement,
        E,
        A::Motion(M::Down, 1),
    )
    .std(&["down"]),
    Entry::new(
        "move_left",
        "Move left",
        "Cursor one character left",
        C::Movement,
        E,
        A::Motion(M::Left, 1),
    )
    .std(&["left"]),
    Entry::new(
        "move_right",
        "Move right",
        "Cursor one character right",
        C::Movement,
        E,
        A::Motion(M::Right, 1),
    )
    .std(&["right"]),
    Entry::new(
        "move_line_start",
        "Line start",
        "Cursor to the start of the line",
        C::Movement,
        E,
        A::Motion(M::LineStart, 1),
    )
    .std(&["home"]),
    Entry::new(
        "move_line_end",
        "Line end",
        "Cursor to the end of the line",
        C::Movement,
        E,
        A::Motion(M::LineEnd, 1),
    )
    .std(&["end"]),
    Entry::new(
        "move_page_up",
        "Half page up",
        "Scroll the cursor half a page up",
        C::Movement,
        E,
        A::Motion(M::HalfPageUp, 1),
    )
    .std(&["pageup"]),
    Entry::new(
        "move_page_down",
        "Half page down",
        "Scroll the cursor half a page down",
        C::Movement,
        E,
        A::Motion(M::HalfPageDown, 1),
    )
    .std(&["pagedown"]),
    // Selection (Standard).
    Entry::new(
        "select_up",
        "Select up",
        "Extend the selection one line up",
        C::Selection,
        E,
        A::SelectExtend(M::Up),
    )
    .std(&["shift+up"]),
    Entry::new(
        "select_down",
        "Select down",
        "Extend the selection one line down",
        C::Selection,
        E,
        A::SelectExtend(M::Down),
    )
    .std(&["shift+down"]),
    Entry::new(
        "select_left",
        "Select left",
        "Extend the selection one character left",
        C::Selection,
        E,
        A::SelectExtend(M::Left),
    )
    .std(&["shift+left"]),
    Entry::new(
        "select_right",
        "Select right",
        "Extend the selection one character right",
        C::Selection,
        E,
        A::SelectExtend(M::Right),
    )
    .std(&["shift+right"]),
    Entry::new(
        "select_line_start",
        "Select to line start",
        "Extend the selection to the start of the line",
        C::Selection,
        E,
        A::SelectExtend(M::LineStart),
    )
    .std(&["shift+home"]),
    Entry::new(
        "select_line_end",
        "Select to line end",
        "Extend the selection to the end of the line",
        C::Selection,
        E,
        A::SelectExtend(M::LineEnd),
    )
    .std(&["shift+end"]),
    // Editing.
    Entry::new(
        "insert_newline",
        "New line",
        "Break the line; on a result row, open it",
        C::Editing,
        E,
        A::InsertNewline,
    )
    .std(&["enter"]),
    Entry::new(
        "delete_back",
        "Delete backward",
        "Delete the selection or the character before the cursor",
        C::Editing,
        E,
        A::DeleteBackwardStandard,
    )
    .std(&["backspace"]),
    Entry::new(
        "delete_forward",
        "Delete forward",
        "Delete the character after the cursor",
        C::Editing,
        E,
        A::DeleteForward,
    )
    .std(&["delete"]),
    Entry::new(
        "trigger_completion",
        "Completion",
        "Open the completion popup at the cursor (vim: insert mode)",
        C::Editing,
        E,
        A::TriggerCompletion,
    )
    .both(&["ctrl+space"])
    .insert_only(),
    // Clipboard & undo (Standard).
    Entry::new(
        "copy",
        "Copy",
        "Copy the selection; with nothing selected, quit",
        C::Clipboard,
        E,
        A::Copy,
    )
    .std(&["ctrl+c"]),
    Entry::new("cut", "Cut", "Cut the selection", C::Clipboard, E, A::Cut).std(&["ctrl+x"]),
    Entry::new(
        "paste",
        "Paste",
        "Paste from the system clipboard",
        C::Clipboard,
        E,
        A::PasteSystem,
    )
    .std(&["ctrl+v"]),
    Entry::new(
        "undo",
        "Undo",
        "Undo the last change",
        C::Clipboard,
        E,
        A::Undo,
    )
    .std(&["ctrl+z"]),
    Entry::new(
        "redo",
        "Redo",
        "Redo the last undone change",
        C::Clipboard,
        E,
        A::Redo,
    )
    .std(&["ctrl+y"]),
];
