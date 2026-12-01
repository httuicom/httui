//! Block entries: running and inspecting executable blocks from the
//! editor, and the BLOCKS view's navigation / edit / table keys.

use super::{Category as C, Ctx, Entry};
use crate::input::action::Action as A;

const E: Ctx = Ctx::EDITOR;
const NAV: Ctx = Ctx::NAV;
const EDIT: Ctx = Ctx::EDIT;
const TABLE: Ctx = Ctx::TABLE;

pub(super) static ENTRIES: &[Entry] = &[
    // Blocks — from the editor.
    Entry::new(
        "run_block",
        "Run block",
        "Run the block under the cursor",
        C::Blocks,
        E,
        A::RunBlock,
    )
    .std(&["cmd+enter", "alt+r"])
    .vim(&["r", "cmd+enter", "alt+r"])
    .global(),
    Entry::new(
        "rerun_last_block",
        "Rerun last block",
        "Run again the last block run this session, from anywhere",
        C::Blocks,
        E,
        A::RerunLastBlock,
    )
    .std(&["alt+."])
    .vim(&["g r", "alt+."])
    .global(),
    Entry::new(
        "explain_block",
        "Explain query",
        "Run the DB block under the cursor wrapped in EXPLAIN",
        C::Blocks,
        E,
        A::ExplainBlock,
    )
    .std(&["alt+x"])
    .vim(&["ctrl+x", "alt+x"])
    .global(),
    Entry::new(
        "block_settings",
        "Block settings",
        "Settings of the block under the cursor: alias, method, connection, limit, timeout",
        C::Blocks,
        E,
        A::OpenDbSettingsModal,
    )
    .std(&[])
    .vim(&["g s"]),
    Entry::new(
        "open_block_history",
        "Run history",
        "Past runs of the HTTP block under the cursor",
        C::Blocks,
        E,
        A::OpenBlockHistory,
    )
    .std(&["alt+h"])
    .vim(&["g h", "alt+h"])
    .global(),
    Entry::new(
        "open_export_picker",
        "Export result",
        "Copy the DB result or the HTTP request in another format",
        C::Blocks,
        E,
        A::OpenDbExportPicker,
    )
    .std(&["alt+g"])
    .vim(&["g x", "alt+g"])
    .global(),
    Entry::new(
        "copy_as_curl",
        "Copy as cURL",
        "Copy the HTTP block under the cursor as a curl command",
        C::Blocks,
        E,
        A::CopyAsCurl,
    )
    .both(&["ctrl+shift+c"]),
    Entry::new(
        "open_db_row_detail",
        "Open result row",
        "Open the result row under the cursor (Standard: Enter on the row)",
        C::Blocks,
        E,
        A::OpenDbRowDetail,
    )
    .vim(&["enter"]),
    Entry::new(
        "jump_next_block",
        "Next block",
        "Move the cursor to the next block in the note",
        C::Blocks,
        E,
        A::JumpNextBlock,
    )
    .std(&["alt+down"])
    .vim(&["g ]", "alt+down"])
    .global(),
    Entry::new(
        "jump_prev_block",
        "Previous block",
        "Move the cursor to the previous block in the note",
        C::Blocks,
        E,
        A::JumpPrevBlock,
    )
    .std(&["alt+up"])
    .vim(&["g [", "alt+up"])
    .global(),
    Entry::new(
        "result_set_next",
        "Next statement result",
        "Next result of a multi-statement DB block",
        C::Blocks,
        E,
        A::ResultSetNext,
    )
    .std(&["alt+)"])
    .vim(&["g )", "alt+)"])
    .global(),
    Entry::new(
        "result_set_prev",
        "Previous statement result",
        "Previous result of a multi-statement DB block",
        C::Blocks,
        E,
        A::ResultSetPrev,
    )
    .std(&["alt+("])
    .vim(&["g (", "alt+("])
    .global(),
    Entry::new(
        "open_block_template_picker",
        "New block",
        "Insert a new block from a template",
        C::Blocks,
        E,
        A::OpenBlockTemplatePicker,
    )
    .std(&["alt+n"])
    .vim(&["g N", "alt+n"])
    .global(),
    Entry::new(
        "show_ref_preview",
        "Hover",
        "Preview the {{ref}} or the symbol under the cursor",
        C::Blocks,
        E,
        A::ShowRefPreview,
    )
    .std(&["alt+k"])
    .vim(&["K", "alt+k"])
    .global(),
    // BLOCKS view — switching views.
    Entry::new(
        "toggle_app_view",
        "Toggle DOC / BLOCKS",
        "Flip the focused pane between the DOC and BLOCKS views",
        C::BlocksView,
        E,
        A::ToggleAppView,
    )
    .both(&["alt+m"])
    .global(),
    Entry::new(
        "block_other_view",
        "Block in other view",
        "Show the focused block in the other view, in this pane",
        C::BlocksView,
        E,
        A::BlockOtherView,
    )
    .std(&["alt+o"])
    .vim(&["g o", "alt+o"])
    .global(),
    Entry::new(
        "block_other_view_split",
        "Block in other view (split)",
        "Show the focused block in the other view, in a new pane",
        C::BlocksView,
        E,
        A::BlockOtherViewSplit,
    )
    .std(&["alt+v"])
    .vim(&["g O", "alt+v"])
    .global(),
    Entry::new(
        "blocks_tab_new",
        "New block tab",
        "Open a new tab in the BLOCKS tab strip",
        C::BlocksView,
        E,
        A::BlocksTabNew,
    )
    .both(&["ctrl+t"])
    .global(),
    Entry::new(
        "blocks_tab_close",
        "Close block tab",
        "Close the focused BLOCKS tab",
        C::BlocksView,
        E,
        A::BlocksTabClose,
    )
    .both(&["ctrl+q"])
    .global(),
    // BLOCKS view — navigation.
    Entry::new(
        "blocks_run",
        "Run focused block",
        "Run the block the BLOCKS pane shows",
        C::BlocksView,
        NAV,
        A::BlocksRunFocused,
    )
    .both(&["r"]),
    Entry::new(
        "blocks_cancel",
        "Cancel run",
        "Cancel the focused block's run",
        C::BlocksView,
        NAV,
        A::BlocksCancelRun,
    )
    .both(&["."]),
    Entry::new(
        "blocks_next_region",
        "Next region",
        "Focus the next region (request, headers, body, response)",
        C::BlocksView,
        NAV,
        A::BlocksPaneNextRegion,
    )
    .both(&["tab"]),
    Entry::new(
        "blocks_prev_region",
        "Previous region",
        "Focus the previous region",
        C::BlocksView,
        NAV,
        A::BlocksPanePrevRegion,
    )
    .both(&["shift+tab"]),
    Entry::new(
        "blocks_row_up",
        "Row up",
        "Move up inside the focused region",
        C::BlocksView,
        NAV,
        A::BlocksPaneRowUp,
    )
    .both(&["up", "k"]),
    Entry::new(
        "blocks_row_down",
        "Row down",
        "Move down inside the focused region",
        C::BlocksView,
        NAV,
        A::BlocksPaneRowDown,
    )
    .both(&["down", "j"]),
    Entry::new(
        "blocks_col_left",
        "Column left",
        "Move left inside the focused region",
        C::BlocksView,
        NAV,
        A::BlocksPaneColLeft,
    )
    .both(&["left", "h"]),
    Entry::new(
        "blocks_col_right",
        "Column right",
        "Move right inside the focused region",
        C::BlocksView,
        NAV,
        A::BlocksPaneColRight,
    )
    .both(&["right", "l"]),
    Entry::new(
        "blocks_enter_edit",
        "Edit field",
        "Open the focused field for editing",
        C::BlocksView,
        NAV,
        A::BlocksRegionEnterEdit,
    )
    .both(&["enter"]),
    Entry::new(
        "blocks_enter_edit_insert",
        "Edit field in insert mode",
        "Open the focused field straight in insert mode",
        C::BlocksView,
        NAV,
        A::BlocksRegionEnterEditInsert,
    )
    .std(&[])
    .vim(&["i", "a", "o"]),
    Entry::new(
        "blocks_next_block",
        "Next block (BLOCKS)",
        "Show the next block of the workspace",
        C::BlocksView,
        NAV,
        A::BlocksNextBlockMotion,
    )
    .std(&["pagedown"])
    .vim(&["]", "pagedown"]),
    Entry::new(
        "blocks_prev_block",
        "Previous block (BLOCKS)",
        "Show the previous block of the workspace",
        C::BlocksView,
        NAV,
        A::BlocksPrevBlockMotion,
    )
    .std(&["pageup"])
    .vim(&["[", "pageup"]),
    Entry::new(
        "blocks_response_next_tab",
        "Next response tab",
        "Cycle the response panel's tabs forward",
        C::BlocksView,
        NAV,
        A::BlocksResponseNextTab,
    )
    .both(&["alt+t"]),
    Entry::new(
        "blocks_response_prev_tab",
        "Previous response tab",
        "Cycle the response panel's tabs backward",
        C::BlocksView,
        NAV,
        A::BlocksResponsePrevTab,
    )
    .both(&["alt+shift+t"]),
    Entry::new(
        "blocks_save_draft",
        "Save block",
        "Write the focused block's edits to the note",
        C::BlocksView,
        NAV.union(EDIT),
        A::BlocksSaveDraft,
    )
    .both(&["ctrl+s"]),
    // BLOCKS view — key/value tables.
    Entry::new(
        "blocks_table_insert_row",
        "Add row",
        "Add a param / header row below the focused one",
        C::BlocksView,
        TABLE,
        A::BlocksTableInsertRow,
    )
    .both(&["o", "insert"]),
    Entry::new(
        "blocks_table_delete_row",
        "Delete row",
        "Delete the focused param / header row",
        C::BlocksView,
        TABLE,
        A::BlocksTableDeleteRow,
    )
    .both(&["d", "delete"]),
    Entry::new(
        "blocks_table_toggle_row",
        "Toggle row",
        "Enable or disable the focused param / header row",
        C::BlocksView,
        TABLE,
        A::BlocksTableToggleEnabled,
    )
    .both(&["space"]),
    // BLOCKS view — editing a field.
    Entry::new(
        "blocks_field_run",
        "Run (editing)",
        "Run the block while a field is open (vim: r in normal mode)",
        C::BlocksView,
        EDIT,
        A::BlocksRunFocused,
    )
    .std(&["cmd+enter", "alt+r"])
    .vim(&["cmd+enter", "alt+r", "r"]),
    Entry::new(
        "blocks_field_cancel_run",
        "Cancel run (editing)",
        "Cancel the run while a field is open (vim: . in normal mode)",
        C::BlocksView,
        EDIT,
        A::BlocksCancelRun,
    )
    .std(&["alt+."])
    .vim(&["alt+.", "."]),
    Entry::new(
        "blocks_cancel_edit",
        "Discard field edit",
        "Close the open field without keeping the edit",
        C::BlocksView,
        EDIT,
        A::BlocksRegionCancelEdit,
    )
    .both(&["ctrl+c"]),
];
