//! Popup / picker / template open-state.
//!
//! Mechanically extracted from `app.rs` (tui-v2 vertical 1, fase 2
//! p1-picker_state) — pure code move, no behavior change. Re-exported
//! from `app/mod.rs` so the `crate::app::*` picker call sites keep
//! resolving. Exercised via the `commands::*` picker-open paths and
//! the dispatch integration tests.

use std::path::PathBuf;

/// Open instance of the connection picker popup. Anchored to the
/// DB block at `segment_idx` (the cursor was on it when the picker
/// opened); `connections` is the list pulled from `httui-core`'s
/// connection registry; `selected` indexes into it. The renderer
/// paints the popup just below the block (or above when there's no
/// room) — see `ui::connection_picker`.
#[derive(Debug)]
pub struct ConnectionPickerState {
    pub segment_idx: usize,
    pub connections: Vec<ConnectionEntry>,
    pub selected: usize,
}

/// V3 P3 (2026-05-23): inline create form. Opened by `n` inside
/// the Connections page (`Modal::Connections`). Submits to
/// `ConnectionsStore::create`; success closes the form and reloads
/// the page. The driver/readonly/text fields share a flat `focus`
/// cursor so Tab/Shift-Tab can cycle uniformly.
#[derive(Debug, Default)]
pub struct ConnectionFormState {
    pub name: crate::vim::lineedit::LineEdit,
    /// 0=postgres, 1=mysql, 2=sqlite. See `DRIVER_OPTIONS`.
    pub driver_idx: usize,
    pub host: crate::vim::lineedit::LineEdit,
    pub port: crate::vim::lineedit::LineEdit,
    pub database_name: crate::vim::lineedit::LineEdit,
    pub username: crate::vim::lineedit::LineEdit,
    pub password: crate::vim::lineedit::LineEdit,
    pub description: crate::vim::lineedit::LineEdit,
    pub is_readonly: bool,
    pub focus: ConnectionFormFocus,
    pub error: Option<String>,
    /// V3 P4.2 (2026-05-23): mode flag.
    /// `None` → create (calls `store.create`).
    /// `Some(name)` → edit the named entry (calls `store.update`).
    /// Used by the renderer to title the popup and by the submit
    /// handler to pick the right store action.
    pub editing: Option<String>,
    /// When `true`, submit writes into `App.session_overrides` instead
    /// of `store.update`; the underlying connection is never mutated.
    /// Implies `editing.is_some()`.
    pub is_session_override: bool,
    /// Open editor on the focused text field.
    pub input: Option<super::TextInput>,
}

impl ConnectionFormState {
    pub fn new() -> Self {
        Self::default()
    }

    /// V3 P4.2: build a pre-filled form for editing `detail`. The
    /// password field stays empty — `None` on submit means "keep
    /// existing" (per `UpdateConnectionInput` semantics), matching
    /// the desktop's behavior of not exposing the keychain value.
    pub fn for_edit(detail: &ConnectionDetail) -> Self {
        use crate::vim::lineedit::LineEdit;
        let driver_idx = DRIVER_OPTIONS
            .iter()
            .position(|d| *d == detail.driver)
            .unwrap_or(0);
        Self {
            name: LineEdit::from_str(detail.name.clone()),
            driver_idx,
            host: detail
                .host
                .as_ref()
                .map(LineEdit::from_str)
                .unwrap_or_default(),
            port: detail
                .port
                .map(|p| LineEdit::from_str(p.to_string()))
                .unwrap_or_default(),
            database_name: detail
                .database_name
                .as_ref()
                .map(LineEdit::from_str)
                .unwrap_or_default(),
            username: detail
                .username
                .as_ref()
                .map(LineEdit::from_str)
                .unwrap_or_default(),
            password: LineEdit::new(),
            description: detail
                .description
                .as_ref()
                .map(LineEdit::from_str)
                .unwrap_or_default(),
            is_readonly: detail.is_readonly,
            focus: ConnectionFormFocus::Name,
            error: None,
            editing: Some(detail.name.clone()),
            is_session_override: false,
            input: None,
        }
    }
}

/// Tab order — flat list so focus cycling is just modular increment.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionFormFocus {
    #[default]
    Name,
    Driver,
    Host,
    Port,
    Database,
    Username,
    Password,
    Readonly,
    Description,
}

