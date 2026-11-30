//! Row CRUD for the HTTP Params / Headers tables in BLOCKS view. Every
//! action works on the table the focused region shows and hydrates the
//! draft on first use, so later edits land in the same in-memory copy.

use super::*;
use crate::app::KvList;

/// The focused table, with the draft hydrated. `None` off a table or
/// when the block is gone from disk.
fn focused_table_with_draft(app: &mut App) -> Option<KvList> {
    let list = focused_http_table(app)?;
    let has_draft = app.active_pane().is_some_and(|p| p.block_draft.is_some());
    if !has_draft && !hydrate_draft(app) {
        app.set_status(StatusKind::Error, "block missing on disk");
        return None;
    }
    Some(list)
}

/// `o`/`Insert` on a table: an empty row right after the focused one,
/// cursor on its key, straight into INSERT.
pub(crate) fn insert_table_row(app: &mut App) {
    insert_table_row_at(app, true);
}

/// `O`: the empty row goes ABOVE the focused one; the cursor keeps its
/// index, which now points at the new row.
pub(crate) fn insert_table_row_above(app: &mut App) {
    insert_table_row_at(app, false);
}

fn insert_table_row_at(app: &mut App, below: bool) {
    let Some(list) = focused_table_with_draft(app) else {
        return;
    };
    let Some(pane) = app.active_pane_mut() else {
        return;
    };
    let Some(draft) = pane.block_draft.as_mut() else {
        return;
    };
    let cur = pane.block_row;
    let rows = draft.kv_rows_mut(list);
    let insert_at = if below {
        cur.saturating_add(1).min(rows.len())
    } else {
        cur.min(rows.len())
    };
    rows.insert(insert_at, serde_json::json!({"key": "", "value": ""}));
    pane.block_row = insert_at;
    pane.block_col = 0;
    enter_edit(app, EnterMode::Insert);
}

/// `d`/`Delete` on a table: ask first — misfired `dd`s used to drop the
/// wrong row silently. The delete itself is [`delete_table_row_confirmed`].
pub(crate) fn delete_table_row(app: &mut App) {
    let Some(list) = focused_table_with_draft(app) else {
        return;
    };
    let Some(pane) = app.active_pane() else {
        return;
    };
    let row = pane.block_row;
    let Some(draft) = pane.block_draft.as_ref() else {
        return;
    };
    if row >= draft.kv_count(list) {
        return;
    }
    let key = draft.kv_at(list, row, 0);
    let body = if key.is_empty() {
        format!("Delete {} (row {})?", list.noun(), row + 1)
    } else {
        format!("Delete {} \"{key}\"?", list.noun())
    };
    app.modal = Some(crate::modal::Modal::ConfirmPrompt(
        crate::app::ConfirmPromptState {
            title: "Confirm delete".to_string(),
            body,
            on_confirm: Action::BlocksTableDeleteConfirm,
            on_cancel: Action::BlocksTableDeleteCancel,
            payload: crate::app::ConfirmPayload::TableRow(row),
        },
    ));
}

/// Prompt confirmed: close it and delete the row it named.
pub(crate) fn apply_table_delete_confirm(app: &mut App) {
    let row = match app.modal.take() {
        Some(crate::modal::Modal::ConfirmPrompt(state)) => match state.payload {
            crate::app::ConfirmPayload::TableRow(r) => Some(r),
            _ => None,
        },
        _ => None,
    };
    if let Some(row) = row {
        if let Some(pane) = app.active_pane_mut() {
            pane.block_row = row;
        }
        delete_table_row_confirmed(app);
    }
}

/// Drop the focused row; the cursor clamps to the row above (or 0 when
/// the table went empty).
pub(crate) fn delete_table_row_confirmed(app: &mut App) {
    let Some(list) = focused_table_with_draft(app) else {
        return;
    };
    let Some(pane) = app.active_pane_mut() else {
        return;
    };
    let Some(draft) = pane.block_draft.as_mut() else {
        return;
    };
    let rows = draft.kv_rows_mut(list);
    if pane.block_row >= rows.len() {
        return;
    }
    rows.remove(pane.block_row);
    if pane.block_row > 0 && pane.block_row >= rows.len() {
        pane.block_row -= 1;
    }
}

/// `Space` on a table: toggle the focused row on/off. A disabled row is
/// kept, serialized with `# ` and skipped on dispatch.
pub(crate) fn toggle_table_row_enabled(app: &mut App) {
    let Some(list) = focused_table_with_draft(app) else {
        return;
    };
    let Some(pane) = app.active_pane_mut() else {
        return;
    };
    let row = pane.block_row;
    if let Some(draft) = pane.block_draft.as_mut() {
        draft.toggle_kv_enabled(list, row);
    }
}

/// vim NORMAL `o` on a single-line HTTP cell: commit, then a new row
/// below + INSERT on its key — NAV `o` without leaving EDIT first.
pub(crate) fn field_open_below(app: &mut App) {
    commit_edit(app);
    insert_table_row(app);
}

/// vim NORMAL `O`: mirror of [`field_open_below`], row above.
pub(crate) fn field_open_above(app: &mut App) {
    commit_edit(app);
    insert_table_row_above(app);
}

/// `Enter`/`Tab` on a single-line HTTP cell in EDIT INSERT: commit and
/// move on form-style — key → value → next row's key, and past the last
/// row's value a new row — without leaving INSERT.
pub(crate) fn field_advance_next(app: &mut App) {
    let field = app
        .active_pane()
        .and_then(|p| p.block_edit.as_ref())
        .map(|e| e.field.clone());
    let Some(field) = field else {
        return;
    };
    commit_edit(app);
    // The URL has nothing to advance to within its band; Tab (NAV)
    // switches region. Multi-line fields never reach here.
    let Some((list, row, col)) = field.kv_cell() else {
        return;
    };
    let count = app
        .active_pane()
        .and_then(|p| p.block_draft.as_ref())
        .map_or(0, |d| d.kv_count(list));
    let last_value = col == 1 && row + 1 >= count;
    if let Some(pane) = app.active_pane_mut() {
        (pane.block_row, pane.block_col) = match (col, last_value) {
            (0, _) => (row, 1),
            (_, true) => (row, 1),
            _ => (row + 1, 0),
        };
    }
    if last_value {
        insert_table_row(app);
    } else {
        enter_edit(app, EnterMode::Insert);
    }
}
