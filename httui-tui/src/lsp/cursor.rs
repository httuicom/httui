//! The focused note's cursor in LSP terms.

use super::diagnostics::Diagnostic;
use super::position::Position;
use super::sync::{sync_documents, uri_for};
use super::Ticket;
use crate::app::{App, AppView};
use crate::buffer::Cursor;

/// URI and position of the focused pane's cursor in its note. `None`
/// when the pane holds no note, the note isn't synced, or the cursor
/// sits on a result row (no source text there).
///
/// Uses the text last synced, so it matches the buffer right after
/// [`sync_documents`], which the main loop runs before every draw.
pub fn cursor_target(app: &App) -> Option<(String, Position)> {
    let pane = app.active_pane()?;
    let doc = pane.document.as_ref()?;
    let uri = uri_for(app, pane.document_path.as_deref()?);
    let open = app.lsp.doc(&uri)?;
    let offset = match doc.cursor() {
        Cursor::InProse {
            segment_idx,
            offset,
        }
        | Cursor::InBlock {
            segment_idx,
            offset,
        } => doc.source_offset_for(segment_idx, offset),
        Cursor::InBlockResult { .. } => return None,
    };
    Some((uri, open.index.position_of(offset)))
}

/// The diagnostic under the cursor of a focused DOC pane. BLOCKS panes
/// don't edit through the document cursor, so they show none.
pub fn cursor_diagnostic(app: &App) -> Option<&Diagnostic> {
    if !matches!(app.active_pane()?.view, AppView::Doc) {
        return None;
    }
    let (uri, pos) = cursor_target(app)?;
    app.lsp.diagnostics().at(&uri, pos)
}

/// Completion at the focused cursor, after syncing pending edits so the
/// server sees the text the position refers to.
pub fn request_completion(app: &mut App) -> Option<Ticket> {
    sync_documents(app);
    let (uri, pos) = cursor_target(app)?;
    app.lsp.completion(&uri, pos)
}

/// Hover at the focused cursor; see [`request_completion`].
pub fn request_hover(app: &mut App) -> Option<Ticket> {
    sync_documents(app);
    let (uri, pos) = cursor_target(app)?;
    app.lsp.hover(&uri, pos)
}