pub const DRIVER_OPTIONS: &[&str] = &["postgres", "mysql", "sqlite"];

impl ConnectionFormFocus {
    pub const ORDER: &'static [Self] = &[
        Self::Name,
        Self::Driver,
        Self::Host,
        Self::Port,
        Self::Database,
        Self::Username,
        Self::Password,
        Self::Readonly,
        Self::Description,
    ];

    pub fn next(self) -> Self {
        let idx = Self::ORDER.iter().position(|f| *f == self).unwrap_or(0);
        Self::ORDER[(idx + 1) % Self::ORDER.len()]
    }

    pub fn prev(self) -> Self {
        let idx = Self::ORDER.iter().position(|f| *f == self).unwrap_or(0);
        let len = Self::ORDER.len();
        Self::ORDER[(idx + len - 1) % len]
    }
}

/// V3 P5.1 (2026-05-23): vault grep snapshot for "this connection
/// is referenced by:" displayed in the page's detail pane.
/// Re-exports the core type so both state and renderer live on a
/// single import surface.
pub use httui_core::connection_uses::ConnectionUse;

/// Open instance of the **Connections page** — the dedicated
/// master-detail screen opened by `gC` / `Alt+P` (V3, 2026-05-23).
/// Unlike `ConnectionPickerState` (anchored popup for swapping a
/// block's connection), this is a fullscreen modal listing every
/// connection in `<vault>/connections.toml` with a detail panel for
/// the highlighted row. `connections` is a snapshot at open-time;
/// callers invoke `reload()` after mutating the store.
#[derive(Debug, Default)]
pub struct ConnectionsPageState {
    pub connections: Vec<ConnectionDetail>,
    pub selected: usize,
    /// V3 P5.1 (2026-05-23): vault-grep snapshot for `connections[selected]`
    /// — `nota.md:line` rows for fences referencing the highlighted
    /// connection by name. Refreshed on open + on cursor move.
    pub uses: Vec<ConnectionUse>,
}

// V4 P2 (2026-05-23) — Vars + Envs page state.

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum EnvsPaneFocus {
    #[default]
    Envs,
    Vars,
}

