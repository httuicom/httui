//! Settings → Keymaps keys: navigation, folding, search, and the edits
//! (capture a binding, add an alternate, remove one, reset) — each edit
//! is checked for conflicts, written to config.toml and applied to the
//! live keymap at once.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::settings_keymaps_view::{
    bindings, config_line, default_bindings, keymap_rows, KeymapRow,
};
use crate::app::{App, CaptureMode, CaptureState, KeymapPageState, Notice};
use crate::input::registry::conflicts::conflicts_for;
use crate::input::registry::keymap::Keymap;
use crate::input::registry::seq::{format_seq, Key, Seq};
use crate::input::registry::{entries, Ctx, Profile, Storage};

/// Longest vim sequence a capture records before finishing by itself.
const MAX_SEQ: usize = 4;

/// One key on the Keymaps section.
pub(crate) fn handle_key(app: &mut App, key: KeyEvent) {
    let Some(page) = page(app) else {
        return;
    };
    if page.capture.is_some() {
        capture_key(app, key);
    } else if page.searching {
        search_key(app, key);
    } else {
        nav_key(app, key);
    }
}

fn page(app: &App) -> Option<&KeymapPageState> {
    match app.modal.as_ref()? {
        crate::modal::Modal::Settings(s) => Some(&s.keymaps),
        _ => None,
    }
}

fn with_page(app: &mut App, f: impl FnOnce(&mut KeymapPageState)) {
    if let Some(crate::modal::Modal::Settings(s)) = app.modal.as_mut() {
        f(&mut s.keymaps);
    }
}

fn notice(app: &mut App, n: Notice) {
    with_page(app, |p| p.notice = Some(n));
}

fn current_row(app: &App) -> Option<KeymapRow> {
    let page = page(app)?;
    keymap_rows(app, page).get(page.cursor).copied()
}

fn nav_key(app: &mut App, key: KeyEvent) {
    let plain = !key
        .modifiers
        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
    match key.code {
        KeyCode::Esc => escape(app),
        KeyCode::Down => move_cursor(app, 1),
        KeyCode::Up => move_cursor(app, -1),
        KeyCode::PageDown => move_cursor(app, 10),
        KeyCode::PageUp => move_cursor(app, -10),
        KeyCode::Home => move_cursor(app, i64::MIN / 2),
        KeyCode::End => move_cursor(app, i64::MAX / 2),
        KeyCode::Left | KeyCode::Right => switch_column(app),
        KeyCode::Enter => activate(app),
        KeyCode::Char(c) if plain => match c {
            'j' => move_cursor(app, 1),
            'k' => move_cursor(app, -1),
            'g' => move_cursor(app, i64::MIN / 2),
            'G' => move_cursor(app, i64::MAX / 2),
            'h' | 'l' => switch_column(app),
            ' ' => toggle_fold(app),
            'a' => begin_capture(app, CaptureMode::Add),
            'd' => remove_binding(app),
            'r' => reset_binding(app),
            '/' => with_page(app, |p| {
                p.searching = true;
                p.notice = None;
            }),
            _ => {}
        },
        _ => {}
    }
}

fn escape(app: &mut App) {
    let filtered = page(app).is_some_and(|p| !p.search.is_empty());
    if filtered {
        with_page(app, |p| {
            p.search.clear();
            p.cursor = 0;
        });
    } else {
        super::settings_page::apply_settings_page(
            app,
            crate::input::action::Action::CloseSettingsPage,
        );
    }
}

fn move_cursor(app: &mut App, delta: i64) {
    let total = page(app).map_or(0, |p| keymap_rows(app, p).len());
    with_page(app, |p| {
        let last = total.saturating_sub(1) as i64;
        p.cursor = (p.cursor as i64 + delta).clamp(0, last.max(0)) as usize;
        p.notice = None;
    });
}

fn switch_column(app: &mut App) {
    with_page(app, |p| {
        p.column = p.column.other();
        p.notice = None;
    });
}

fn activate(app: &mut App) {
    match current_row(app) {
        Some(KeymapRow::Header { .. }) => toggle_fold(app),
        Some(KeymapRow::Entry(_)) => begin_capture(app, CaptureMode::Replace),
        Some(KeymapRow::Builtin(_)) => notice(app, Notice::error("Built-in key: not remappable")),
        None => {}
    }
}

/// Fold or unfold the category the cursor is in, keeping the cursor
/// on its header.
fn toggle_fold(app: &mut App) {
    let Some(page) = page(app) else {
        return;
    };
    let rows = keymap_rows(app, page);
    let header = rows[..=page.cursor.min(rows.len().saturating_sub(1))]
        .iter()
        .enumerate()
        .rev()
        .find_map(|(i, r)| match r {
            KeymapRow::Header { category, .. } => Some((i, *category)),
            _ => None,
        });
    let Some((at, category)) = header else {
        return;
    };
    with_page(app, |p| {
        if let Some(pos) = p.collapsed.iter().position(|c| *c == category) {
            p.collapsed.remove(pos);
        } else {
            p.collapsed.push(category);
        }
        p.cursor = at;
    });
}

