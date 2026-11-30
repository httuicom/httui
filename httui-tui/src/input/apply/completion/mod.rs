//! The completion popup: what opens it, the keys it claims and what
//! accepting types. DOC-view candidates come from `httui-lsp`
//! (`doc_lsp`); BLOCKS-view edit fields, whose text isn't part of the
//! synced note, still build their own (`blocks_edit`). Also home of the
//! DB run-confirm appliers, which share the action group.

use crate::app::{App, StatusKind};
use crate::input::action::Action;

mod blocks_edit;
mod doc_lsp;
use blocks_edit::{blocks_edit_completion_active, rebuild_completion_popup_blocks_edit};
pub use doc_lsp::LspCompletion;
pub(crate) use doc_lsp::{on_completion_reply, refresh_open_popup};

/// Map a key event to a `CompletionPopup*` action, or `None` if the
/// key isn't one the popup wants to claim. Caller (the dispatcher)
/// only calls this when a popup is open; an unrecognized key falls
/// through to mode parsing and the post-action trigger reopens the
/// popup with the new prefix.
pub(crate) fn parse_completion_popup_key(key: crossterm::event::KeyEvent) -> Option<Action> {
    use crossterm::event::{KeyCode, KeyModifiers};
    let plain = key.modifiers == KeyModifiers::NONE;
    let ctrl = key.modifiers == KeyModifiers::CONTROL;
    match key.code {
        KeyCode::Esc => Some(Action::CompletionDismiss),
        KeyCode::Char('c') if ctrl => Some(Action::CompletionDismiss),
        KeyCode::Tab if plain => Some(Action::CompletionAccept),
        KeyCode::Enter if plain => Some(Action::CompletionAccept),
        KeyCode::Down if plain => Some(Action::CompletionNext),
        KeyCode::Up if plain => Some(Action::CompletionPrev),
        KeyCode::Char('n') if ctrl => Some(Action::CompletionNext),
        KeyCode::Char('p') if ctrl => Some(Action::CompletionPrev),
        _ => None,
    }
}

/// Re-evaluate the popup after a keystroke that may have shifted the
/// word at the cursor (insert, backspace, delete). It closes when the
/// cursor leaves a completable spot or nothing matches.
pub(crate) fn refresh_completion_popup(app: &mut App) {
    rebuild_completion_popup(app, /* allow_empty_prefix = */ false);
}

/// `Ctrl+Space` — manual trigger. Asks even when nothing of the word
/// is typed yet, so the whole listing for the slot shows.
pub(crate) fn force_open_completion_popup(app: &mut App) {
    rebuild_completion_popup(app, /* allow_empty_prefix = */ true);
}

/// Shared body of both triggers; `allow_empty_prefix` is the manual one.
/// A BLOCKS-view EDIT buffer redirects the document to the field's
/// sub-doc, so it takes its own path.
pub(crate) fn rebuild_completion_popup(app: &mut App, allow_empty_prefix: bool) {
    if blocks_edit_completion_active(app) {
        rebuild_completion_popup_blocks_edit(app, allow_empty_prefix);
    } else {
        doc_lsp::rebuild(app, allow_empty_prefix);
    }
}

/// `y` (or `Enter`) inside the run-confirm modal — close the
/// modal, drop back to normal mode, then re-run the original
/// segment with the unscoped-destructive gate bypassed. The
/// segment_idx comes from the modal state because the cursor may
/// have moved while the modal was up.
pub(crate) fn apply_confirm_db_run(app: &mut App) {
    let segment_idx = match app.modal.take() {
        Some(crate::modal::Modal::ConfirmPrompt(state)) => match state.payload {
            crate::app::ConfirmPayload::DbSegment(idx) => Some(idx),
            other => {
                // Wrong-payload prompt was open — re-store and bail.
                app.modal = Some(crate::modal::Modal::ConfirmPrompt(
                    crate::app::ConfirmPromptState {
                        payload: other,
                        ..state
                    },
                ));
                None
            }
        },
        other => {
            app.modal = other;
            None
        }
    };
    let Some(segment_idx) = segment_idx else {
        app.vim.enter_normal();
        return;
    };
    app.vim.enter_normal();
    crate::input::apply::blocks_view::with_note_document(app, |app| {
        crate::commands::db::run_db_block_inner(app, segment_idx, true, None, false)
    });
}

pub(crate) fn apply_cancel_db_run(app: &mut App) {
    if matches!(app.modal, Some(crate::modal::Modal::ConfirmPrompt(_))) {
        app.modal = None;
        app.set_status(StatusKind::Info, "run cancelled");
    }
    app.vim.enter_normal();
}

pub(crate) fn apply_completion_next(app: &mut App) {
    let Some(state) = app.completion_popup_mut() else {
        return;
    };
    if state.items.is_empty() {
        return;
    }
    state.selected = (state.selected + 1) % state.items.len();
}

