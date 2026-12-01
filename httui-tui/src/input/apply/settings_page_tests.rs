//! Settings page applier tests.
//!
//! Uses the same async tempdir+sqlite fixture as `envs_page_tests`
//! so the applier runs against a real `App`.

#![cfg(test)]

use crate::app::{App, CaptureMode, CaptureState, SettingsPageState, SettingsSection};
use crate::config::Config;
use crate::input::action::Action;
use crate::modal::Modal;
use crate::vault::ResolvedVault;
use crate::vim::mode::Mode;
use httui_core::db::init_db;
use tempfile::TempDir;

use super::settings_page::apply_settings_page;

pub(super) async fn app_fixture(body: &str) -> (App, TempDir, TempDir) {
    let data = TempDir::new().unwrap();
    let vault = TempDir::new().unwrap();
    std::fs::write(vault.path().join("note.md"), body).unwrap();
    let pool = init_db(data.path()).await.unwrap();
    let resolved = ResolvedVault {
        vault: vault.path().to_path_buf(),
    };
    let mut app = App::new(Config::default(), resolved, pool);
    app.config_path = Some(data.path().join("config.toml"));
    (app, data, vault)
}

pub(super) fn page(app: &App) -> Option<&SettingsPageState> {
    if let Some(Modal::Settings(s)) = app.modal.as_ref() {
        Some(s)
    } else {
        None
    }
}

