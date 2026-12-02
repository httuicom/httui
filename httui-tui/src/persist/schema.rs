//! On-disk shape of the TUI session (`tui-session.toml`, next to
//! `user.toml`). TUI-owned on purpose: the desktop app rewrites
//! `user.toml` wholesale, and this schema grows with TUI-only state
//! (cursor, scroll, every tab) that no other surface reads.
//!
//! Blocks are referenced by vault-relative file + `alias`/`line_start`
//! (core's `BlockSelection`) so a `.md` edited between sessions
//! degrades to "no selection" instead of pointing at the wrong block.

use std::collections::BTreeMap;

use httui_core::vault_config::{BlockSelection, SidebarPos};
use serde::{Deserialize, Serialize};

/// Whole file: one entry per canonical vault path.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct SessionFile {
    #[serde(default)]
    pub vaults: BTreeMap<String, VaultSession>,
}

/// Everything needed to reopen a vault where the user left it. DOC and
/// BLOCKS views share the same tab/pane tree, so `tabs` covers both.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct VaultSession {
    /// View of the focused pane: `"doc"` or `"blocks"`; anything else
    /// reads as DOC. Panes saved without their own view fall back to it.
    #[serde(default)]
    pub last_view: String,
    #[serde(default)]
    pub sidebar_open: bool,
    /// Sidebar tree expansion: vault-relative directories, plus files
    /// when the tree lists blocks (BLOCKS view). Sorted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tree_expanded: Vec<String>,
    /// BLOCKS sidebar state. `Some` once BLOCKS view was used, so the
    /// sidebar comes back as left even when the session ended in DOC.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocks: Option<BlocksSidebarSnapshot>,
    /// File tabs, left to right.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tabs: Vec<TabSnapshot>,
    #[serde(default)]
    pub active_tab: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct BlocksSidebarSnapshot {
    /// Vault-relative paths of files expanded in the BLOCKS sidebar.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub expanded_files: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<SidebarPos>,
}

/// One file tab: its pane tree plus the focus path (`0` = first child,
/// `1` = second) down to the focused leaf.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct TabSnapshot {
    pub root: PaneSnapshot,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub focused: Vec<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum PaneSnapshot {
    Leaf(LeafSnapshot),
    Split(SplitSnapshot),
}

impl Default for PaneSnapshot {
    fn default() -> Self {
        PaneSnapshot::Leaf(LeafSnapshot::default())
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct SplitSnapshot {
    /// `"vertical"` (side by side) or `"horizontal"` (stacked).
    pub direction: String,
    pub ratio: f32,
    pub first: Box<PaneSnapshot>,
    pub second: Box<PaneSnapshot>,
}

/// A pane leaf: one slot holding the pane's state. Sessions written
/// before the single tab bar may hold several — the pane's old strip of
/// BLOCKS tabs, `active_slot` the one shown — and restore opens each
/// extra one as its own tab.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct LeafSnapshot {
    #[serde(default)]
    pub slots: Vec<SlotSnapshot>,
    #[serde(default)]
    pub active_slot: u32,
    /// This pane's view (`"doc"` / `"blocks"`). Absent in sessions
    /// written before views were per pane.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<String>,
}

/// Per-slot state: the open document with its cursor and scroll, and
/// the BLOCKS-view selection inside it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SlotSnapshot {
    /// Vault-relative path of the open document.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<CursorSnapshot>,
    #[serde(default)]
    pub viewport_top: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block: Option<BlockSelection>,
    #[serde(default)]
    pub region: u32,
    #[serde(default)]
    pub row: u32,
    #[serde(default = "default_col")]
    pub col: u32,
}

impl Default for SlotSnapshot {
    fn default() -> Self {
        Self {
            file: None,
            cursor: None,
            viewport_top: 0,
            block: None,
            region: 0,
            row: 0,
            col: default_col(),
        }
    }
}

fn default_col() -> u32 {
    1
}

/// Document cursor: segment index + char offset inside it (row for
/// `result`). Validated against the reloaded document on restore.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct CursorSnapshot {
    pub kind: CursorKind,
    pub segment: u32,
    pub pos: u32,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum CursorKind {
    Prose,
    Block,
    Result,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_pane_tree_is_one_leaf() {
        assert!(matches!(PaneSnapshot::default(), PaneSnapshot::Leaf(_)));
    }
}
