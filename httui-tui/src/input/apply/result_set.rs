//! Switch which statement's result a multi-statement DB block shows
//! (`g)` / `g(` in vim, `Alt+)` / `Alt+(` standard). DOC acts on the
//! block under the cursor, BLOCKS on the pane's selected block; both
//! flip the same `BlockNode.result_idx`, so the two views agree.

use crate::app::{App, AppView, StatusKind};
use crate::buffer::{db_result, Cursor};

pub(crate) fn cycle_result_set(app: &mut App, delta: isize) {
    let switched = match app.view() {
        AppView::Blocks => cycle_in_blocks(app, delta),
        AppView::Doc => cycle_in_doc(app, delta),
    };
    match switched {
        Some(label) => app.set_status(StatusKind::Info, label),
        None => app.set_status(StatusKind::Info, "block has a single result"),
    }
}

fn cycle_in_blocks(app: &mut App, delta: isize) -> Option<String> {
    let (idx, _) = crate::app::selected_block_segment(app)?;
    let pane = app.active_pane_mut()?;
    let block = pane.document.as_mut()?.block_at_mut(idx)?;
    if !block.is_db() || !block.cycle_result(delta) {
        return None;
    }
    let label = label_for(block);
    pane.block_row = 0;
    Some(label)
}

fn cycle_in_doc(app: &mut App, delta: isize) -> Option<String> {
    let doc = app.document_mut()?;
    let cursor = doc.cursor();
    let segment_idx = match cursor {
        Cursor::InBlock { segment_idx, .. } | Cursor::InBlockResult { segment_idx, .. } => {
            segment_idx
        }
        Cursor::InProse { .. } => return None,
    };
    let block = doc.block_at_mut(segment_idx)?;
    if !block.is_db() || !block.cycle_result(delta) {
        return None;
    }
    let label = label_for(block);
    let has_rows = !block.active_rows().is_empty();
    // The row cursor belonged to the previous statement's table.
    if matches!(cursor, Cursor::InBlockResult { .. }) {
        doc.set_cursor(if has_rows {
            Cursor::InBlockResult {
                segment_idx,
                row: 0,
            }
        } else {
            Cursor::InBlock {
                segment_idx,
                offset: 0,
            }
        });
    }
    app.result_viewport_top.remove(&segment_idx);
    app.refresh_viewport_for_cursor();
    Some(label)
}

fn label_for(block: &crate::buffer::block::BlockNode) -> String {
    let kind = block
        .active_result()
        .map(db_result::kind_of)
        .unwrap_or("")
        .to_uppercase();
    format!(
        "result {}/{} · {kind}",
        block.active_result_index() + 1,
        block.result_count()
    )
}

#[cfg(test)]
#[path = "result_set_tests.rs"]
mod tests;
