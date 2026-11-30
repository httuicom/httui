//! The focused note's cursor in LSP terms.

use super::diagnostics::Diagnostic;
use super::position::Position;
use super::sync::{sync_documents, uri_for};
use super::Ticket;
use crate::app::{App, AppView};
use crate::buffer::Cursor;

/// URI and position of what the focused pane points at. In DOC that's
/// the cursor in its note: `None` when the pane holds no note or the
/// cursor sits on a result row (no source text there). In BLOCKS it's
/// the caret of the open field, or the first `{{ref}}` of the focused
/// field, in the pane's own document (see [`super::blocks`]). `None`
/// as well while that document isn't synced.
///
/// Uses the text last synced, so it matches the buffer right after
/// [`sync_documents`], which the main loop runs before every draw.
pub fn cursor_target(app: &App) -> Option<(String, Position)> {
    let pane = app.active_pane()?;
    let (uri, offset) = match pane.view {
        AppView::Blocks => super::blocks::cursor_offset(app)?,
        AppView::Doc => {
            let doc = pane.document.as_ref()?;
            let uri = uri_for(app, pane.document_path.as_deref()?);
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
            (uri, offset)
        }
    };
    let open = app.lsp.doc(&uri)?;
    Some((uri, open.index.position_of(offset)))
}

/// The diagnostic at [`cursor_target`].
pub fn cursor_diagnostic(app: &App) -> Option<&Diagnostic> {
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
