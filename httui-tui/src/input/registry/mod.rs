//! The action registry — single source of truth for every key binding.
//!
//! Each [`Entry`] is one remappable command: a stable id (its config
//! key), a label, a one-line description, a category, the contexts it
//! applies in, and its default Standard and Vim bindings. The runtime
//! keymap ([`keymap::Keymap`]), the Settings → Keymaps page, the help
//! modal and every on-screen hint read this table, so a binding is
//! never spelled in two places.
//!
//! Keys that are not remappable — the vim grammar (motions, operators,
//! counts), sidebar navigation, keys inside pickers — are listed as
//! [`Builtin`] rows so the Settings page and the help modal still show
//! them.

mod actions_blocks;
mod actions_edit;
mod builtins;
pub mod conflicts;
pub mod hints;
pub mod keymap;
pub mod runtime;
pub mod seq;

use std::sync::OnceLock;

use crate::config::EditorMode;
use crate::input::action::Action;

pub use builtins::{builtins, CANCEL_RUN};

/// Settings / help grouping, in display order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Category {
    Blocks,
    BlocksView,
    Panes,
    Search,
    Environments,
    Git,
    App,
    Movement,
    Selection,
    Editing,
    Clipboard,
    VimGrammar,
    FileTree,
    Dialogs,
}

impl Category {
    pub const ALL: [Category; 14] = [
        Category::Blocks,
        Category::BlocksView,
        Category::Panes,
        Category::Search,
        Category::Environments,
        Category::Git,
        Category::App,
        Category::Movement,
        Category::Selection,
        Category::Editing,
        Category::Clipboard,
        Category::VimGrammar,
        Category::FileTree,
        Category::Dialogs,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Category::Blocks => "Blocks",
            Category::BlocksView => "BLOCKS view",
            Category::Panes => "Panes & tabs",
            Category::Search => "Search & navigation",
            Category::Environments => "Environments & connections",
            Category::Git => "Git",
            Category::App => "App",
            Category::Movement => "Movement",
            Category::Selection => "Selection",
            Category::Editing => "Editing",
            Category::Clipboard => "Clipboard & undo",
            Category::VimGrammar => "Vim grammar",
            Category::FileTree => "File tree",
            Category::Dialogs => "Pickers & dialogs",
        }
    }
}

/// Where a binding applies. BLOCKS contexts sit above the editor: while
/// the BLOCKS pane has focus its keys win, and a key it leaves unbound
/// falls through to the editor's bindings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Ctx(u8);

impl Ctx {
    /// The DOC editor, and the fallback of the BLOCKS contexts.
    pub const EDITOR: Ctx = Ctx(1);
    /// BLOCKS view, no field open.
    pub const NAV: Ctx = Ctx(2);
    /// BLOCKS view on an HTTP key/value table (above NAV).
    pub const TABLE: Ctx = Ctx(4);
    /// BLOCKS view with a field open for editing.
    pub const EDIT: Ctx = Ctx(8);
    /// The file-tree sidebar.
    pub const TREE: Ctx = Ctx(16);
    pub const ALL: Ctx = Ctx(31);

    pub const fn union(self, other: Ctx) -> Ctx {
        Ctx(self.0 | other.0)
    }

    pub fn intersects(self, other: Ctx) -> bool {
        self.0 & other.0 != 0
    }

    /// Human names, for the Settings detail panel.
    pub fn labels(self) -> Vec<&'static str> {
        [
            (Ctx::EDITOR, "editor"),
            (Ctx::NAV, "BLOCKS nav"),
            (Ctx::TABLE, "BLOCKS table"),
            (Ctx::EDIT, "BLOCKS field"),
            (Ctx::TREE, "file tree"),
        ]
        .into_iter()
        .filter(|(c, _)| self.intersects(*c))
        .map(|(_, l)| l)
        .collect()
    }
}

/// Editing profile a binding belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Profile {
    Standard,
    Vim,
}

impl Profile {
    pub const BOTH: [Profile; 2] = [Profile::Standard, Profile::Vim];

    pub fn label(self) -> &'static str {
        match self {
            Profile::Standard => "Standard",
            Profile::Vim => "Vim",
        }
    }

    pub fn other(self) -> Profile {
        match self {
            Profile::Standard => Profile::Vim,
            Profile::Vim => Profile::Standard,
        }
    }
}

