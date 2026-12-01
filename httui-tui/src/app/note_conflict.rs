//! Unsaved edits over a note that changed on disk: ask which side wins,
//! like the desktop's conflict banner, in both editor profiles (standard
//! has no `:e!`). The prompt opens while the conflicting copy is on
//! screen and no other modal is up; a conflict on a note the user left
//! is dropped, and showing that note again detects it anew.

use std::path::Path;

use super::{vault_relative, App, ConfirmPayload, ConfirmPromptState, StatusKind};
use crate::buffer::Document;
use crate::input::action::Action;
use crate::modal::Modal;

impl App {
    /// The shown copy of `rel` has unsaved edits over a newer file.
    pub(super) fn flag_conflict(&mut self, rel: &Path) {
        self.pending_conflict = Some(rel.to_path_buf());
        self.set_status(
            StatusKind::Error,
            format!(
                "{} changed on disk while you have unsaved edits",
                rel.display()
            ),
        );
        self.ask_pending_conflict();
    }

    /// Called after every key: open the pending prompt once the screen
    /// is free, while the note is still shown and still has edits.
    pub fn ask_pending_conflict(&mut self) {
        if self.modal.is_some() {
            return;
        }
        let Some(rel) = self.pending_conflict.take() else {
            return;
        };
        let pane = self.active_pane();
        let shown = pane
            .and_then(|p| p.document_path.as_deref())
            .map(|p| vault_relative(&self.vault_path, p));
        let dirty = pane
            .and_then(|p| p.document.as_ref())
            .is_some_and(Document::is_dirty);
        if shown.as_deref() != Some(rel.as_path()) || !dirty {
            return;
        }
        self.modal = Some(Modal::ConfirmPrompt(ConfirmPromptState {
            title: "File changed on disk".into(),
            body: format!(
                "{} changed on disk while you have unsaved edits. \
                 y reloads it and drops your edits; n keeps them, and saving overwrites the file.",
                rel.display()
            ),
            on_confirm: Action::ReloadNoteDiscardingEdits,
            on_cancel: Action::KeepNoteEdits,
            payload: ConfirmPayload::NoteConflict,
        }));
    }

    /// Close the prompt with the user's pick.
    pub(crate) fn resolve_conflict(&mut self, reload: bool) {
        self.modal = None;
        if !reload {
            self.acknowledge_disk_version();
            self.set_status(
                StatusKind::Info,
                "kept your edits; saving overwrites the file on disk",
            );
            return;
        }
        match self.reload_document(true) {
            Ok(msg) => self.set_status(StatusKind::Info, msg),
            Err(e) => self.set_status(StatusKind::Error, e),
        }
    }

    /// Keeping the edits accepts the file as it is now as the shown
    /// copy's baseline, so the same disk version doesn't ask again on
    /// every switch; a later change on disk does.
    fn acknowledge_disk_version(&mut self) {
        let vault = self.vault_path.to_string_lossy().to_string();
        let Some(pane) = self.active_pane_mut() else {
            return;
        };
        let Some(rel) = pane.document_path.clone() else {
            return;
        };
        let rel = vault_relative(std::path::Path::new(&vault), &rel);
        let Ok(disk) = httui_core::fs::read_note(&vault, &rel.to_string_lossy()) else {
            return;
        };
        if let Some(doc) = pane.document.as_mut() {
            doc.note_disk_text(&disk);
        }
    }
}
