//! Editor section of the Settings page: the rows, how each shows its
//! value, and how `Enter` / `-` / `+` change it.

use super::settings_page::persist;
use crate::app::{App, SettingsSection};

pub(super) fn step_selected_editor_row(app: &mut App, delta: i32) {
    let idx = match app.modal.as_ref() {
        Some(crate::modal::Modal::Settings(s)) if s.section == SettingsSection::Editor => {
            s.editor_cursor
        }
        _ => return,
    };
    let Some(row) = EDITOR_ROWS.get(idx) else {
        return;
    };
    let blocks = &mut app.config.blocks;
    match row.kind {
        EditorRowKind::Mode => {
            app.config.editor.mode = match app.config.editor.mode {
                crate::config::EditorMode::Standard => crate::config::EditorMode::Vim,
                crate::config::EditorMode::Vim => crate::config::EditorMode::Standard,
            };
            // The editor scope reads `app.config.editor.mode` on every
            // input event so the toggle takes effect on the next key
            // — no extra refresh needed.
        }
        EditorRowKind::Mouse => {
            app.config.mouse_enabled = !app.config.mouse_enabled;
        }
        EditorRowKind::SideBySideWidth => {
            blocks.side_by_side_min_width =
                step_choice(blocks.side_by_side_min_width, SIDE_BY_SIDE_WIDTHS, delta);
        }
        EditorRowKind::InputMinRows => {
            blocks.input_min_rows = step_choice(blocks.input_min_rows, INPUT_MIN_ROWS, delta);
        }
        EditorRowKind::InputMaxPercent => {
            blocks.input_max_percent =
                step_choice(blocks.input_max_percent, INPUT_MAX_PERCENTS, delta);
        }
    }
    persist(app);
}

const SIDE_BY_SIDE_WIDTHS: &[u16] = &[0, 100, 120, 140, 160, 180, 200];
const INPUT_MIN_ROWS: &[u16] = &[3, 5, 8, 10, 12, 15];
const INPUT_MAX_PERCENTS: &[u16] = &[30, 40, 50, 60, 70, 80];

/// Next (`delta > 0`) or previous choice after `current`, wrapping. A
/// hand-edited value that is not a choice steps to the nearest choice
/// in that direction.
pub(crate) fn step_choice(current: u16, choices: &[u16], delta: i32) -> u16 {
    let n = choices.len() as i32;
    if n == 0 {
        return current;
    }
    let idx = match choices.iter().position(|&c| c == current) {
        Some(i) => i as i32 + delta.signum(),
        None if delta >= 0 => choices
            .iter()
            .position(|&c| c > current)
            .map_or(0, |i| i as i32),
        None => choices
            .iter()
            .rposition(|&c| c < current)
            .map_or(n - 1, |i| i as i32),
    };
    choices[idx.rem_euclid(n) as usize]
}

/// One row in the Editor section. The applier dispatches `Enter` to
/// the matching `editor_*` mutator by [`EditorRowKind`].
///
/// Rows are limited to settings that actually drive behaviour in the
/// running TUI — `Mode` swaps the input engine live; `Mouse` flips
/// the persisted flag (`terminal::setup` reads it on launch). Dead
/// config fields like `show_line_numbers` aren't surfaced here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorRowKind {
    Mode,
    Mouse,
    SideBySideWidth,
    InputMinRows,
    InputMaxPercent,
}

#[derive(Debug, Clone, Copy)]
struct EditorRowSpec {
    kind: EditorRowKind,
    label: &'static str,
}

const EDITOR_ROWS: &[EditorRowSpec] = &[
    EditorRowSpec {
        kind: EditorRowKind::Mode,
        label: "Editor mode",
    },
    EditorRowSpec {
        kind: EditorRowKind::Mouse,
        label: "Mouse enabled",
    },
    EditorRowSpec {
        kind: EditorRowKind::SideBySideWidth,
        label: "BLOCKS side by side from",
    },
    EditorRowSpec {
        kind: EditorRowKind::InputMinRows,
        label: "BLOCKS editor min height",
    },
    EditorRowSpec {
        kind: EditorRowKind::InputMaxPercent,
        label: "BLOCKS editor max height",
    },
];

/// Resolved view of an Editor row — label + current value formatted
/// the way the renderer should display it.
#[derive(Debug, Clone)]
pub struct EditorRowView {
    pub label: String,
    pub value: String,
    /// Right-column hint (contextual note about what the row means
    /// or when it's effective).
    pub hint: String,
}

pub fn editor_view(app: &App) -> Vec<EditorRowView> {
    let blocks = &app.config.blocks;
    EDITOR_ROWS
        .iter()
        .map(|row| {
            let (value, hint): (String, &str) = match row.kind {
                EditorRowKind::Mode => match app.config.editor.mode {
                    crate::config::EditorMode::Standard => {
                        ("Standard".into(), "Arrows + Ctrl-Z/Y/C/V/S, no modes.")
                    }
                    crate::config::EditorMode::Vim => {
                        ("Vim".into(), "Full modal engine: Normal, Insert, Visual.")
                    }
                },
                EditorRowKind::Mouse => (
                    bool_label(app.config.mouse_enabled),
                    "Takes effect on next launch.",
                ),
                EditorRowKind::SideBySideWidth => (
                    match blocks.side_by_side_min_width {
                        0 => "Off".into(),
                        w => format!("{w} cols"),
                    },
                    "Narrower panes stack the response under the request.",
                ),
                EditorRowKind::InputMinRows => (
                    format!("{} lines", blocks.input_min_rows),
                    "Stacked: the body / query editor grows from here as you type.",
                ),
                EditorRowKind::InputMaxPercent => (
                    format!("{}% of pane", blocks.input_max_percent),
                    "Stacked: past this the body / query editor scrolls.",
                ),
            };
            EditorRowView {
                label: row.label.to_string(),
                value,
                hint: hint.to_string(),
            }
        })
        .collect()
}

fn bool_label(on: bool) -> String {
    if on {
        "ON".into()
    } else {
        "OFF".into()
    }
}

pub(super) fn editor_row_count() -> usize {
    EDITOR_ROWS.len()
}

#[cfg(test)]
mod tests {
    use super::step_choice;

    const C: &[u16] = &[3, 5, 8];

    #[test]
    fn steps_forward_and_back_wrapping() {
        assert_eq!(step_choice(5, C, 1), 8);
        assert_eq!(step_choice(8, C, 1), 3, "wraps forward");
        assert_eq!(step_choice(5, C, -1), 3);
        assert_eq!(step_choice(3, C, -1), 8, "wraps back");
    }

    #[test]
    fn an_off_choice_value_lands_on_the_nearest_choice_in_that_direction() {
        assert_eq!(step_choice(6, C, 1), 8);
        assert_eq!(step_choice(6, C, -1), 5);
        assert_eq!(step_choice(9, C, 1), 3, "past the last wraps to the first");
        assert_eq!(
            step_choice(1, C, -1),
            8,
            "before the first wraps to the last"
        );
    }

    #[test]
    fn no_choices_keeps_the_value() {
        assert_eq!(step_choice(7, &[], 1), 7);
    }
}