impl From<EditorMode> for Profile {
    fn from(mode: EditorMode) -> Self {
        match mode {
            EditorMode::Standard => Profile::Standard,
            EditorMode::Vim => Profile::Vim,
        }
    }
}

/// Where an entry's binding is persisted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Storage {
    /// `[keymap]` / `[keymap.vim]`, keyed by the entry id.
    Keymap,
    /// `editor.toggle_mode_key`, one chord shared by both profiles and
    /// matched before any context.
    EditorToggle,
}

/// One remappable command.
#[derive(Debug, Clone, Copy)]
pub struct Entry {
    pub id: &'static str,
    pub label: &'static str,
    pub desc: &'static str,
    pub category: Category,
    pub ctx: Ctx,
    /// Its command-key bindings also fire in vim's insert / visual /
    /// prompt modes and in the file tree.
    pub global: bool,
    /// Vim bindings fire only in insert mode.
    pub insert_only: bool,
    /// Default Standard bindings; `None` = not a Standard command.
    pub std: Option<&'static [&'static str]>,
    /// Default Vim bindings; `None` = not a Vim command.
    pub vim: Option<&'static [&'static str]>,
    pub action: Action,
    pub storage: Storage,
}

impl Entry {
    pub const fn new(
        id: &'static str,
        label: &'static str,
        desc: &'static str,
        category: Category,
        ctx: Ctx,
        action: Action,
    ) -> Entry {
        Entry {
            id,
            label,
            desc,
            category,
            ctx,
            global: false,
            insert_only: false,
            std: None,
            vim: None,
            action,
            storage: Storage::Keymap,
        }
    }

    pub const fn std(self, keys: &'static [&'static str]) -> Entry {
        Entry {
            std: Some(keys),
            ..self
        }
    }

    pub const fn vim(self, keys: &'static [&'static str]) -> Entry {
        Entry {
            vim: Some(keys),
            ..self
        }
    }

    pub const fn both(self, keys: &'static [&'static str]) -> Entry {
        Entry {
            std: Some(keys),
            vim: Some(keys),
            ..self
        }
    }

    pub const fn global(self) -> Entry {
        Entry {
            global: true,
            ..self
        }
    }

    pub const fn insert_only(self) -> Entry {
        Entry {
            insert_only: true,
            ..self
        }
    }

    pub const fn stored(self, storage: Storage) -> Entry {
        Entry { storage, ..self }
    }

    /// Built-in bindings for `profile`, `None` when the entry is not a
    /// command of that profile.
    pub fn defaults(&self, profile: Profile) -> Option<&'static [&'static str]> {
        match profile {
            Profile::Standard => self.std,
            Profile::Vim => self.vim,
        }
    }

    pub fn available(&self, profile: Profile) -> bool {
        self.defaults(profile).is_some()
    }
}

/// A key that is not remappable, listed so nothing is hidden.
#[derive(Debug, Clone, Copy)]
pub struct Builtin {
    pub label: &'static str,
    pub desc: &'static str,
    pub category: Category,
    pub ctx: Ctx,
    /// Keys in config.toml spelling; ones that parse take part in
    /// conflict checks, the rest (`"1…9"`) are display-only.
    pub std: &'static [&'static str],
    pub vim: &'static [&'static str],
    pub why: &'static str,
}

impl Builtin {
    pub fn keys(&self, profile: Profile) -> &'static [&'static str] {
        match profile {
            Profile::Standard => self.std,
            Profile::Vim => self.vim,
        }
    }
}

/// Every remappable entry. Indices are stable for the process lifetime.
pub fn entries() -> &'static [Entry] {
    static ALL: OnceLock<Vec<Entry>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut v: Vec<Entry> = Vec::new();
        v.extend_from_slice(actions_blocks::ENTRIES);
        v.extend_from_slice(actions_edit::ENTRIES);
        v
    })
}

pub fn find(id: &str) -> Option<&'static Entry> {
    entries().iter().find(|e| e.id == id)
}

pub fn index_of(id: &str) -> Option<usize> {
    entries().iter().position(|e| e.id == id)
}

#[cfg(test)]
#[path = "registry_tests.rs"]
mod tests;
