//! Settings page key handler.

use crate::app::{SettingsPageState, SettingsSection};
use crate::input::action::Action;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::ModalOutcome;

/// Settings page handler.
///
/// - **Keymaps section**: every key goes to the Keymaps applier
///   ([`Action::SettingsKeymapKey`]) except, while it is not capturing
///   or searching, `Tab` / `Shift+Tab` (section) and `Ctrl-C` (close).
/// - **Theme / Editor**: `Tab` / `Shift+Tab` / `h` / `l` / arrows cycle
///   sections, `j` / `k` move, `Enter` applies the row, `-` / `+` step
///   an Editor value, `Esc` / `Ctrl-C` close.
pub(super) fn settings_page_handle_key(state: &SettingsPageState, key: KeyEvent) -> ModalOutcome {
    let KeyEvent {
        code, modifiers, ..
    } = key;
    let section_key = match (modifiers, code) {
        (_, KeyCode::Tab) => Some(Action::SettingsNextSection),
        (_, KeyCode::BackTab) => Some(Action::SettingsPrevSection),
        (KeyModifiers::CONTROL, KeyCode::Char('c')) => Some(Action::CloseSettingsPage),
        _ => None,
    };
    if state.section == SettingsSection::Keymaps {
        return match section_key {
            Some(action) if !state.keymaps.busy() => ModalOutcome::Emit(action),
            _ => ModalOutcome::Emit(Action::SettingsKeymapKey(key)),
        };
    }
    if let Some(action) = section_key {
        return ModalOutcome::Emit(action);
    }
    match (modifiers, code) {
        (_, KeyCode::Esc) => ModalOutcome::Emit(Action::CloseSettingsPage),
        // Section cycling with `h`/`l` matches the vim left/right
        // convention used by the connections page's column hint.
        (KeyModifiers::NONE, KeyCode::Char('l')) | (_, KeyCode::Right) => {
            ModalOutcome::Emit(Action::SettingsNextSection)
        }
        (KeyModifiers::NONE, KeyCode::Char('h')) | (_, KeyCode::Left) => {
            ModalOutcome::Emit(Action::SettingsPrevSection)
        }
        (_, KeyCode::Down) | (KeyModifiers::NONE, KeyCode::Char('j')) => {
            ModalOutcome::Emit(Action::SettingsMoveCursor(1))
        }
        (_, KeyCode::Up) | (KeyModifiers::NONE, KeyCode::Char('k')) => {
            ModalOutcome::Emit(Action::SettingsMoveCursor(-1))
        }
        (_, KeyCode::Enter) => ModalOutcome::Emit(Action::SettingsActivateRow),
        (_, KeyCode::Char('-')) => ModalOutcome::Emit(Action::SettingsStepRow(-1)),
        (_, KeyCode::Char('+') | KeyCode::Char('=')) => {
            ModalOutcome::Emit(Action::SettingsStepRow(1))
        }
        _ => ModalOutcome::Continue,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{CaptureMode, CaptureState};
    use crate::input::registry::Profile;

    fn ev(code: KeyCode, mods: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, mods)
    }

    fn k(code: KeyCode) -> KeyEvent {
        ev(code, KeyModifiers::NONE)
    }

    fn emitted(out: ModalOutcome) -> Option<Action> {
        match out {
            ModalOutcome::Emit(a) => Some(a),
            _ => None,
        }
    }

    fn page(section: SettingsSection) -> SettingsPageState {
        let mut s = SettingsPageState::new("/tmp/c.toml".into());
        s.section = section;
        s
    }

    fn press(state: &SettingsPageState, key: KeyEvent) -> Option<Action> {
        emitted(settings_page_handle_key(state, key))
    }

    #[test]
    fn keymaps_section_hands_keys_to_its_applier() {
        let s = page(SettingsSection::Keymaps);
        for key in [k(KeyCode::Enter), k(KeyCode::Esc), k(KeyCode::Char('j'))] {
            assert_eq!(press(&s, key), Some(Action::SettingsKeymapKey(key)));
        }
        assert_eq!(
            press(&s, k(KeyCode::Tab)),
            Some(Action::SettingsNextSection)
        );
        assert_eq!(
            press(&s, k(KeyCode::BackTab)),
            Some(Action::SettingsPrevSection)
        );
        let ctrl_c = ev(KeyCode::Char('c'), KeyModifiers::CONTROL);
        assert_eq!(press(&s, ctrl_c), Some(Action::CloseSettingsPage));
    }

    #[test]
    fn a_capture_or_search_takes_tab_and_ctrl_c_too() {
        let mut s = page(SettingsSection::Keymaps);
        s.keymaps.capture = Some(CaptureState {
            entry: 0,
            profile: Profile::Vim,
            mode: CaptureMode::Replace,
            keys: Vec::new(),
        });
        let ctrl_c = ev(KeyCode::Char('c'), KeyModifiers::CONTROL);
        assert_eq!(press(&s, ctrl_c), Some(Action::SettingsKeymapKey(ctrl_c)));
        s.keymaps.capture = None;
        s.keymaps.searching = true;
        let tab = k(KeyCode::Tab);
        assert_eq!(press(&s, tab), Some(Action::SettingsKeymapKey(tab)));
    }

    #[test]
    fn other_sections_navigate_and_close() {
        for section in [SettingsSection::Theme, SettingsSection::Editor] {
            let s = page(section);
            assert_eq!(press(&s, k(KeyCode::Esc)), Some(Action::CloseSettingsPage));
            assert_eq!(
                press(&s, k(KeyCode::Tab)),
                Some(Action::SettingsNextSection)
            );
            for key in [k(KeyCode::Char('l')), k(KeyCode::Right)] {
                assert_eq!(press(&s, key), Some(Action::SettingsNextSection));
            }
            for key in [k(KeyCode::Char('h')), k(KeyCode::Left)] {
                assert_eq!(press(&s, key), Some(Action::SettingsPrevSection));
            }
            for (key, d) in [
                (k(KeyCode::Char('j')), 1),
                (k(KeyCode::Down), 1),
                (k(KeyCode::Char('k')), -1),
                (k(KeyCode::Up), -1),
            ] {
                assert_eq!(press(&s, key), Some(Action::SettingsMoveCursor(d)));
            }
            assert_eq!(
                press(&s, k(KeyCode::Enter)),
                Some(Action::SettingsActivateRow)
            );
            for (c, d) in [('-', -1), ('+', 1), ('=', 1)] {
                assert_eq!(
                    press(&s, k(KeyCode::Char(c))),
                    Some(Action::SettingsStepRow(d))
                );
            }
            let out = settings_page_handle_key(&s, k(KeyCode::Char('z')));
            assert!(matches!(out, ModalOutcome::Continue));
        }
    }
}