#[derive(Debug, Clone)]
pub struct EnvSummary {
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct VarRow {
    pub key: String,
    pub value: String,
    pub is_secret: bool,
}

#[derive(Debug, Default)]
pub struct EnvsPageState {
    pub envs: Vec<EnvSummary>,
    pub active: Option<String>,
    pub selected_env: usize,
    pub vars: Vec<VarRow>,
    pub selected_var: usize,
    pub focus: EnvsPaneFocus,
    /// V4 P7: vault-grep da var selecionada (`{{KEY}}` / `{{KEY.path}}`
    /// em qualquer `.md`). Re-popula quando var cursor muda.
    pub var_uses: Vec<httui_core::var_uses::VarUseEntry>,
}

#[derive(Debug, Default)]
pub struct EnvFormState {
    pub name: crate::vim::lineedit::LineEdit,
    pub editing: Option<String>,
    pub error: Option<String>,
    /// Open editor on the name field (see `app::form_input`).
    pub input: Option<super::TextInput>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum VarFormFocus {
    #[default]
    Key,
    Value,
    Secret,
}

#[derive(Debug, Default)]
pub struct VarFormState {
    pub env_name: String,
    pub key: crate::vim::lineedit::LineEdit,
    pub value: crate::vim::lineedit::LineEdit,
    pub is_secret: bool,
    pub focus: VarFormFocus,
    /// Some(original_key) → edit mode (renames not supported).
    pub editing: Option<String>,
    pub error: Option<String>,
    /// Open editor on the focused Key / Value field.
    pub input: Option<super::TextInput>,
}

impl VarFormFocus {
    pub fn next(self) -> Self {
        match self {
            Self::Key => Self::Value,
            Self::Value => Self::Secret,
            Self::Secret => Self::Key,
        }
    }
    pub fn prev(self) -> Self {
        match self {
            Self::Key => Self::Secret,
            Self::Value => Self::Key,
            Self::Secret => Self::Value,
        }
    }
}

/// V4 P5: linha do checklist de vars no clone form. `checked=true`
/// significa "copie esta var para o env destino"; default ON pra
/// todas as vars do env source.
#[derive(Debug, Clone)]
pub struct CloneVarRow {
    pub key: String,
    pub value: String,
    pub is_secret: bool,
    pub checked: bool,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum EnvCloneFormFocus {
    #[default]
    Name,
    Vars,
}

/// V4 P5: clone-env form. Aberto por `c` na env-focused EnvsPage.
/// `name` = LineEdit do nome destino; `vars` = checklist de vars do
/// source (default todas ON). `Tab` alterna foco Name↔Vars; em Vars,
/// `j`/`k` navegam, `space` toggla. `Enter` cria env + bulk set_var.
#[derive(Debug, Default)]
pub struct EnvCloneFormState {
    pub source: String,
    pub name: crate::vim::lineedit::LineEdit,
    pub vars: Vec<CloneVarRow>,
    pub selected_var: usize,
    pub focus: EnvCloneFormFocus,
    pub error: Option<String>,
    /// Open editor on the name field while it has focus.
    pub input: Option<super::TextInput>,
}

/// Full detail of one connection — superset of `ConnectionEntry`
/// (which carries only the picker's needs). The Connections page
/// shows every public field in the right pane.
#[derive(Debug, Clone)]
pub struct ConnectionDetail {
    pub name: String,
    pub driver: String,
    pub host: Option<String>,
    pub port: Option<u16>,
    pub database_name: Option<String>,
    pub username: Option<String>,
    pub has_password: bool,
    pub ssl_mode: Option<String>,
    pub is_readonly: bool,
    pub description: Option<String>,
}

/// Lightweight snapshot of one connection — the picker only needs
/// the id (to write back to the fence) and the human label (to
/// show in the list). Cloned out of `httui-core`'s registry at
/// open-time so the picker doesn't hold a borrow on the pool
/// manager while it's up.
#[derive(Debug, Clone)]
pub struct ConnectionEntry {
    pub id: String,
    pub name: String,
    pub kind: String,
}

/// Open instance of the tab picker (`gb`). Lists every tab in the
/// `TabBar` by its focused-leaf path. Cloned at open-time so the
/// picker doesn't hold a borrow on `TabBar` while it's up; the user
/// can keep typing if a future iteration adds search.
#[derive(Debug)]
pub struct TabPickerState {
    pub entries: Vec<TabPickerEntry>,
    pub selected: usize,
}

/// One row in the tab picker. `idx` is the back-pointer into
/// `TabBar.tabs` (the picker passes it to `set_active` on confirm).
/// `label` is the path or `(no file)`; `dirty` mirrors the document's
/// dirty flag so the renderer can paint a `*` marker.
#[derive(Debug, Clone)]
pub struct TabPickerEntry {
    pub idx: usize,
    pub label: String,
    pub dirty: bool,
}

/// Coordinates of the last block the user kicked a run on. Records
/// both the file path *and* the segment index so `gr` (rerun) can
/// gracefully decline when the user has switched to a different
/// document. Alias is preferred over segment index for resilience —
/// edits above the block shift the index but not the alias.
#[derive(Debug, Clone)]
pub struct LastRunAnchor {
    pub file_path: PathBuf,
    pub segment_idx: usize,
    pub alias: Option<String>,
}

/// One row in the block-template picker. Static / hand-curated —
/// the desktop's slash-command list (`src/lib/codemirror/cm-slash-commands.ts`)
/// has the canonical set; we ship a trimmed V1 with the three most
/// common templates. `text` is the fence to splice into the prose
/// segment; `Document::reparse_prose_at` then promotes it to a
/// `Segment::Block` so the user sees the rendered block immediately.
#[derive(Debug, Clone, Copy)]
pub struct BlockTemplate {
    pub label: &'static str,
    pub text: &'static str,
}

impl BlockTemplate {
    /// V1 template set. Order is "expected frequency" — HTTP GET
    /// first, then HTTP POST (with JSON body skeleton), then a
    /// SQLite query starter. Postgres / MySQL templates can land
    /// later; users with those drivers usually copy from an
    /// existing block anyway.
    pub const ALL: &'static [BlockTemplate] = &[
        BlockTemplate {
            label: "HTTP GET",
            text: "```http alias=req1\nGET https://example.com\n```\n",
        },
        BlockTemplate {
            label: "HTTP POST (JSON)",
            text: "```http alias=req1\nPOST https://example.com\nContent-Type: application/json\n\n{}\n```\n",
        },
        BlockTemplate {
            label: "SQLite Query",
            text: "```db-sqlite alias=db1\nSELECT 1;\n```\n",
        },
        BlockTemplate {
            label: "Shell command",
            text: "```shell alias=cmd1 cwd=.\necho hello\n```\n",
        },
    ];

