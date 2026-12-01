use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::app::{
    BlocksUnsavedPromptState, ConfirmPayload, ConfirmPromptState, DbRowDetailState, EnvFormState,
    SettingsPageState, TabPickerState, VaultMissingSecretsState,
};
use crate::config::EditorMode;
use crate::input::action::Action;
use crate::modal::{Modal, ModalKeyCtx, ModalOutcome, PromptKind};
use crate::vim::mode::Mode;
use crate::vim::VimState;

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

const Q: KeyCode = KeyCode::Char('q');

fn press(m: &mut Modal, editor: EditorMode, vim_mode: Mode, k: KeyEvent) -> ModalOutcome {
    let mut vim = VimState::new();
    vim.mode = vim_mode;
    let mut ctx = ModalKeyCtx {
        vim: &mut vim,
        editor_mode: editor,
    };
    m.handle_key_with_ctx(k, &mut ctx)
}

fn vim_q(m: &mut Modal) -> ModalOutcome {
    press(m, EditorMode::Vim, Mode::Modal, key(Q))
}

fn emitted(o: ModalOutcome) -> Option<Action> {
    match o {
        ModalOutcome::Emit(a) => Some(a),
        _ => None,
    }
}

fn detail() -> Modal {
    Modal::DbRowDetail(DbRowDetailState {
        segment_idx: 0,
        row: 0,
        title: "row".into(),
        doc: crate::buffer::Document::from_markdown("id: 1\n").unwrap(),
        viewport_height: 5,
        viewport_top: 0,
    })
}

#[test]
fn q_closes_lists_pages_and_help_like_esc() {
    let mut picker = Modal::TabPicker(TabPickerState {
        entries: Vec::new(),
        selected: 0,
    });
    assert_eq!(emitted(vim_q(&mut picker)), Some(Action::CloseTabPicker));
    let mut log = Modal::GitLogPage(crate::git::GitLogPageState::new(Vec::new()));
    assert_eq!(emitted(vim_q(&mut log)), Some(Action::CloseGitLogPage));
    assert!(matches!(
        vim_q(&mut Modal::Help(Default::default())),
        ModalOutcome::Close
    ));
    for editor in [EditorMode::Vim, EditorMode::Standard] {
        let mut page = SettingsPageState::new("/tmp/c.toml".into());
        page.section = crate::app::SettingsSection::Theme;
        let mut settings = Modal::Settings(page);
        let out = press(&mut settings, editor, Mode::Modal, key(Q));
        assert_eq!(emitted(out), Some(Action::CloseSettingsPage), "{editor:?}");
    }
}

#[test]
fn q_cancels_prompts_without_confirming_or_discarding() {
    let mut confirm = Modal::ConfirmPrompt(ConfirmPromptState {
        title: "Delete".into(),
        body: String::new(),
        on_confirm: Action::ConfirmConnectionDelete,
        on_cancel: Action::CancelConnectionDelete,
        payload: ConfirmPayload::ConnectionName("x".into()),
    });
    assert_eq!(
        emitted(vim_q(&mut confirm)),
        Some(Action::CancelConnectionDelete)
    );
    let mut unsaved = Modal::BlocksUnsavedPrompt(BlocksUnsavedPromptState {
        dirty: Vec::new(),
        focus: Default::default(),
    });
    assert_eq!(
        emitted(vim_q(&mut unsaved)),
        Some(Action::BlocksUnsavedPromptCancel)
    );
}

#[test]
fn q_is_typed_into_query_and_prompt_lines() {
    let mut cmd = Modal::Prompt(PromptKind::Cmdline, crate::vim::lineedit::LineEdit::new());
    assert_eq!(emitted(vim_q(&mut cmd)), Some(Action::CmdlineChar('q')));
    let mut open = Modal::QuickOpen(crate::vim::quickopen::QuickOpen::default());
    assert_ne!(emitted(vim_q(&mut open)), Some(Action::QuickOpenCancel));
}

