//! Hover: `K` / `Alt+K` asks the server about what the focused pane
//! points at (see [`cursor_target`]), and the reply opens the popup only
//! while it still describes that spot.

use super::host::LspStatus;
use super::position::Position;
use super::{cursor_target, request_hover, Ticket};
use crate::app::{App, AppView, StatusKind};
use crate::buffer::Cursor;
use crate::modal::Modal;

/// The hover request whose reply may open the popup, and the cursor it
/// was asked about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoverWait {
    pub ticket: Ticket,
    pub uri: String,
    pub pos: Position,
}

/// The open hover popup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoverPopup {
    /// Markdown as the server sent it.
    pub markdown: String,
    /// Segment under a DOC cursor; the popup falls back to anchoring on
    /// it when the caret cell is off screen. BLOCKS anchors on the block
    /// header instead, so it's 0 there.
    pub segment_idx: usize,
}

/// Ask for the hover under the focused cursor. Feedback goes to the
/// status bar when no request can be made.
pub fn show_hover(app: &mut App) {
    if let Some(reason) = unavailable(app.lsp.status()) {
        app.set_status(StatusKind::Info, format!("Hover unavailable: {reason}"));
        return;
    }
    let Some(ticket) = request_hover(app) else {
        app.lsp.hover_wait = None;
        app.set_status(StatusKind::Info, "No hover here");
        return;
    };
    app.lsp.hover_wait = cursor_target(app).map(|(uri, pos)| HoverWait { ticket, uri, pos });
}

/// Why no hover can be asked for, `None` once the server is ready.
fn unavailable(status: &LspStatus) -> Option<String> {
    match status {
        LspStatus::Ready => None,
        LspStatus::Off => Some("language server is off".into()),
        LspStatus::Starting => Some("language server is starting".into()),
        LspStatus::Restarting => Some("language server is restarting".into()),
        LspStatus::NotFound => Some("httui-lsp not found".into()),
        LspStatus::Failed(reason) => Some(format!("language server failed ({reason})")),
    }
}

/// A hover reply was folded in. Only the awaited ticket matters; it was
/// stored only if the note didn't change since the request, and it
/// opens the popup only if the cursor hasn't moved either and no other
/// modal took the screen meanwhile.
pub(super) fn on_reply(app: &mut App, ticket: Ticket, error: Option<String>) {
    if app.lsp.hover_wait.as_ref().map(|w| w.ticket) != Some(ticket) {
        return;
    }
    let Some(wait) = app.lsp.hover_wait.take() else {
        return;
    };
    if let Some(error) = error {
        app.set_status(StatusKind::Error, format!("Hover failed: {error}"));
        return;
    }
    let Some(stored) = app.lsp.results().hover.as_ref() else {
        return;
    };
    if stored.ticket != ticket {
        return;
    }
    let markdown = stored
        .value
        .as_ref()
        .map(|h| h.contents.trim().to_string())
        .filter(|m| !m.is_empty());
    if cursor_target(app) != Some((wait.uri, wait.pos)) || app.modal.is_some() {
        return;
    }
    let (Some(markdown), Some(segment_idx)) = (markdown, cursor_segment(app)) else {
        app.set_status(StatusKind::Info, "No hover information here");
        return;
    };
    app.modal = Some(Modal::Hover(HoverPopup {
        markdown,
        segment_idx,
    }));
}

fn cursor_segment(app: &App) -> Option<usize> {
    let pane = app.active_pane()?;
    if pane.view == AppView::Blocks {
        return Some(0);
    }
    match pane.document.as_ref()?.cursor() {
        Cursor::InProse { segment_idx, .. } | Cursor::InBlock { segment_idx, .. } => {
            Some(segment_idx)
        }
        Cursor::InBlockResult { .. } => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_status_but_ready_explains_itself() {
        assert_eq!(unavailable(&LspStatus::Ready), None);
        for (status, needle) in [
            (LspStatus::Off, "off"),
            (LspStatus::Starting, "starting"),
            (LspStatus::Restarting, "restarting"),
            (LspStatus::NotFound, "not found"),
            (LspStatus::Failed("boom".into()), "failed (boom)"),
        ] {
            let reason = unavailable(&status).unwrap();
            assert!(reason.contains(needle), "{status:?}: {reason}");
        }
    }
}