    /// Template text with its `alias=<base>1` bumped to the first
    /// `<base>N` not in `used`, so inserted blocks never share an alias
    /// (refs and run history are alias-keyed).
    pub fn text_with_unique_alias<'a>(&self, used: impl IntoIterator<Item = &'a str>) -> String {
        let Some(start) = self.text.find("alias=") else {
            return self.text.to_string();
        };
        let tail = &self.text[start + "alias=".len()..];
        let alias_len = tail.find(|c: char| c.is_whitespace()).unwrap_or(tail.len());
        let base = tail[..alias_len].trim_end_matches(|c: char| c.is_ascii_digit());
        let used: std::collections::HashSet<&str> = used.into_iter().collect();
        let alias = (1..)
            .map(|n| format!("{base}{n}"))
            .find(|a| !used.contains(a.as_str()))
            .unwrap_or_default();
        format!("{}alias={alias}{}", &self.text[..start], &tail[alias_len..])
    }
}

/// Open instance of the block-template picker (`gN`). The picker
/// lives over the editor, centered (no anchor — the templates aren't
/// tied to a source block). `selected` indexes into `BlockTemplate::ALL`.
#[derive(Debug)]
pub struct BlockTemplatePickerState {
    pub selected: usize,
}

impl BlockTemplatePickerState {
    pub fn new() -> Self {
        Self { selected: 0 }
    }
}

impl Default for BlockTemplatePickerState {
    fn default() -> Self {
        Self::new()
    }
}

/// Open instance of the environment picker popup (`gE`). Lists every
/// row from the `environments` table; `selected` indexes into
/// `entries`. The active env is identified by `active_id` so the
/// renderer can mark it. Confirm flips the active flag in SQLite,
/// refreshes the cached `App.active_env_name`, and dismisses.
#[derive(Debug)]
pub struct EnvironmentPickerState {
    pub entries: Vec<EnvironmentEntry>,
    pub selected: usize,
    /// Id of the currently-active env, if any. Snapshotted at
    /// open-time so the renderer knows which row to flag without
    /// hitting SQLite again. May be stale if the user activates a
    /// different env, but the picker is dismissed on confirm.
    pub active_id: Option<String>,
}

/// Lightweight snapshot of one environment row — only the id (to
/// activate via `set_active_environment`) and the display name (for
/// the list). Cloned out of `httui-core::db::environments` at
/// open-time.
#[derive(Debug, Clone)]
pub struct EnvironmentEntry {
    pub id: String,
    pub name: String,
}

/// open instance of the vault picker. Lists every vault path
/// registered in the SQLite app registry plus a marker for the
/// currently-active one. Confirm calls `App::switch_vault` so the
/// running TUI swaps in-place. Entries are absolute paths; the
/// renderer prettifies (`~/...` collapsing) at paint time.
#[derive(Debug)]
pub struct VaultPickerState {
    pub entries: Vec<String>,
    pub selected: usize,
    pub active: Option<String>,
}

/// first-run secrets modal. Opens automatically after
/// `App::switch_vault` when `scan_missing_secrets` returns refs that
/// have no entry in the local keychain.
///
/// UX: a list with each missing reference + an inline value input.
/// Tab/jk navigate; type to edit the focused row's value; Enter saves
/// to keychain (removes from `pending`); `s` skips (stays in pending
/// so the status-bar badge surfaces it later); Esc/Ctrl-C dismisses
/// (skipped rows remain in pending).
#[derive(Debug)]
pub struct VaultMissingSecretsState {
    pub items: Vec<MissingSecretRow>,
    pub selected: usize,
    pub editing: bool,
    /// Open editor on the selected row's value while `editing`.
    pub input: Option<super::TextInput>,
}

#[derive(Debug, Clone)]
pub struct MissingSecretRow {
    pub keychain_key: String,
    pub label: String,
    /// Kept in the row for future grouping in the UI (connection vs
    /// env). Not consumed yet — silenced to avoid the dead-code
    /// warning while  (badge) hasn't landed.
    #[allow(dead_code)]
    pub kind: httui_core::vault_config::missing_secrets::MissingKind,
    pub value: crate::vim::lineedit::LineEdit,
    pub saved: bool,
}

/// directory navigator opened by `o` inside the vault
/// picker. Lists the current dir's children (`..` always at the top,
/// then sorted dirs, then `.toml`-bearing vaults). Navigation:
/// Enter on a dir descends, Enter on a vault activates (switch_vault),
/// Backspace ascends, Esc closes.
#[derive(Debug)]
pub struct VaultOpenPickerState {
    pub cwd: std::path::PathBuf,
    pub entries: Vec<VaultOpenEntry>,
    pub selected: usize,
}

#[derive(Debug, Clone)]
pub struct VaultOpenEntry {
    pub name: String,
    pub kind: VaultOpenEntryKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultOpenEntryKind {
    /// Synthetic `..` entry — always at top, ascends one level.
    Parent,
    /// Plain directory — Enter descends into it.
    Directory,
    /// Directory with vault markers (httui_core::vault_config::scaffold::is_vault).
    /// Enter activates via App::switch_vault.
    Vault,
}

/// Clone form opened by `c` inside the vault picker.
/// Submits to `httui_core::git::clone::git_clone(url, Some(parent))`,
/// then triggers `App::switch_vault` so the cloned repo becomes
/// the active workspace in-place.
#[derive(Debug, Default)]
pub struct VaultCloneFormState {
    pub url: crate::vim::lineedit::LineEdit,
    pub parent: crate::vim::lineedit::LineEdit,
    pub focus: VaultCloneFormFocus,
    pub error: Option<String>,
    /// Open editor on the focused field (in-app modal only).
    pub input: Option<super::TextInput>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum VaultCloneFormFocus {
    #[default]
    Url,
    Parent,
}

impl VaultCloneFormFocus {
    pub fn next(self) -> Self {
        match self {
            VaultCloneFormFocus::Url => VaultCloneFormFocus::Parent,
            VaultCloneFormFocus::Parent => VaultCloneFormFocus::Url,
        }
    }

