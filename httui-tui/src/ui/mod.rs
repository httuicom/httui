//! Editor render pipeline: layout → clip to viewport → dispatch
//! per-segment renderer → cursor → status bar.

mod anchor;
pub(crate) mod ansi;
mod block_history;
mod block_template_picker;
mod blocks;
pub(crate) mod blocks_hints;
mod blocks_unsaved_prompt;
mod blocks_view;
mod clip;
mod completion_popup;
mod confirm_prompt;
mod connection_form;
mod connections_page;
mod content_search;
mod cursor;
mod db_export_picker;
pub mod db_row_detail;
mod db_settings_modal;
mod document;
mod environment_picker;
/// Clone-env form renderer (extracted from `envs_page`).
mod envs_clone;
mod envs_page;
mod git_branch_picker;
mod git_conflict_resolver;
mod git_log_page;
mod git_panel;
mod git_panel_form;
mod git_panel_history;
mod git_set_upstream_confirm;
pub mod help;
mod hover_markdown;
mod hover_popup;
pub mod http_response_detail;
pub(crate) mod lsp_status;
pub(crate) mod modal_frame;
pub(crate) mod modal_hints;
mod overlay;
pub(crate) mod palette;
mod pane_tree;
mod prose;
mod quickopen;
mod render_modals;
mod render_root;
/// Settings page (Keymaps / Theme / Editor).
pub mod settings_keymaps;
mod settings_page;
mod sidebar_panel;
mod status;
mod tab_picker;
pub(crate) mod tabs;
mod text_input;
/// Runtime palette + named presets consumed by `palette.rs`.
pub mod theme;
mod tree;
/// "Used in N" panel for the var selected in EnvsPage.
mod var_uses_panel;
pub(crate) mod vault_clone_form;
pub(crate) mod vault_create_form;
mod vault_missing_secrets;
pub(crate) mod vault_open_picker;
mod vault_picker;

pub use render_root::render;

pub(crate) use anchor::BlockAnchor;
pub(crate) use document::{render_document, render_document_no_cursor};
pub(crate) use overlay::{current_visual_overlay, overlay_visual_selection, VisualOverlay};
pub(crate) use pane_tree::{render_empty_state_inline, render_pane_tree};
pub(crate) use status::running_chip_label;
pub(crate) use text_input::render_field;
