//! Action appliers, split by domain. The `apply_action` router in
//! `vim::dispatch` dispatches each `Action` variant to the matching
//! `apply_<group>` here.

pub mod blocks_view;
pub mod completion;
/// Create-connection form handlers.
pub mod connection_form;
/// Join, replace, case, shift, increment and replace mode.
pub mod edit;
/// Connection picker handlers.
/// Activate-env-by-index handler.
pub mod env_activate;
/// Environment picker handlers.
pub mod env_picker;
/// Clone-env form handlers (split from `envs_page`).
pub mod envs_clone;
#[cfg(test)]
mod envs_clone_tests;
pub mod envs_page;
/// Integration tests covering envs_page + envs_clone via real
/// `App` + `EnvironmentsStore` (tempdir).
#[cfg(test)]
mod envs_page_tests;
pub mod git_branch_picker;
pub mod git_conflict_resolver;
pub mod git_log_page;
pub mod git_panel;
pub mod git_share;
/// Marks, macros and insert-mode `Ctrl-R`.
pub mod marks_macros;
pub mod misc;
pub mod modal_detail;
pub mod navigation;
pub mod operator;
pub mod pickers;
pub mod replay;
pub mod result_set;
/// Search prompt execution, `n` / `N`, `*` / `#`.
pub mod search;
/// Settings page handlers (open/close/section/cursor/theme).
mod settings_editor;
/// Settings chord pressed from a block, then again in its settings.
#[cfg(test)]
mod settings_from_block_tests;
/// Settings → Keymaps keys and edits.
mod settings_keymaps;
/// Settings → Keymaps rows and detail panel.
pub mod settings_keymaps_view;
pub mod settings_page;
/// Settings page applier tests — async fixture mirrors `envs_page_tests`.
#[cfg(test)]
mod settings_page_tests;
/// Standard-mode `/` slash-trigger applier.
pub mod slash;
/// Standard-mode Backspace with cross-segment boundary semantics.
pub mod standard_delete;
/// Standard-mode (non-modal) selection + clipboard handlers.
pub mod standard_sel;
/// Standard-mode undo-group snapshot policy.
pub mod standard_undo;
/// `ys` / `ds` / `cs` / visual `S`.
pub mod surround;
/// The tab bar: open a block in a tab, cycle, close, quit.
pub mod tabs;
pub mod tree_nav;
pub mod typing;
/// Vault picker + sub-modals (create / clone / open / missing).
pub mod vault_modals;
/// Vim insert counts / autoindent, undo cursor and motion rules.
pub mod vim_edit;
pub mod window;
