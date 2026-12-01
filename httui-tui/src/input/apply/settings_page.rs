//! Settings page action appliers — open / close, section and cursor
//! navigation, the Theme section, persistence. The Keymaps section's
//! keys live in `settings_keymaps`, the Editor section's rows in
//! `settings_editor`.

use crate::app::{App, SettingsPageState, SettingsSection, StatusKind};
use crate::buffer::Segment;
use crate::config::save_config;
use crate::input::action::Action;
use crate::vim::mode::Mode;

pub use super::settings_editor::{editor_view, EditorRowView};

pub(crate) fn apply_settings_page(app: &mut App, action: Action) {
    match action {
        Action::OpenSettings => dispatch_open_settings(app),
        Action::OpenAppSettings => {
            crate::commands::db::close_db_settings_modal(app);
            if let Err(msg) = open_settings_page(app) {
                app.set_status(StatusKind::Error, msg);
            }
        }
        Action::CloseSettingsPage => close_settings_page(app),
        Action::SettingsNextSection => with_page(app, |s| {
            s.section = s.section.next();
            s.keymaps.capture = None;
            s.last_error = None;
        }),
        Action::SettingsPrevSection => with_page(app, |s| {
            s.section = s.section.prev();
            s.keymaps.capture = None;
            s.last_error = None;
        }),
        Action::SettingsMoveCursor(delta) => move_cursor(app, delta),
        Action::SettingsActivateRow => activate_row(app),
        Action::SettingsKeymapKey(key) => super::settings_keymaps::handle_key(app, key),
        Action::SettingsStepRow(delta) => {
            super::settings_editor::step_selected_editor_row(app, delta)
        }
        _ => {}
    }
}

fn activate_row(app: &mut App) {
    let section = match app.modal.as_ref() {
        Some(crate::modal::Modal::Settings(s)) => s.section,
        _ => return,
    };
    match section {
        SettingsSection::Keymaps => {}
        SettingsSection::Theme => apply_selected_theme(app),
        SettingsSection::Editor => super::settings_editor::step_selected_editor_row(app, 1),
    }
}

/// `Alt+,` dispatcher. When the cursor sits on a DB or HTTP block
/// this opens the per-block settings modal (limit/timeout); anywhere
/// else it opens the app-wide Settings page.
fn dispatch_open_settings(app: &mut App) {
    if cursor_on_settings_block(app) {
        if let Err(msg) = crate::commands::db::open_db_settings_modal(app) {
            app.set_status(StatusKind::Error, msg);
        }
    } else if let Err(msg) = open_settings_page(app) {
        app.set_status(StatusKind::Error, msg);
    }
}

/// A block with settings is targeted: the BLOCKS selection, or the
/// block under the DOC cursor.
fn cursor_on_settings_block(app: &App) -> bool {
    let Some(segment_idx) = crate::commands::db::settings_target(app) else {
        return false;
    };
    matches!(
        app.document().and_then(|d| d.segments().get(segment_idx)),
        Some(Segment::Block(b)) if b.is_db() || b.is_http() || b.is_shell()
    )
}

/// Open the page; the Keymaps cursor starts on the active profile's
/// column.
pub(crate) fn open_settings_page(app: &mut App) -> Result<(), String> {
    let path = settings_config_path(app)?;
    let mut state = SettingsPageState::new(path);
    state.keymaps.column = crate::input::registry::Profile::from(app.config.editor.mode);
    app.modal = Some(crate::modal::Modal::Settings(state));
    app.vim.mode = Mode::Modal;
    app.vim.reset_pending();
    Ok(())
}

/// The file the Settings page saves to: the one the TUI loaded
/// (`--config` or the default). Tests never fall back to the user's
/// real config file.
fn settings_config_path(app: &App) -> Result<std::path::PathBuf, String> {
    if let Some(path) = &app.config_path {
        return Ok(path.clone());
    }
    #[cfg(test)]
    {
        Err("no config path".into())
    }
    #[cfg(not(test))]
    {
        crate::config::default_config_path().map_err(|e| format!("resolve config path: {e}"))
    }
}

fn close_settings_page(app: &mut App) {
    if matches!(app.modal, Some(crate::modal::Modal::Settings(_))) {
        app.modal = None;
    }
    app.vim.enter_normal();
}

fn with_page(app: &mut App, f: impl FnOnce(&mut SettingsPageState)) {
    if let Some(crate::modal::Modal::Settings(s)) = app.modal.as_mut() {
        f(s);
    }
}

fn move_cursor(app: &mut App, delta: i32) {
    let row_count = active_row_count(app);
    with_page(app, |s| {
        if row_count == 0 {
            return;
        }
        let last = row_count.saturating_sub(1) as i64;
        let cur = s.active_cursor() as i64;
        *s.active_cursor_mut() = (cur + delta as i64).clamp(0, last) as usize;
    });
}

fn active_row_count(app: &App) -> usize {
    let Some(crate::modal::Modal::Settings(s)) = app.modal.as_ref() else {
        return 0;
    };
    match s.section {
        SettingsSection::Keymaps => {
            super::settings_keymaps_view::keymap_rows(app, &s.keymaps).len()
        }
        SettingsSection::Theme => THEME_PRESETS.len(),
        SettingsSection::Editor => super::settings_editor::editor_row_count(),
    }
}

/// Built-in theme presets, in display order — also the cursor index
/// space for the Theme section.
pub const THEME_PRESETS: &[&str] = &[
    "default-dark",
    "default-light",
    "terminal-native",
    "tokyo-night",
];

/// Resolved view of a single Theme row.
#[derive(Debug, Clone)]
pub struct ThemeRowView {
    pub name: String,
    pub is_active: bool,
}

/// Snapshot of the Theme section: every preset + which one is live.
pub fn theme_view(app: &App) -> Vec<ThemeRowView> {
    THEME_PRESETS
        .iter()
        .map(|name| ThemeRowView {
            name: (*name).to_string(),
            is_active: app.config.theme == *name,
        })
        .collect()
}

fn apply_selected_theme(app: &mut App) {
    let idx = match app.modal.as_ref() {
        Some(crate::modal::Modal::Settings(s)) => s.theme_cursor,
        _ => return,
    };
    let Some(preset) = THEME_PRESETS.get(idx) else {
        return;
    };
    app.config.theme = (*preset).to_string();
    crate::ui::theme::init(preset, &app.config.palette);
    persist(app);
}

/// Write the current `app.config` to its file. On error, the message
/// is surfaced in the page footer so the user sees the failure
/// without losing the in-memory change.
pub(super) fn persist(app: &mut App) {
    let path = match app.modal.as_ref() {
        Some(crate::modal::Modal::Settings(s)) => s.config_path.clone(),
        _ => return,
    };
    let result = save_config(&path, &app.config);
    with_page(app, |s| {
        s.last_error = match result {
            Ok(()) => None,
            Err(e) => Some(format!("{e}")),
        };
    });
}
