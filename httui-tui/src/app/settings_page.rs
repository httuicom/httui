//! Settings page state.
//!
//! Single modal surface with three sections (Keymaps / Theme /
//! Editor). Every mutation persists through `crate::config::save_config`
//! so closing the modal never loses state.

use std::path::PathBuf;

use crate::input::registry::seq::Key;
use crate::input::registry::{Category, Profile};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum SettingsSection {
    #[default]
    Keymaps,
    Theme,
    Editor,
}

impl SettingsSection {
    pub const ALL: [Self; 3] = [Self::Keymaps, Self::Theme, Self::Editor];

    pub fn label(self) -> &'static str {
        match self {
            Self::Keymaps => "Keymaps",
            Self::Theme => "Theme",
            Self::Editor => "Editor",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Keymaps => Self::Theme,
            Self::Theme => Self::Editor,
            Self::Editor => Self::Keymaps,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            Self::Keymaps => Self::Editor,
            Self::Theme => Self::Keymaps,
            Self::Editor => Self::Theme,
        }
    }
}

/// What a finished capture does with its keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureMode {
    /// Enter: the keys become the only binding.
    Replace,
    /// `a`: the keys are added as an alternate.
    Add,
}

/// A binding being recorded for one entry and profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaptureState {
    /// Index into `crate::input::registry::entries`.
    pub entry: usize,
    pub profile: Profile,
    pub mode: CaptureMode,
    /// Keys typed so far; a vim sequence grows until Enter.
    pub keys: Vec<Key>,
}

/// Outcome of the last keymap edit, shown in the detail panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub error: bool,
    pub text: String,
}

impl Notice {
    pub fn ok(text: impl Into<String>) -> Self {
        Self {
            error: false,
            text: text.into(),
        }
    }

    pub fn error(text: impl Into<String>) -> Self {
        Self {
            error: true,
            text: text.into(),
        }
    }
}

/// The Keymaps section: grouped rows, a Standard / Vim column cursor,
/// folding, search and the capture in progress.
#[derive(Debug, Clone)]
pub struct KeymapPageState {
    /// Index into the visible rows.
    pub cursor: usize,
    /// The column Enter / `a` / `d` / `r` act on.
    pub column: Profile,
    pub collapsed: Vec<Category>,
    pub search: String,
    /// `/` was pressed: keys type into the search.
    pub searching: bool,
    pub capture: Option<CaptureState>,
    pub notice: Option<Notice>,
}

impl KeymapPageState {
    pub fn new(column: Profile) -> Self {
        Self {
            cursor: 0,
            column,
            collapsed: Vec::new(),
            search: String::new(),
            searching: false,
            capture: None,
            notice: None,
        }
    }

    /// Keys go to the capture or the search instead of navigation.
    pub fn busy(&self) -> bool {
        self.capture.is_some() || self.searching
    }
}

#[derive(Debug)]
pub struct SettingsPageState {
    pub section: SettingsSection,
    pub keymaps: KeymapPageState,
    pub theme_cursor: usize,
    pub editor_cursor: usize,
    /// Captured at open so the applier can `save_config` without
    /// re-resolving on every mutation.
    pub config_path: PathBuf,
    pub last_error: Option<String>,
}

impl SettingsPageState {
    pub fn new(config_path: PathBuf) -> Self {
        Self {
            section: SettingsSection::default(),
            keymaps: KeymapPageState::new(Profile::Standard),
            theme_cursor: 0,
            editor_cursor: 0,
            config_path,
            last_error: None,
        }
    }

    pub fn active_cursor(&self) -> usize {
        match self.section {
            SettingsSection::Keymaps => self.keymaps.cursor,
            SettingsSection::Theme => self.theme_cursor,
            SettingsSection::Editor => self.editor_cursor,
        }
    }

    pub fn active_cursor_mut(&mut self) -> &mut usize {
        match self.section {
            SettingsSection::Keymaps => &mut self.keymaps.cursor,
            SettingsSection::Theme => &mut self.theme_cursor,
            SettingsSection::Editor => &mut self.editor_cursor,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn section_cycles_forward_through_all_three() {
        let mut s = SettingsSection::default();
        assert_eq!(s, SettingsSection::Keymaps);
        s = s.next();
        assert_eq!(s, SettingsSection::Theme);
        s = s.next();
        assert_eq!(s, SettingsSection::Editor);
        s = s.next();
        assert_eq!(s, SettingsSection::Keymaps);
    }

    #[test]
    fn section_cycles_backward() {
        let s = SettingsSection::Keymaps.prev();
        assert_eq!(s, SettingsSection::Editor);
        assert_eq!(s.prev(), SettingsSection::Theme);
    }

    #[test]
    fn active_cursor_tracks_section() {
        let mut state = SettingsPageState::new(PathBuf::from("/tmp/cfg.toml"));
        state.keymaps.cursor = 3;
        state.theme_cursor = 1;
        state.editor_cursor = 2;

        state.section = SettingsSection::Keymaps;
        assert_eq!(state.active_cursor(), 3);
        state.section = SettingsSection::Theme;
        assert_eq!(state.active_cursor(), 1);
        state.section = SettingsSection::Editor;
        assert_eq!(state.active_cursor(), 2);
    }

    #[test]
    fn active_cursor_mut_writes_into_active_section() {
        let mut state = SettingsPageState::new(PathBuf::from("/tmp/cfg.toml"));
        state.section = SettingsSection::Theme;
        *state.active_cursor_mut() = 5;
        assert_eq!(state.theme_cursor, 5);
        assert_eq!(state.keymaps.cursor, 0);
        assert_eq!(state.editor_cursor, 0);
    }

    #[test]
    fn section_label_round_trips_through_all() {
        for s in SettingsSection::ALL {
            assert!(!s.label().is_empty());
        }
    }

    #[test]
    fn keymap_page_is_busy_while_capturing_or_searching() {
        let mut k = KeymapPageState::new(Profile::Vim);
        assert!(!k.busy());
        k.searching = true;
        assert!(k.busy());
        k.searching = false;
        k.capture = Some(CaptureState {
            entry: 0,
            profile: Profile::Vim,
            mode: CaptureMode::Add,
            keys: Vec::new(),
        });
        assert!(k.busy());
        assert!(Notice::error("x").error && !Notice::ok("y").error);
    }
}