pub(crate) fn apply_completion_prev(app: &mut App) {
    let Some(state) = app.completion_popup_mut() else {
        return;
    };
    if state.items.is_empty() {
        return;
    }
    state.selected = if state.selected == 0 {
        state.items.len() - 1
    } else {
        state.selected - 1
    };
}

pub(super) fn close_completion_popup_if_open(app: &mut App) {
    if matches!(app.modal, Some(crate::modal::Modal::CompletionPopup(_))) {
        app.modal = None;
    }
}

pub(crate) fn apply_completion_dismiss(app: &mut App) {
    if matches!(app.modal, Some(crate::modal::Modal::CompletionPopup(_))) {
        app.modal = None;
    }
    // Mirror nvim: Esc on an open completion popup both dismisses
    // the popup AND drops Insert → Normal. The user typed `<Esc>`
    // intending "exit"; doing only half is jarring.
    if app.config.editor.mode == crate::config::EditorMode::Vim
        && matches!(app.vim.mode, crate::vim::mode::Mode::Insert)
    {
        app.vim.enter_normal();
    }
}

/// Splice the selected item's label in place of the prefix word at
/// the cursor. Implementation: backspace `prefix.len()` characters
/// (which clears the partial word in the body), then insert each
/// char of the label. Cursor lands at the end of the inserted text.
pub(crate) fn apply_completion_accept(app: &mut App) {
    let state = match app.modal.take() {
        Some(crate::modal::Modal::CompletionPopup(s)) => s,
        other => {
            app.modal = other;
            return;
        }
    };
    let Some(item) = state.items.get(state.selected).cloned() else {
        return;
    };
    let prefix_chars = state.prefix.chars().count();
    let Some(doc) = app.document_mut() else {
        return;
    };
    doc.snapshot();
    for _ in 0..prefix_chars {
        doc.delete_char_before_cursor();
    }
    for ch in item.label.chars() {
        doc.insert_char_at_cursor(ch);
    }
}

