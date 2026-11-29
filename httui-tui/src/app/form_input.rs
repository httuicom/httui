//! Modal forms edit their text fields with the shared [`TextInput`]
//! (the element BLOCKS view regions use), so every field gets the full
//! vim / standard editing engine instead of a bare `LineEdit`.
//!
//! The `LineEdit`s on a form state stay the stored values the submit
//! logic reads; only the focused field carries an open input, written
//! back on focus change and before submit.

use super::{App, EditSubMode, TextInput};
use crate::config::EditorMode;
use crate::vim::lineedit::LineEdit;
use crate::vim::mode::Mode;

/// A form whose text fields are edited through a [`TextInput`].
pub trait FormFields {
    /// The stored value behind the focused control; `None` for toggles,
    /// selectors and lists.
    fn focused_line(&mut self) -> Option<&mut LineEdit>;
    /// Where the focused field's open input lives.
    fn input_slot(&mut self) -> &mut Option<TextInput>;
}

/// Write the open input back into its field and close it.
pub fn commit(form: &mut impl FormFields) {
    if let Some(input) = form.input_slot().take() {
        if let Some(line) = form.focused_line() {
            *line = LineEdit::from_str(input.single_line_text());
        }
    }
}

/// Copy the open input into its field without closing it — submit
/// reads the stored values, and a rejected submit keeps editing.
pub fn sync(form: &mut impl FormFields) {
    let text = form.input_slot().as_ref().map(|t| t.single_line_text());
    if let (Some(text), Some(line)) = (text, form.focused_line()) {
        *line = LineEdit::from_str(&text);
    }
}

/// Open an input on the focused field (nothing for non-text controls).
pub fn open(form: &mut impl FormFields, sub_mode: EditSubMode) {
    let text = form.focused_line().map(|l| l.as_str().to_string());
    *form.input_slot() = text.map(|t| TextInput::new(&t, sub_mode));
}

/// Move focus: commit the field being left, `step`, open the next one.
pub fn refocus<F: FormFields>(form: &mut F, sub_mode: EditSubMode, step: impl FnOnce(&mut F)) {
    commit(form);
    step(form);
    open(form, sub_mode);
}

impl App {
    /// Whether the open modal has a text field taking keystrokes.
    pub fn form_input_active(&self) -> bool {
        self.modal
            .as_ref()
            .is_some_and(|m| m.text_input().is_some())
    }

    /// Sub-mode for the next focused field: vim users browsing in
    /// NORMAL stay there; everyone else lands ready to type.
    pub fn form_field_sub_mode(&self) -> EditSubMode {
        if self.config.editor.mode == EditorMode::Vim && self.vim.mode == Mode::Normal {
            EditSubMode::Normal
        } else {
            EditSubMode::Insert
        }
    }

    /// Align the vim engine with the modal's focused control: INSERT or
    /// NORMAL per its input, NORMAL on toggles so `j`/`k` move focus.
    pub fn sync_form_vim_mode(&mut self) {
        let insert = self
            .modal
            .as_ref()
            .and_then(|m| m.text_input())
            .is_some_and(|t| t.sub_mode == EditSubMode::Insert);
        self.vim.mode = if insert { Mode::Insert } else { Mode::Normal };
        self.vim.visual_anchor = None;
        self.vim.reset_pending();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Form {
        a: LineEdit,
        b: LineEdit,
        on_toggle: bool,
        on_b: bool,
        input: Option<TextInput>,
    }

    impl FormFields for Form {
        fn focused_line(&mut self) -> Option<&mut LineEdit> {
            match (self.on_toggle, self.on_b) {
                (true, _) => None,
                (false, false) => Some(&mut self.a),
                (false, true) => Some(&mut self.b),
            }
        }
        fn input_slot(&mut self) -> &mut Option<TextInput> {
            &mut self.input
        }
    }

    #[test]
    fn open_edit_refocus_commits_into_the_stored_value() {
        let mut f = Form {
            a: LineEdit::from_str("one"),
            ..Form::default()
        };
        open(&mut f, EditSubMode::Insert);
        f.input.as_mut().unwrap().doc.insert_char_at_cursor('!');
        refocus(&mut f, EditSubMode::Normal, |f| f.on_b = true);
        assert_eq!(f.a.as_str(), "one!");
        let next = f.input.as_ref().expect("input on b");
        assert_eq!(next.sub_mode, EditSubMode::Normal);
        assert_eq!(next.current_text(), "");
    }

    #[test]
    fn toggles_get_no_input_and_commit_strips_line_breaks() {
        let mut f = Form::default();
        open(&mut f, EditSubMode::Insert);
        for c in "x\ny".chars() {
            f.input.as_mut().unwrap().doc.insert_char_at_cursor(c);
        }
        refocus(&mut f, EditSubMode::Insert, |f| f.on_toggle = true);
        assert_eq!(f.a.as_str(), "xy");
        assert!(f.input.is_none());
        commit(&mut f);
        assert_eq!(f.a.as_str(), "xy", "commit without an input is a no-op");
    }

    #[test]
    fn sync_writes_back_and_keeps_editing() {
        let mut f = Form::default();
        open(&mut f, EditSubMode::Insert);
        f.input.as_mut().unwrap().doc.insert_char_at_cursor('z');
        sync(&mut f);
        assert_eq!(f.a.as_str(), "z");
        assert!(f.input.is_some());
    }
}
