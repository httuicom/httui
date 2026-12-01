//! Footer key hints of every modal, one table per surface. These are
//! the modals' own keys (handled by `crate::modal`, not rebindable);
//! `modal_frame::hint_line` paints them in the BLOCKS status-bar look.
//! `q` closes every modal that has no text to type into (see
//! `modal::close_keys`), so those tables say `Esc/q`.

pub type Hints = &'static [(&'static str, &'static str)];

pub const BLOCK_HISTORY: Hints = &[("j/k", "move"), ("Esc/q", "close")];
pub const BLOCK_TEMPLATES: Hints = &[("j/k", "move"), ("Enter", "insert"), ("Esc/q", "close")];
pub const CONTENT_SEARCH: Hints = &[("↑↓", "move"), ("Enter", "open"), ("Esc", "close")];
pub const DB_EXPORT: Hints = &[("j/k", "move"), ("Enter", "copy"), ("Esc/q", "close")];
pub const DB_ROW_DETAIL: Hints = &[
    ("Esc/q", "close"),
    ("hjkl", "move"),
    ("gg G", "top/bottom"),
    ("y{m}", "yank"),
    ("Y", "copy row as JSON"),
];
pub const HTTP_RESPONSE_DETAIL: Hints = &[
    ("Esc/q", "close"),
    ("hjkl", "move"),
    ("gg G", "top/bottom"),
    ("y{m}", "yank"),
    ("Y", "copy body"),
];
pub const FORM_FIELDS: Hints = &[("Tab", "next"), ("Enter", "save"), ("Esc", "cancel")];
pub const FORM_FIELD: Hints = &[("Enter", "save"), ("Esc", "cancel")];
pub const ENV_PICKER: Hints = &[
    ("j/k", "move"),
    ("1-9", "pick"),
    ("Enter", "activate"),
    ("Esc/q", "close"),
];
pub const HELP: Hints = &[("j/k", "move"), ("g/G", "top/bottom"), ("Esc/q", "close")];
pub const SETTINGS: Hints = &[
    ("Tab", "section"),
    ("j/k", "move"),
    ("Enter", "change"),
    ("-", "back"),
    ("Esc/q", "close"),
];
pub const KEYMAPS: Hints = &[
    ("Enter", "change"),
    ("a", "add"),
    ("d", "remove"),
    ("r", "reset"),
    ("←/→", "column"),
    ("/", "search"),
    ("Space", "fold"),
    ("Tab", "section"),
    ("Esc", "close"),
];
pub const KEYMAP_CAPTURE: Hints = &[("any chord", "bind"), ("Esc", "cancel")];
pub const KEYMAP_CAPTURE_VIM: Hints = &[
    ("keys", "sequence"),
    ("Enter", "finish"),
    ("Bksp", "undo key"),
    ("Esc", "cancel"),
];
pub const KEYMAP_SEARCH: Hints = &[("type", "filter"), ("Enter", "keep"), ("Esc", "clear")];
pub const TAB_PICKER: Hints = &[("j/k", "move"), ("Enter", "switch"), ("Esc/q", "close")];
pub const VAULT_CLONE: Hints = &[("Tab", "next"), ("Enter", "clone"), ("Esc", "cancel")];
pub const VAULT_CREATE: Hints = &[("Tab", "next"), ("Enter", "create"), ("Esc", "cancel")];
pub const MISSING_SECRETS: Hints = &[
    ("j/k", "move"),
    ("Enter", "edit"),
    ("s", "skip"),
    ("Esc/q", "close"),
];
pub const VAULT_OPEN: Hints = &[
    ("j/k", "move"),
    ("Enter", "descend"),
    ("o", "open as vault"),
    ("Bksp", "up"),
    ("Esc/q", "close"),
];
pub const VAULT_PICKER_VERBS: Hints = &[("n", "new"), ("c", "clone"), ("o", "open")];
pub const VAULT_PICKER: Hints = &[("j/k", "move"), ("Enter", "switch"), ("Esc/q", "close")];
pub const CONNECTIONS_PAGE: Hints = &[
    ("n", "new"),
    ("e", "edit"),
    ("t", "test"),
    ("D", "delete"),
    ("o/O", "override"),
    ("Esc/q", "close"),
];
pub const ENVS_PAGE_ENVS: Hints = &[
    ("Tab", "vars"),
    ("1-9/a", "activate"),
    ("n", "new"),
    ("e", "edit"),
    ("c", "clone"),
    ("D", "delete"),
    ("Esc/q", "close"),
];
pub const ENVS_PAGE_VARS: Hints = &[
    ("Tab", "envs"),
    ("j/k", "move"),
    ("n", "new var"),
    ("e", "edit"),
    ("D", "delete"),
    ("Esc/q", "close"),
];
pub const ENV_CLONE: Hints = &[
    ("Tab", "next"),
    ("space", "toggle"),
    ("a", "all/none"),
    ("Enter", "clone"),
    ("Esc", "cancel"),
];
pub const CONNECTION_FORM: Hints = &[("Tab", "next"), ("Enter", "save"), ("Esc", "cancel")];
pub const CONFIRM: Hints = &[("y/Enter", "confirm"), ("n/Esc/q", "cancel")];
pub const CONFLICT_RESOLVER: Hints = &[
    ("1", "base"),
    ("2", "ours"),
    ("3", "theirs"),
    ("j/k", "file"),
    ("Esc/q", "close"),
];
pub const SET_UPSTREAM: Hints = &[("y/Enter", "push -u"), ("n/Esc/q", "cancel")];