#[test]
fn q_during_a_rebind_capture_is_the_captured_key() {
    let mut page = SettingsPageState::new("/tmp/c.toml".into());
    page.keymaps.capture = Some(crate::app::CaptureState {
        entry: 0,
        profile: crate::input::registry::Profile::Vim,
        mode: crate::app::CaptureMode::Replace,
        keys: Vec::new(),
    });
    let mut m = Modal::Settings(page);
    assert_eq!(
        emitted(vim_q(&mut m)),
        Some(Action::SettingsKeymapKey(key(Q)))
    );
}

#[test]
fn forms_close_on_q_only_in_vim_normal() {
    let form = || Modal::EnvForm(EnvFormState::default());
    assert_eq!(
        emitted(press(&mut form(), EditorMode::Vim, Mode::Normal, key(Q))),
        Some(Action::CloseEnvForm)
    );
    assert!(matches!(
        press(&mut form(), EditorMode::Vim, Mode::Insert, key(Q)),
        ModalOutcome::Forward
    ));
    assert!(matches!(
        press(&mut form(), EditorMode::Standard, Mode::Insert, key(Q)),
        ModalOutcome::Forward
    ));
    let browse = |editing| {
        Modal::VaultMissingSecrets(VaultMissingSecretsState {
            items: Vec::new(),
            selected: 0,
            editing,
            input: None,
        })
    };
    assert_eq!(
        emitted(press(
            &mut browse(false),
            EditorMode::Standard,
            Mode::Modal,
            key(Q)
        )),
        Some(Action::CloseVaultMissingSecrets)
    );
    assert!(matches!(
        press(
            &mut browse(true),
            EditorMode::Standard,
            Mode::Insert,
            key(Q)
        ),
        ModalOutcome::Forward
    ));
}

#[test]
fn vim_detail_closes_on_esc_and_q_once_no_chord_is_pending() {
    for k in [key(KeyCode::Esc), key(Q)] {
        let out = press(&mut detail(), EditorMode::Vim, Mode::DbRowDetail, k);
        assert_eq!(emitted(out), Some(Action::CloseDbRowDetail), "{k:?}");
    }
    let mut vim = VimState::new();
    vim.mode = Mode::DbRowDetail;
    vim.pending_count = Some(3);
    let mut ctx = ModalKeyCtx {
        vim: &mut vim,
        editor_mode: EditorMode::Vim,
    };
    let out = detail().handle_key_with_ctx(key(KeyCode::Esc), &mut ctx);
    assert_ne!(
        emitted(out),
        Some(Action::CloseDbRowDetail),
        "Esc drops the count"
    );
}

#[test]
fn standard_detail_closes_on_q_and_keeps_ctrl_c_for_copy() {
    let out = press(&mut detail(), EditorMode::Standard, Mode::Normal, key(Q));
    assert_eq!(emitted(out), Some(Action::CloseDbRowDetail));
    let copy = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
    let out = press(&mut detail(), EditorMode::Standard, Mode::Normal, copy);
    assert_eq!(emitted(out), Some(Action::CopyDbRowDetailJson));
}

#[test]
fn vim_detail_on_a_forwarded_visual_mode_keeps_q() {
    let out = press(&mut detail(), EditorMode::Vim, Mode::Visual, key(Q));
    assert!(matches!(out, ModalOutcome::Forward));
}

#[test]
fn ctrl_q_and_alt_q_are_not_close_requests() {
    let picker = || {
        Modal::TabPicker(TabPickerState {
            entries: Vec::new(),
            selected: 0,
        })
    };
    for mods in [KeyModifiers::CONTROL, KeyModifiers::ALT] {
        let out = press(
            &mut picker(),
            EditorMode::Vim,
            Mode::Modal,
            KeyEvent::new(Q, mods),
        );
        assert!(matches!(out, ModalOutcome::Continue), "{mods:?}");
    }
}
