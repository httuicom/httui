//! Vim engine.
//!
//! Modes implemented: `Normal`, `Insert`, `CommandLine`. Round 2 also
//! brings the first ex commands (`:w`, `:q`, `:wq`, `:q!`). Operators,
//! text objects and find/till land later in round 2; visual / search /
//! registers / marks / macros are round 3.

pub mod change;
pub mod dispatch;
pub mod edit;
pub mod ex;
pub mod insert;
pub mod lineedit;
pub mod macro_keys;
pub mod marks;
pub mod mode;
pub mod motions;
pub mod op_paste;
pub mod op_range;
pub mod operator;
pub mod parser;
pub mod quickopen;
pub mod register;
pub mod search;
pub mod source_pos;
pub mod state;
pub mod substitute;
pub mod surround;
pub mod textobject;
pub(crate) mod textobject_ext;
pub mod undo;

// `dispatch::dispatch` is no longer re-exported here: its last
// in-crate caller (`app::handle_key`) moved to
// `crate::input::route::route` (tui-V1 / fase 2 p5). The `dispatch`
// module itself stays public so `crate::vim::dispatch::apply_action`
// (used by `input::apply::replay`) keeps resolving through the facade.
pub use state::VimState;