fn page_mut(app: &mut App) -> Option<&mut SettingsPageState> {
    if let Some(Modal::Settings(s)) = app.modal.as_mut() {
        Some(s)
    } else {
        None
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn open_settings_page_installs_modal_and_enters_modal_mode() {
    let (mut app, _d, _v) = app_fixture("stub\n").await;
    apply_settings_page(&mut app, Action::OpenSettings);
    let s = page(&app).expect("Settings modal open");
    assert_eq!(s.section, SettingsSection::Keymaps);
    assert_eq!(s.keymaps.cursor, 0);
    assert!(s.keymaps.capture.is_none());
    assert_eq!(app.vim.mode, Mode::Modal);
}

#[tokio::test(flavor = "multi_thread")]
async fn close_settings_page_clears_modal_and_restores_normal() {
    let (mut app, _d, _v) = app_fixture("stub\n").await;
    apply_settings_page(&mut app, Action::OpenSettings);
    apply_settings_page(&mut app, Action::CloseSettingsPage);
    assert!(app.modal.is_none());
    assert_eq!(app.vim.mode, Mode::Normal);
}

#[tokio::test(flavor = "multi_thread")]
async fn next_prev_cycle_sections() {
    let (mut app, _d, _v) = app_fixture("stub\n").await;
    apply_settings_page(&mut app, Action::OpenSettings);
    apply_settings_page(&mut app, Action::SettingsNextSection);
    assert_eq!(page(&app).unwrap().section, SettingsSection::Theme);
    apply_settings_page(&mut app, Action::SettingsNextSection);
    assert_eq!(page(&app).unwrap().section, SettingsSection::Editor);
    apply_settings_page(&mut app, Action::SettingsNextSection);
    assert_eq!(page(&app).unwrap().section, SettingsSection::Keymaps);
    apply_settings_page(&mut app, Action::SettingsPrevSection);
    assert_eq!(page(&app).unwrap().section, SettingsSection::Editor);
}

#[tokio::test(flavor = "multi_thread")]
async fn move_cursor_clamps_within_keymap_section() {
    let (mut app, _d, _v) = app_fixture("stub\n").await;
    apply_settings_page(&mut app, Action::OpenSettings);
    apply_settings_page(&mut app, Action::SettingsMoveCursor(-5));
    assert_eq!(page(&app).unwrap().keymaps.cursor, 0);
    apply_settings_page(&mut app, Action::SettingsMoveCursor(3));
    assert_eq!(page(&app).unwrap().keymaps.cursor, 3);
    // Push past the end — clamps to last row.
    let rows = super::settings_keymaps_view::keymap_rows(&app, &page(&app).unwrap().keymaps);
    apply_settings_page(&mut app, Action::SettingsMoveCursor(9999));
    assert_eq!(page(&app).unwrap().keymaps.cursor, rows.len() - 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn move_cursor_clamps_to_last_row_per_section() {
    let (mut app, _d, _v) = app_fixture("stub\n").await;
    apply_settings_page(&mut app, Action::OpenSettings);
    apply_settings_page(&mut app, Action::SettingsNextSection); // Theme
    apply_settings_page(&mut app, Action::SettingsMoveCursor(99));
    // Clamps to the last theme preset, whatever the count.
    let last_theme = crate::input::apply::settings_page::THEME_PRESETS.len() - 1;
    assert_eq!(page(&app).unwrap().theme_cursor, last_theme);
    // Clamps to the last Editor row, whatever the count.
    apply_settings_page(&mut app, Action::SettingsNextSection); // Editor
    apply_settings_page(&mut app, Action::SettingsMoveCursor(99));
    let last_editor = super::settings_page::editor_view(&app).len() - 1;
    assert_eq!(page(&app).unwrap().editor_cursor, last_editor);
}

#[tokio::test(flavor = "multi_thread")]
async fn switching_section_clears_capture_and_last_error() {
    let (mut app, _d, _v) = app_fixture("stub\n").await;
    apply_settings_page(&mut app, Action::OpenSettings);
    if let Some(s) = page_mut(&mut app) {
        s.keymaps.capture = Some(CaptureState {
            entry: 0,
            profile: crate::input::registry::Profile::Standard,
            mode: CaptureMode::Replace,
            keys: Vec::new(),
        });
        s.last_error = Some("disk full".into());
    }
    apply_settings_page(&mut app, Action::SettingsNextSection);
    let s = page(&app).unwrap();
    assert!(s.keymaps.capture.is_none());
    assert!(s.last_error.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn open_settings_saves_to_the_file_the_app_loaded() {
    let (mut app, data, _v) = app_fixture("stub\n").await;
    apply_settings_page(&mut app, Action::OpenSettings);
    assert_eq!(
        page(&app).unwrap().config_path,
        data.path().join("config.toml")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn open_settings_without_a_config_path_reports_instead_of_guessing() {
    let (mut app, _d, _v) = app_fixture("stub\n").await;
    app.config_path = None;
    apply_settings_page(&mut app, Action::OpenSettings);
    assert!(page(&app).is_none());
    let msg = app.status_message.as_ref().expect("error").text.clone();
    assert!(msg.contains("no config path"), "{msg}");
}

#[tokio::test(flavor = "multi_thread")]
async fn open_settings_falls_through_to_page_for_prose_cursor() {
    // Cursor stays on the prose segment of the fixture doc — no DB
    // block, so the contextual dispatcher opens the page.
    let (mut app, _d, _v) = app_fixture("just prose, no block\n").await;
    apply_settings_page(&mut app, Action::OpenSettings);
    assert!(page(&app).is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn close_settings_when_no_modal_is_noop() {
    let (mut app, _d, _v) = app_fixture("stub\n").await;
    // Pre-condition: no modal open.
    assert!(app.modal.is_none());
    apply_settings_page(&mut app, Action::CloseSettingsPage);
    assert!(app.modal.is_none());
    assert_eq!(app.vim.mode, Mode::Normal);
}

#[tokio::test(flavor = "multi_thread")]
async fn close_does_not_disturb_a_different_modal() {
    // If another modal is open and we accidentally fire
    // `CloseSettingsPage`, we must not nuke the unrelated modal.
    let (mut app, _d, _v) = app_fixture("stub\n").await;
    apply_settings_page(&mut app, Action::OpenSettings);
    // Swap in a different modal underneath us.
    app.modal = Some(Modal::Help(Default::default()));
    apply_settings_page(&mut app, Action::CloseSettingsPage);
    assert!(matches!(app.modal, Some(Modal::Help(_))));
}

#[tokio::test(flavor = "multi_thread")]
async fn cursor_actions_noop_when_settings_modal_not_open() {
    // Defensive: actions emitted from a stale subscription must not
    // touch an unrelated state shape.
    let (mut app, _d, _v) = app_fixture("stub\n").await;
    apply_settings_page(&mut app, Action::SettingsMoveCursor(1));
    apply_settings_page(&mut app, Action::SettingsNextSection);
    assert!(app.modal.is_none());
}

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

pub(super) fn key(code: KeyCode, mods: KeyModifiers) -> KeyEvent {
    KeyEvent::new(code, mods)
}

#[tokio::test(flavor = "multi_thread")]
async fn activate_row_on_theme_section_applies_preset_live() {
    use crate::ui::theme;
    let (mut app, _d, _v) = app_fixture("stub\n").await;
    apply_settings_page(&mut app, Action::OpenSettings);
    apply_settings_page(&mut app, Action::SettingsNextSection); // Theme
                                                                // Move cursor to "default-light" (idx 1).
    apply_settings_page(&mut app, Action::SettingsMoveCursor(1));
    apply_settings_page(&mut app, Action::SettingsActivateRow);

    assert_eq!(app.config.theme, "default-light");
    assert_eq!(theme::current().accent, theme::Theme::DEFAULT_LIGHT.accent);
    // Disk reflects it.
    let on_disk = std::fs::read_to_string(&page(&app).unwrap().config_path).unwrap();
    assert!(on_disk.contains("theme = \"default-light\""));

    // Restore process-wide default so other parallel tests aren't
    // affected by the global theme switch.
    theme::init("default-dark", &std::collections::BTreeMap::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn editor_toggle_mode_flips_standard_and_vim() {
    use crate::config::EditorMode;
    let (mut app, _d, _v) = app_fixture("stub\n").await;
    apply_settings_page(&mut app, Action::OpenSettings);
    apply_settings_page(&mut app, Action::SettingsNextSection); // Theme
    apply_settings_page(&mut app, Action::SettingsNextSection); // Editor
                                                                // Row 0 = Editor mode.
    assert_eq!(app.config.editor.mode, EditorMode::Standard);
    apply_settings_page(&mut app, Action::SettingsActivateRow);
    assert_eq!(app.config.editor.mode, EditorMode::Vim);
    apply_settings_page(&mut app, Action::SettingsActivateRow);
    assert_eq!(app.config.editor.mode, EditorMode::Standard);
    // Persisted to disk too.
    let on_disk = std::fs::read_to_string(&page(&app).unwrap().config_path).unwrap();
    assert!(on_disk.contains("mode = \"standard\""));
}

#[tokio::test(flavor = "multi_thread")]
async fn editor_toggle_mouse_flips_bool() {
    let (mut app, _d, _v) = app_fixture("stub\n").await;
    apply_settings_page(&mut app, Action::OpenSettings);
    apply_settings_page(&mut app, Action::SettingsNextSection);
    apply_settings_page(&mut app, Action::SettingsNextSection);
    apply_settings_page(&mut app, Action::SettingsMoveCursor(1)); // Mouse row
    let before = app.config.mouse_enabled;
    apply_settings_page(&mut app, Action::SettingsActivateRow);
    assert_eq!(app.config.mouse_enabled, !before);
}

#[tokio::test(flavor = "multi_thread")]
async fn editor_view_reports_current_values() {
    let (mut app, _d, _v) = app_fixture("stub\n").await;
    app.config.editor.mode = crate::config::EditorMode::Vim;
    app.config.mouse_enabled = true;
    let view = super::settings_page::editor_view(&app);
    let by_label = |needle: &str| view.iter().find(|r| r.label.contains(needle)).unwrap();
    assert_eq!(by_label("mode").value, "Vim");
    assert_eq!(by_label("Mouse").value, "ON");
}

#[tokio::test(flavor = "multi_thread")]
async fn editor_mode_description_follows_the_selected_value() {
    let (mut app, _d, _v) = app_fixture("stub\n").await;
    apply_settings_page(&mut app, Action::OpenSettings);
    page_mut(&mut app).unwrap().section = SettingsSection::Editor;
    let mode_hint = |app: &App| {
        let view = super::settings_page::editor_view(app);
        view.into_iter()
            .find(|r| r.label.contains("mode"))
            .unwrap()
            .hint
    };
    let standard = mode_hint(&app);
    assert!(standard.contains("Ctrl-Z"), "{standard}");
    assert!(!standard.contains("modal"), "{standard}");

    apply_settings_page(&mut app, Action::SettingsActivateRow);
    let vim = mode_hint(&app);
    assert!(vim.contains("modal engine"), "{vim}");
    assert!(!vim.contains("Ctrl-Z"), "{vim}");
}

#[tokio::test(flavor = "multi_thread")]
async fn blocks_layout_rows_step_their_value_and_persist() {
    let (mut app, _d, _v) = app_fixture("stub\n").await;
    apply_settings_page(&mut app, Action::OpenSettings);
    page_mut(&mut app).unwrap().section = SettingsSection::Editor;
    let view = super::settings_page::editor_view(&app);
    let row = |needle: &str| view.iter().position(|r| r.label.contains(needle)).unwrap();
    let (side, min, max) = (row("side by side"), row("min height"), row("max height"));

    page_mut(&mut app).unwrap().editor_cursor = side;
    apply_settings_page(&mut app, Action::SettingsActivateRow);
    assert_eq!(app.config.blocks.side_by_side_min_width, 160);
    apply_settings_page(&mut app, Action::SettingsStepRow(-1));
    apply_settings_page(&mut app, Action::SettingsStepRow(-1));
    assert_eq!(app.config.blocks.side_by_side_min_width, 120);

    page_mut(&mut app).unwrap().editor_cursor = min;
    apply_settings_page(&mut app, Action::SettingsStepRow(1));
    assert_eq!(app.config.blocks.input_min_rows, 8);

    page_mut(&mut app).unwrap().editor_cursor = max;
    apply_settings_page(&mut app, Action::SettingsStepRow(-1));
    assert_eq!(app.config.blocks.input_max_percent, 40);

    let on_disk = std::fs::read_to_string(&page(&app).unwrap().config_path).unwrap();
    assert!(
        on_disk.contains("side_by_side_min_width = 120"),
        "{on_disk}"
    );
    assert!(on_disk.contains("input_min_rows = 8"), "{on_disk}");
    assert!(on_disk.contains("input_max_percent = 40"), "{on_disk}");
    assert!(page(&app).unwrap().last_error.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn blocks_layout_rows_show_their_values() {
    let (mut app, _d, _v) = app_fixture("stub\n").await;
    app.config.blocks.side_by_side_min_width = 0;
    app.config.blocks.input_min_rows = 8;
    app.config.blocks.input_max_percent = 60;
    let view = super::settings_page::editor_view(&app);
    let by_label = |needle: &str| view.iter().find(|r| r.label.contains(needle)).unwrap();
    assert_eq!(by_label("side by side").value, "Off");
    assert_eq!(by_label("min height").value, "8 lines");
    assert_eq!(by_label("max height").value, "60% of pane");
    app.config.blocks.side_by_side_min_width = 140;
    let view = super::settings_page::editor_view(&app);
    let side = view
        .iter()
        .find(|r| r.label.contains("side by side"))
        .unwrap();
    assert_eq!(side.value, "140 cols");
}

#[tokio::test(flavor = "multi_thread")]
async fn stepping_outside_the_editor_section_does_nothing() {
    let (mut app, _d, _v) = app_fixture("stub\n").await;
    apply_settings_page(&mut app, Action::OpenSettings);
    let before = app.config.mouse_enabled;
    apply_settings_page(&mut app, Action::SettingsStepRow(1));
    assert_eq!(app.config.mouse_enabled, before);
    assert_eq!(app.config.editor.mode, Config::default().editor.mode);
}

#[tokio::test(flavor = "multi_thread")]
async fn theme_view_marks_the_currently_active_preset() {
    let (mut app, _d, _v) = app_fixture("stub\n").await;
    app.config.theme = "terminal-native".into();
    let view = super::settings_page::theme_view(&app);
    assert!(view
        .iter()
        .any(|r| r.name == "terminal-native" && r.is_active));
    assert!(view.iter().filter(|r| r.is_active).count() == 1);
}
