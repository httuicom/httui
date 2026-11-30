//! DOC-view completion. Candidates come from `httui-lsp`; the popup
//! keeps the ones matching the word at the cursor, best first.
//!
//! A keystroke that can change what completes sends a request for the
//! cursor. Its reply opens or refreshes the popup only when it answers
//! the latest request and the cursor is still where it was asked about.
//! Meanwhile an open popup re-filters the items it already has, so the
//! prefix it shows (and accepting deletes) always matches the text.

use crate::app::{App, AppView, StatusKind};
use crate::buffer::block::{raw_section_at, RawSection};
use crate::buffer::{Cursor, Segment};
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

/// The word being completed in the focused block's body.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Spot {
    segment_idx: usize,
    /// Body line of the cursor.
    line: usize,
    /// Body column where the word starts.
    anchor: usize,
    prefix: String,
    /// The text before the word asks for completion with nothing typed
    /// yet: an open `{{`, a ref path's `.`, SQL's `table.`.
    triggered: bool,
}

/// Re-evaluate completion after an edit (`manual`: an explicit trigger,
/// which also asks with nothing typed). Outside a completable spot the
/// popup closes.
pub(super) fn rebuild(app: &mut App, manual: bool) {
    let Some(spot) = spot_at_cursor(app) else {
        return close(app);
    };
    if let Some(connection) = db_connection(app, spot.segment_idx) {
        app.ensure_schema_loaded(&connection);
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

/// Ask again for an open DOC popup, e.g. once a schema the server
/// reads has landed.
pub(crate) fn refresh_open_popup(app: &mut App) {
    if app.completion_popup().is_some() && spot_at_cursor(app).is_some() {
        rebuild(app, true);
    }
}

fn spot_at_cursor(app: &App) -> Option<Spot> {
    let pane = app.active_pane()?;
    if !matches!(pane.view, AppView::Doc) {
        return None;
    }
    let doc = pane.document.as_ref()?;
    let Cursor::InBlock {
        segment_idx,
        offset,
    } = doc.cursor()
    else {
        return None;
    };
    let Some(Segment::Block(block)) = doc.segments().get(segment_idx) else {
        return None;
    };
    let sql = block.is_db();
    if !(sql || block.is_http() || block.is_shell()) {
        return None;
    }
    let RawSection::Body { line, col } = raw_section_at(&block.raw, offset) else {
        return None;
    };
    let head: String = block.raw.line(line + 1).chars().take(col).collect();
    if let Some(r) = sql_completion::detect_ref_context(&head, 0, col) {
        return Some(Spot {
            segment_idx,
            line,
            anchor: r.anchor_offset,
            prefix: r.prefix,
            triggered: true,
        });
    }
    if !sql {
        return None;
    }
    let (anchor, prefix) =
        sql_completion::prefix_at_cursor(&head, 0, col).unwrap_or((col, String::new()));
    Some(Spot {
        segment_idx,
        line,
        anchor,
        triggered: prefix.is_empty() && head.ends_with('.'),
        prefix,
    })
}

/// The connection a db block names, as the schema cache keys it.
fn db_connection(app: &App, segment_idx: usize) -> Option<String> {
    let doc = app.active_pane()?.document.as_ref()?;
    let Some(Segment::Block(block)) = doc.segments().get(segment_idx) else {
        return None;
    };
    if !block.is_db() {
        return None;
    }
    let raw = block
        .params
        .get("connection")
        .or_else(|| block.params.get("connection_id"))
        .and_then(|v| v.as_str())?;
    Some(crate::commands::db::resolve_connection_id_sync(
        raw,
        &app.connection_names,
    ))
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