/// `apply_action` sub-match for the completion-popup + DB-confirm
/// domain. The outer router routes only this group's variants here,
/// so the `unreachable!` is a compile-time-backed invariant.
pub(crate) fn apply_completion(app: &mut App, action: Action, _recording: bool) {
    match action {
        Action::CompletionNext => apply_completion_next(app),
        Action::CompletionPrev => apply_completion_prev(app),
        Action::CompletionAccept => apply_completion_accept(app),
        Action::CompletionDismiss => apply_completion_dismiss(app),
        Action::ConfirmDbRun => apply_confirm_db_run(app),
        Action::CancelDbRun => apply_cancel_db_run(app),
        _ => unreachable!("apply_completion: action outside the group"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{CompletionPopupState, ConfirmPayload, ConfirmPromptState};
    use crate::buffer::Cursor;
    use crate::config::{Config, EditorMode};
    use crate::modal::Modal;
    use crate::sql_completion::{CompletionItem, CompletionKind};
    use crate::vault::ResolvedVault;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use httui_core::db::init_db;
    use tempfile::TempDir;

    async fn app_with(md: &str, mode: EditorMode) -> (App, TempDir, TempDir) {
        let data = TempDir::new().unwrap();
        let vault = TempDir::new().unwrap();
        std::fs::write(vault.path().join("note.md"), md).unwrap();
        let pool = init_db(data.path()).await.unwrap();
        let resolved = ResolvedVault {
            vault: vault.path().to_path_buf(),
        };
        let mut cfg = Config::default();
        cfg.editor.mode = mode;
        (App::new(cfg, resolved, pool), data, vault)
    }

    fn popup(labels: &[&str], prefix: &str) -> Modal {
        Modal::CompletionPopup(CompletionPopupState {
            segment_idx: 0,
            items: labels
                .iter()
                .map(|l| CompletionItem {
                    label: (*l).into(),
                    kind: CompletionKind::Keyword,
                    detail: None,
                })
                .collect(),
            selected: 0,
            anchor_line: 0,
            anchor_offset: 0,
            prefix: prefix.into(),
        })
    }

    fn confirm(payload: ConfirmPayload) -> Modal {
        Modal::ConfirmPrompt(ConfirmPromptState {
            title: "Confirm".into(),
            body: "run it?".into(),
            on_confirm: Action::ConfirmDbRun,
            on_cancel: Action::CancelDbRun,
            payload,
        })
    }

    fn selected(app: &App) -> usize {
        app.completion_popup().unwrap().selected
    }

    #[test]
    fn the_popup_claims_navigation_accept_and_dismiss_keys_only() {
        let key = |code, mods| KeyEvent::new(code, mods);
        let none = KeyModifiers::NONE;
        let ctrl = KeyModifiers::CONTROL;
        let cases = [
            (key(KeyCode::Esc, none), Some(Action::CompletionDismiss)),
            (
                key(KeyCode::Char('c'), ctrl),
                Some(Action::CompletionDismiss),
            ),
            (key(KeyCode::Tab, none), Some(Action::CompletionAccept)),
            (key(KeyCode::Enter, none), Some(Action::CompletionAccept)),
            (key(KeyCode::Down, none), Some(Action::CompletionNext)),
            (key(KeyCode::Char('n'), ctrl), Some(Action::CompletionNext)),
            (key(KeyCode::Up, none), Some(Action::CompletionPrev)),
            (key(KeyCode::Char('p'), ctrl), Some(Action::CompletionPrev)),
            (key(KeyCode::Char('a'), none), None),
            (key(KeyCode::Enter, KeyModifiers::SHIFT), None),
        ];
        for (k, want) in cases {
            assert_eq!(parse_completion_popup_key(k), want, "{k:?}");
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn next_and_prev_wrap_around_the_list() {
        let (mut app, _d, _v) = app_with("x\n", EditorMode::Standard).await;
        apply_completion(&mut app, Action::CompletionNext, false);
        app.modal = Some(popup(&["a", "b", "c"], ""));
        apply_completion(&mut app, Action::CompletionPrev, false);
        assert_eq!(selected(&app), 2);
        apply_completion(&mut app, Action::CompletionNext, false);
        assert_eq!(selected(&app), 0);
        apply_completion(&mut app, Action::CompletionNext, false);
        assert_eq!(selected(&app), 1);
        apply_completion(&mut app, Action::CompletionPrev, false);
        assert_eq!(selected(&app), 0);

        app.modal = Some(popup(&[], ""));
        apply_completion_next(&mut app);
        apply_completion_prev(&mut app);
        assert_eq!(selected(&app), 0);
        app.modal = None;
        apply_completion_prev(&mut app);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn dismiss_closes_and_leaves_vim_insert() {
        let (mut app, _d, _v) = app_with("x\n", EditorMode::Vim).await;
        app.vim.mode = crate::vim::mode::Mode::Insert;
        app.modal = Some(popup(&["a"], ""));
        apply_completion(&mut app, Action::CompletionDismiss, false);
        assert!(app.modal.is_none());
        assert_eq!(app.vim.mode, crate::vim::mode::Mode::Normal);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn accept_replaces_the_prefix_with_the_selected_label() {
        let (mut app, _d, _v) = app_with("SELECT us\n", EditorMode::Standard).await;
        app.document_mut().unwrap().set_cursor(Cursor::InProse {
            segment_idx: 0,
            offset: 9,
        });
        app.modal = Some(popup(&["users", "user_settings"], "us"));
        apply_completion_next(&mut app);
        apply_completion(&mut app, Action::CompletionAccept, false);
        assert!(app.modal.is_none());
        assert_eq!(
            app.document().unwrap().to_markdown(),
            "SELECT user_settings\n"
        );
        // Nothing to accept: no popup, or an empty one.
        apply_completion_accept(&mut app);
        app.modal = Some(popup(&[], ""));
        apply_completion_accept(&mut app);
        assert_eq!(
            app.document().unwrap().to_markdown(),
            "SELECT user_settings\n"
        );
        app.modal = Some(confirm(ConfirmPayload::DbSegment(0)));
        apply_completion_accept(&mut app);
        assert!(matches!(app.modal, Some(Modal::ConfirmPrompt(_))));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn confirming_a_db_run_closes_the_prompt_and_runs_the_segment() {
        let (mut app, _d, _v) = app_with("prose only\n", EditorMode::Vim).await;
        app.vim.mode = crate::vim::mode::Mode::Modal;
        app.modal = Some(confirm(ConfirmPayload::DbSegment(0)));
        apply_completion(&mut app, Action::ConfirmDbRun, false);
        assert!(app.modal.is_none());
        assert_eq!(app.vim.mode, crate::vim::mode::Mode::Normal);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_confirm_for_another_flow_or_no_prompt_runs_nothing() {
        let (mut app, _d, _v) = app_with("x\n", EditorMode::Vim).await;
        app.modal = Some(confirm(ConfirmPayload::EnvName("dev".into())));
        apply_confirm_db_run(&mut app);
        let Some(Modal::ConfirmPrompt(state)) = &app.modal else {
            panic!("prompt kept: {:?}", app.modal);
        };
        assert!(matches!(&state.payload, ConfirmPayload::EnvName(n) if n == "dev"));
        app.modal = Some(popup(&["a"], ""));
        apply_confirm_db_run(&mut app);
        assert!(matches!(app.modal, Some(Modal::CompletionPopup(_))));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn cancelling_a_db_run_says_so_once_a_prompt_was_open() {
        let (mut app, _d, _v) = app_with("x\n", EditorMode::Vim).await;
        apply_completion(&mut app, Action::CancelDbRun, false);
        assert!(app.status_message.is_none());
        app.modal = Some(confirm(ConfirmPayload::DbSegment(0)));
        apply_cancel_db_run(&mut app);
        assert!(app.modal.is_none());
        assert_eq!(app.status_message.unwrap().text, "run cancelled");
    }
}
