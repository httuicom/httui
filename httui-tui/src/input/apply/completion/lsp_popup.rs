//! Completion from `httui-lsp`, in DOC block bodies and BLOCKS fields
//! alike (see [`crate::lsp::cursor_target`]). The popup keeps the
//! candidates matching the word at the cursor, best first.
//!
//! A keystroke that can change what completes sends a request for the
//! cursor. Its reply opens or refreshes the popup only when it answers
//! the latest request and the cursor is still where it was asked about.
//! Meanwhile an open popup re-filters the items it already has, so the
//! prefix it shows (and accepting deletes) always matches the text.

use super::spot::{spot_at_cursor, Spot};
use crate::app::{App, StatusKind};
use crate::lsp::{cursor_target, Position, Ticket};
use crate::sql_completion::{self, CompletionItem};

/// `App.lsp_completion`.
#[derive(Debug, Default)]
pub struct LspCompletion {
    pending: Option<Pending>,
    /// Every item of the reply the open popup was built from.
    source: Vec<CompletionItem>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Pending {
    ticket: Ticket,
    uri: String,
    position: Position,
}

/// Re-evaluate completion after an edit (`manual`: an explicit trigger,
/// which also asks with nothing typed). Outside a completable spot the
/// popup closes.
pub(super) fn rebuild(app: &mut App, manual: bool) {
    let Some(spot) = spot_at_cursor(app) else {
        return close(app);
    };
    if let Some(raw) = spot.connection.as_deref() {
        let id = crate::commands::db::resolve_connection_id_sync(raw, &app.connection_names);
        app.ensure_schema_loaded(&id);
    }
    if spot.prefix.is_empty() && !spot.triggered && !manual {
        return close(app);
    }
    refilter_open_popup(app, &spot);
    let Some(ticket) = crate::lsp::request_completion(app) else {
        close(app);
        if manual {
            app.set_status(
                StatusKind::Info,
                "completion needs the language server, which isn't ready",
            );
        }
        return;
    };
    app.lsp_completion.pending = cursor_target(app).map(|(uri, position)| Pending {
        ticket,
        uri,
        position,
    });
}

/// A completion reply was folded in: show it if it answers the latest
/// request for where the cursor still is.
pub(crate) fn on_completion_reply(app: &mut App) {
    let Some(pending) = app.lsp_completion.pending.clone() else {
        return;
    };
    let Some(reply) = app.lsp.results().completion.as_ref() else {
        return;
    };
    if reply.ticket != pending.ticket {
        return;
    }
    let source = sql_completion::from_lsp(&reply.value);
    app.lsp_completion.pending = None;
    if cursor_target(app) != Some((pending.uri, pending.position)) || !can_show(app) {
        return;
    }
    let Some(spot) = spot_at_cursor(app) else {
        return;
    };
    let items = sql_completion::rank_items(&source, &spot.prefix);
    app.lsp_completion.source = source;
    put_popup(app, &spot, items);
}

/// Ask again for an open popup, e.g. once a schema the server reads
/// has landed.
pub(crate) fn refresh_open_popup(app: &mut App) {
    if app.completion_popup().is_some() && spot_at_cursor(app).is_some() {
        rebuild(app, true);
    }
}

/// Narrow an open popup to `spot`'s prefix while the request for it is
/// in flight. A popup for another word closes instead: its items answer
/// a different slot.
fn refilter_open_popup(app: &mut App, spot: &Spot) {
    let same_word = app.completion_popup().is_some_and(|p| {
        (p.segment_idx, p.anchor_line, p.anchor_offset)
            == (spot.segment_idx, spot.line, spot.anchor)
    });
    if !same_word {
        return super::close_completion_popup_if_open(app);
    }
    let items = sql_completion::rank_items(&app.lsp_completion.source, &spot.prefix);
    put_popup(app, spot, items);
}

/// The popup may open over the editor only: not over another modal, and
/// in vim only while inserting.
fn can_show(app: &App) -> bool {
    let free = app.modal.as_ref().map_or(true, |m| {
        matches!(m, crate::modal::Modal::CompletionPopup(_))
    });
    let inserting = app.config.editor.mode != crate::config::EditorMode::Vim
        || app.vim.mode == crate::vim::mode::Mode::Insert;
    free && inserting
}

fn put_popup(app: &mut App, spot: &Spot, items: Vec<CompletionItem>) {
    if items.is_empty() {
        return super::close_completion_popup_if_open(app);
    }
    let prior = app
        .completion_popup()
        .and_then(|p| p.items.get(p.selected))
        .map(|i| i.label.clone());
    let selected = prior
        .and_then(|label| items.iter().position(|i| i.label == label))
        .unwrap_or(0);
    app.modal = Some(crate::modal::Modal::CompletionPopup(
        crate::app::CompletionPopupState {
            segment_idx: spot.segment_idx,
            items,
            selected,
            anchor_line: spot.line,
            anchor_offset: spot.anchor,
            prefix: spot.prefix.clone(),
        },
    ));
}

fn close(app: &mut App) {
    app.lsp_completion.pending = None;
    super::close_completion_popup_if_open(app);
}
