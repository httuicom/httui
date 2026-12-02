//! Exporting a DB result the server pages: the rows a scroll hasn't
//! loaded yet are fetched first (in big pages, appended to the result
//! like a scroll would), then the whole set is serialized.

use std::path::{Path, PathBuf};

use crate::app::{App, BlockExportFormat, StatusKind};
use crate::buffer::block::BlockNode;

/// Rows asked per page while gathering an export: far above a block's
/// display `limit`, so a large set takes few round trips.
pub(crate) const EXPORT_PAGE_ROWS: u64 = 5_000;

/// An export waiting for the rest of its result set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingDbExport {
    pub segment_idx: usize,
    pub doc_key: Option<PathBuf>,
    pub format: BlockExportFormat,
}

/// Export `block`'s active result as `format`: right away when every
/// row is loaded, otherwise once the remaining pages have landed.
pub(crate) fn start(
    app: &mut App,
    segment_idx: usize,
    block: &BlockNode,
    format: BlockExportFormat,
) {
    if !has_more(block) {
        finish(app, block, format);
        return;
    }
    app.pending_db_export = Some(PendingDbExport {
        segment_idx,
        doc_key: app.active_doc_key(),
        format,
    });
    fetch_next(app, segment_idx, block.active_rows().len());
}

/// A load-more page for `segment_idx` landed in the document `doc_key`
/// (`Ok(has_more)`) or failed. Continues or completes the pending
/// export it belongs to; pages of other blocks are not its business.
pub(crate) fn on_page(
    app: &mut App,
    segment_idx: usize,
    doc_key: Option<&Path>,
    landed: Result<bool, String>,
) {
    let Some(pending) = app.pending_db_export.clone() else {
        return;
    };
    if pending.segment_idx != segment_idx || pending.doc_key.as_deref() != doc_key {
        return;
    }
    let has_more = match landed {
        Ok(has_more) => has_more,
        Err(msg) => {
            app.pending_db_export = None;
            app.set_status(StatusKind::Error, format!("export stopped: {msg}"));
            return;
        }
    };
    let Some(block) = app
        .run_target_document_mut(doc_key)
        .and_then(|d| d.block_at(segment_idx))
        .cloned()
    else {
        app.pending_db_export = None;
        app.set_status(StatusKind::Error, "export stopped: the block is gone");
        return;
    };
    if !has_more {
        app.pending_db_export = None;
        finish(app, &block, pending.format);
        return;
    }
    // The next page is fetched against the focused note; one the user
    // left is not followed.
    if app.active_doc_key() != pending.doc_key {
        app.pending_db_export = None;
        app.set_status(
            StatusKind::Error,
            "export stopped: its note is no longer focused",
        );
        return;
    }
    fetch_next(app, segment_idx, block.active_rows().len());
}

fn fetch_next(app: &mut App, segment_idx: usize, loaded: usize) {
    let sent = crate::input::apply::blocks_view::with_note_document(app, |app| {
        super::load_more_db_block_paged(app, segment_idx, Some(EXPORT_PAGE_ROWS))
    });
    match sent {
        Ok(()) => app.set_status(
            StatusKind::Info,
            format!("export: fetching rows after {loaded}…"),
        ),
        Err(msg) => {
            app.pending_db_export = None;
            app.set_status(StatusKind::Error, format!("export: {msg}"));
        }
    }
}

fn finish(app: &mut App, block: &BlockNode, format: BlockExportFormat) {
    match super::db_export_payload(block, format) {
        Ok((payload, summary)) => super::copy_export(app, &payload, summary),
        Err(msg) => app.set_status(StatusKind::Info, msg),
    }
}

fn has_more(block: &BlockNode) -> bool {
    block
        .active_result()
        .and_then(|r| r.get("has_more"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
}

#[cfg(test)]
#[path = "export_all_tests.rs"]
mod tests;