    pub fn prev(self) -> Self {
        self.next()
    }
}

/// Create form opened by `n` inside the vault picker.
/// Submits to `httui_core::vault_config::create::create_new_vault`,
/// then triggers `App::switch_vault` so the new workspace becomes
/// active in-place. Validates parent exists and is a directory.
#[derive(Debug, Default)]
pub struct VaultCreateFormState {
    pub parent: crate::vim::lineedit::LineEdit,
    pub name: crate::vim::lineedit::LineEdit,
    pub focus: VaultCreateFormFocus,
    pub error: Option<String>,
    /// Open editor on the focused field (in-app modal only).
    pub input: Option<super::TextInput>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum VaultCreateFormFocus {
    #[default]
    Parent,
    Name,
}

impl VaultCreateFormFocus {
    pub fn next(self) -> Self {
        match self {
            VaultCreateFormFocus::Parent => VaultCreateFormFocus::Name,
            VaultCreateFormFocus::Name => VaultCreateFormFocus::Parent,
        }
    }

    pub fn prev(self) -> Self {
        self.next()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_alias_bumps_past_used_aliases() {
        let get = BlockTemplate::ALL[0];
        assert!(get
            .text_with_unique_alias([])
            .starts_with("```http alias=req1\n"));
        assert!(get
            .text_with_unique_alias(["req1", "db1", "req3"])
            .starts_with("```http alias=req2\n"));
        let db = BlockTemplate::ALL[2];
        assert!(db
            .text_with_unique_alias(["db1", "db2"])
            .starts_with("```db-sqlite alias=db3\n"));
    }

    #[test]
    fn block_template_all_ships_the_v1_set_in_frequency_order() {
        let all = BlockTemplate::ALL;
        assert_eq!(all.len(), 4);
        assert_eq!(all[0].label, "HTTP GET");
        assert_eq!(all[1].label, "HTTP POST (JSON)");
        assert_eq!(all[2].label, "SQLite Query");
        assert_eq!(all[3].label, "Shell command");
    }

    #[test]
    fn block_template_texts_are_valid_fences_that_parse_to_blocks() {
        // Every template's `text` must round-trip through the parser
        // into a single Block segment — otherwise `gN` would splice
        // prose that never gets promoted.
        for tpl in BlockTemplate::ALL {
            let doc = crate::buffer::Document::from_markdown(tpl.text)
                .unwrap_or_else(|_| panic!("template {:?} should parse", tpl.label));
            let blocks = doc.segments().iter().filter(|s| s.is_block()).count();
            assert_eq!(blocks, 1, "template {:?} -> one block", tpl.label);
        }
        // Spot-check the fence kinds.
        assert!(BlockTemplate::ALL[0].text.starts_with("```http"));
        assert!(BlockTemplate::ALL[2].text.starts_with("```db-sqlite"));
        assert!(BlockTemplate::ALL[3].text.starts_with("```shell"));
    }

    #[test]
    fn block_template_is_copy_and_debug() {
        let t = BlockTemplate::ALL[0];
        let copied = t; // Copy — `t` stays usable below.
        assert_eq!(copied.label, "HTTP GET");
        assert_eq!(t.text, copied.text);
        // Debug is derived — keep it covered.
        assert!(format!("{t:?}").contains("HTTP GET"));
    }

    #[test]
    fn block_template_picker_state_new_starts_at_zero() {
        let s = BlockTemplatePickerState::new();
        assert_eq!(s.selected, 0);
    }

    #[test]
    fn block_template_picker_state_default_matches_new() {
        let d = BlockTemplatePickerState::default();
        assert_eq!(d.selected, BlockTemplatePickerState::new().selected);
    }

    #[test]
    fn connection_picker_state_holds_anchor_and_entries() {
        let state = ConnectionPickerState {
            segment_idx: 4,
            connections: vec![
                ConnectionEntry {
                    id: "c1".into(),
                    name: "Local PG".into(),
                    kind: "postgres".into(),
                },
                ConnectionEntry {
                    id: "c2".into(),
                    name: "SQLite".into(),
                    kind: "sqlite".into(),
                },
            ],
            selected: 1,
        };
        assert_eq!(state.segment_idx, 4);
        assert_eq!(state.connections.len(), 2);
        let chosen = &state.connections[state.selected];
        assert_eq!(chosen.id, "c2");
        assert_eq!(chosen.name, "SQLite");
        assert_eq!(chosen.kind, "sqlite");
        // Debug + Clone are derived — exercise them so the derives
        // stay covered.
        let cloned = chosen.clone();
        assert!(format!("{cloned:?}").contains("SQLite"));
    }

    #[test]
    fn tab_picker_state_entry_carries_back_pointer_and_dirty_flag() {
        let state = TabPickerState {
            entries: vec![
                TabPickerEntry {
                    idx: 0,
                    label: "a.md".into(),
                    dirty: false,
                },
                TabPickerEntry {
                    idx: 1,
                    label: "(no file)".into(),
                    dirty: true,
                },
            ],
            selected: 1,
        };
        let row = &state.entries[state.selected];
        assert_eq!(row.idx, 1);
        assert_eq!(row.label, "(no file)");
        assert!(row.dirty);
        assert!(format!("{:?}", row.clone()).contains("no file"));
    }

    #[test]
    fn last_run_anchor_records_path_segment_and_alias() {
        let a = LastRunAnchor {
            file_path: std::path::PathBuf::from("/v/notes.md"),
            segment_idx: 7,
            alias: Some("req1".into()),
        };
        assert_eq!(a.segment_idx, 7);
        assert_eq!(a.alias.as_deref(), Some("req1"));
        let cloned = a.clone();
        assert_eq!(cloned.file_path, std::path::PathBuf::from("/v/notes.md"));
        assert!(format!("{cloned:?}").contains("req1"));
    }

    #[test]
    fn environment_picker_state_marks_active_row() {
        let state = EnvironmentPickerState {
            entries: vec![
                EnvironmentEntry {
                    id: "e1".into(),
                    name: "dev".into(),
                },
                EnvironmentEntry {
                    id: "e2".into(),
                    name: "prod".into(),
                },
            ],
            selected: 0,
            active_id: Some("e2".into()),
        };
        assert_eq!(state.entries.len(), 2);
        assert_eq!(state.active_id.as_deref(), Some("e2"));
        let active = state
            .entries
            .iter()
            .find(|e| Some(&e.id) == state.active_id.as_ref())
            .unwrap();
        assert_eq!(active.name, "prod");
        assert!(format!("{:?}", active.clone()).contains("prod"));
    }
}