fn search_key(app: &mut App, key: KeyEvent) {
    match key.code {
        KeyCode::Esc => with_page(app, |p| {
            p.searching = false;
            p.search.clear();
            p.cursor = 0;
        }),
        KeyCode::Enter | KeyCode::Down => with_page(app, |p| p.searching = false),
        KeyCode::Backspace => with_page(app, |p| {
            if p.search.pop().is_none() {
                p.searching = false;
            }
            p.cursor = 0;
        }),
        _ => {
            if let Some(c) = crate::input::keynorm::typed_char(key) {
                with_page(app, |p| {
                    p.search.push(c);
                    p.cursor = 0;
                });
            }
        }
    }
}

/// The selected entry and the column profile, when it can take a
/// binding there.
fn target(app: &mut App) -> Option<(usize, Profile)> {
    let column = page(app)?.column;
    match current_row(app)? {
        KeymapRow::Entry(i) if entries()[i].available(column) => Some((i, column)),
        KeymapRow::Entry(_) => {
            notice(
                app,
                Notice::error(format!("Not a {} command", column.label())),
            );
            None
        }
        KeymapRow::Builtin(_) => {
            notice(app, Notice::error("Built-in key: not remappable"));
            None
        }
        KeymapRow::Header { .. } => None,
    }
}

fn begin_capture(app: &mut App, mode: CaptureMode) {
    let Some((entry, profile)) = target(app) else {
        return;
    };
    with_page(app, |p| {
        p.capture = Some(CaptureState {
            entry,
            profile,
            mode,
            keys: Vec::new(),
        });
        p.notice = None;
    });
}

fn capture_key(app: &mut App, key: KeyEvent) {
    let Some(cap) = page(app).and_then(|p| p.capture.clone()) else {
        return;
    };
    if key.code == KeyCode::Esc {
        with_page(app, |p| p.capture = None);
        return;
    }
    let mut keys = cap.keys.clone();
    if cap.profile == Profile::Vim && !keys.is_empty() {
        match key.code {
            KeyCode::Enter => return finish(app, cap, keys),
            KeyCode::Backspace => {
                keys.pop();
                return with_page(app, |p| set_keys(p, keys));
            }
            _ => {}
        }
    }
    let Some(k) = Key::from_event(key) else {
        return notice(app, Notice::error("That key can't be a binding"));
    };
    keys.push(k);
    let done =
        cap.profile == Profile::Standard || k.code == KeyCode::Enter || keys.len() >= MAX_SEQ;
    if done {
        finish(app, cap, keys);
    } else {
        with_page(app, |p| set_keys(p, keys));
    }
}

fn set_keys(p: &mut KeymapPageState, keys: Seq) {
    if let Some(c) = p.capture.as_mut() {
        c.keys = keys;
    }
}

/// Validate and store a captured binding. A conflict refuses it.
fn finish(app: &mut App, cap: CaptureState, seq: Seq) {
    with_page(app, |p| p.capture = None);
    let entry = &entries()[cap.entry];
    let text = format_seq(&seq);
    let typing_ctx = entry.ctx.intersects(Ctx::EDITOR.union(Ctx::EDIT));
    if cap.profile == Profile::Standard && typing_ctx && !seq[0].is_command() {
        return notice(
            app,
            Notice::error(format!(
                "✗ `{text}` would type text — Standard editor bindings need Ctrl, Alt or a special key"
            )),
        );
    }
    let current = bindings(app, cap.entry, cap.profile).unwrap_or_default();
    if current.contains(&text) {
        return notice(
            app,
            Notice::error(format!("`{text}` is already bound here")),
        );
    }
    let conflicts: Vec<String> = conflicts_for(&app.keymap, cap.profile, cap.entry, &seq)
        .iter()
        .map(|c| c.describe())
        .collect();
    if !conflicts.is_empty() {
        return notice(
            app,
            Notice::error(format!(
                "✗ `{text}` conflicts with {} — not saved",
                conflicts.join(", ")
            )),
        );
    }
    let list = match cap.mode {
        CaptureMode::Replace => vec![text.clone()],
        CaptureMode::Add => current.into_iter().chain([text.clone()]).collect(),
    };
    write(app, cap.entry, cap.profile, list);
}

fn remove_binding(app: &mut App) {
    let Some((idx, profile)) = target(app) else {
        return;
    };
    let mut list = bindings(app, idx, profile).unwrap_or_default();
    match list.pop() {
        Some(_) => write(app, idx, profile, list),
        None => notice(app, Notice::error("Nothing to remove")),
    }
}

fn reset_binding(app: &mut App) {
    let Some((idx, profile)) = target(app) else {
        return;
    };
    write(app, idx, profile, default_bindings(idx, profile));
}

/// Store `list` as entry `idx`'s `profile` bindings, persist, and make
/// the router use it from the next key on.
fn write(app: &mut App, idx: usize, profile: Profile, list: Vec<String>) {
    let entry = &entries()[idx];
    match entry.storage {
        Storage::EditorToggle => {
            app.config.editor.toggle_mode_key = list.first().cloned().unwrap_or_default();
        }
        Storage::Keymap => app.config.keymap.set_bindings(profile, entry.id, list),
    }
    super::settings_page::persist(app);
    app.keymap = Keymap::from_config(&app.config);
    let line = config_line(app, idx, profile);
    notice(
        app,
        Notice::ok(format!("Saved · {}", line.trim_start_matches("config: "))),
    );
}

#[cfg(test)]
#[path = "settings_keymaps_tests.rs"]
mod tests;
