//! Input layer — keymap profiles (standard / vim) over a shared
//! `Action` dispatch.
//!
//! Home of the decoupled input architecture (tui-v2 vertical 1). This
//! module is being populated by a *mechanical* split of
//! `vim/parser.rs` and `vim/dispatch.rs`: every submodule is a pure
//! code move with no logic change, and the existing vim test suite is
//! the safety net (it must stay green without a single test edited).
//!
//! Plan: `docs-llm/tui-v2/vertical-01-input-model.md`. Until the split
//! lands, `vim::parser` / `vim::dispatch` remain thin re-export
//! facades so the ~16 existing call sites need no changes.

pub mod action;
pub mod apply;
pub mod block_swap;
pub mod dispatch;
pub mod keynorm;
pub mod parser;
pub mod registry;
pub mod route;
pub mod scope;
pub mod types;

#[cfg(test)]
mod alt_keys_flow_tests;
#[cfg(test)]
mod blocks_draft_switch_flow_tests;
#[cfg(test)]
mod blocks_layout_flow_tests;
#[cfg(test)]
mod blocks_params_flow_tests;
#[cfg(test)]
mod blocks_tabs_flow_tests;
#[cfg(test)]
mod dispatch_modes_tests;
#[cfg(test)]
mod form_flow_tests;
#[cfg(test)]
mod goal_column_flow_tests;
#[cfg(test)]
mod modal_style_flow_tests;
#[cfg(test)]
mod popups_flow_tests;
#[cfg(test)]
mod ref_runtime_flow_tests;
#[cfg(test)]
mod shell_block_flow_tests;
#[cfg(test)]
mod shell_results_flow_tests;
#[cfg(test)]
mod undo_flow_tests;
#[cfg(test)]
mod view_flow_tests;
#[cfg(test)]
mod vim_diff_tests;
#[cfg(test)]
mod vim_edit_flow_tests;
#[cfg(test)]
mod vim_flow_support_tests;
#[cfg(test)]
pub(crate) mod vim_flow_test;
#[cfg(test)]
mod vim_motion_flow_tests;
#[cfg(test)]
mod vim_operator_flow_tests;
#[cfg(test)]
mod vim_search_flow_tests;
#[cfg(test)]
mod vim_unknown_keys_flow_tests;
