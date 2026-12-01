//! Settings → Keymaps view model: the visible rows (grouped, folded,
//! filtered) and the detail panel of the selected one, resolved from
//! the registry, the effective keymap and the config.

use crate::app::{App, KeymapPageState};
use crate::input::registry::conflicts::conflicts_for;
use crate::input::registry::seq::{format_seq, parse_seq};
use crate::input::registry::{builtins, entries, Category, Profile, Storage};

/// One visible row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeymapRow {
    Header {
        category: Category,
        collapsed: bool,
        count: usize,
    },
    /// Index into `entries()`.
    Entry(usize),
    /// Index into `builtins()`.
    Builtin(usize),
}

/// A binding column cell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cell {
    /// First binding (config spelling) and how many alternates follow.
    Keys(String, usize),
    Unbound,
    /// Not a command of this profile.
    NotAvailable,
}

/// What the renderer draws for one row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowView {
    pub row: KeymapRow,
    pub label: String,
    pub std: Cell,
    pub vim: Cell,
    pub changed: bool,
}

/// The detail panel under the list.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DetailView {
    pub title: String,
    pub config: String,
    pub status: String,
    pub status_error: bool,
}

/// Effective bindings of entry `idx` in `profile`, config spelling.
/// `None` when it is not a command of that profile.
pub fn bindings(app: &App, idx: usize, profile: Profile) -> Option<Vec<String>> {
    let e = &entries()[idx];
    e.defaults(profile)?;
    Some(match e.storage {
        Storage::EditorToggle => parse_seq(&app.config.editor.toggle_mode_key)
            .map(|s| vec![format_seq(&s)])
            .unwrap_or_default(),
        Storage::Keymap => app
            .keymap
            .seqs(profile, e.id)
            .into_iter()
            .map(|s| format_seq(s))
            .collect(),
    })
}

/// Built-in bindings of entry `idx` in `profile`, config spelling.
pub fn default_bindings(idx: usize, profile: Profile) -> Vec<String> {
    entries()[idx]
        .defaults(profile)
        .unwrap_or(&[])
        .iter()
        .filter_map(|k| parse_seq(k).map(|s| format_seq(&s)))
        .collect()
}

pub fn is_changed(app: &App, idx: usize) -> bool {
    Profile::BOTH
        .into_iter()
        .any(|p| bindings(app, idx, p).is_some_and(|b| b != default_bindings(idx, p)))
}

fn entry_matches(app: &App, idx: usize, q: &str) -> bool {
    let e = &entries()[idx];
    let keys = Profile::BOTH
        .into_iter()
        .flat_map(|p| bindings(app, idx, p).unwrap_or_default());
    [e.label, e.id, e.desc]
        .into_iter()
        .map(str::to_string)
        .chain(keys)
        .any(|s| s.to_lowercase().contains(q))
}

fn builtin_matches(idx: usize, q: &str) -> bool {
    let b = &builtins()[idx];
    [b.label, b.desc]
        .into_iter()
        .chain(b.std.iter().copied())
        .chain(b.vim.iter().copied())
        .any(|s| s.to_lowercase().contains(q))
}

/// The rows the list shows: a header per category with matches, then
/// its entries and built-in keys unless the category is folded. A search
/// ignores folding so every match is visible.
pub fn keymap_rows(app: &App, page: &KeymapPageState) -> Vec<KeymapRow> {
    let q = page.search.trim().to_lowercase();
    let mut rows = Vec::new();
    for category in Category::ALL {
        let mut items: Vec<KeymapRow> = entries()
            .iter()
            .enumerate()
            .filter(|(i, e)| e.category == category && entry_matches(app, *i, &q))
            .map(|(i, _)| KeymapRow::Entry(i))
            .collect();
        items.extend(
            builtins()
                .iter()
                .enumerate()
                .filter(|(i, b)| b.category == category && builtin_matches(*i, &q))
                .map(|(i, _)| KeymapRow::Builtin(i)),
        );
        if items.is_empty() {
            continue;
        }
        let collapsed = q.is_empty() && page.collapsed.contains(&category);
        rows.push(KeymapRow::Header {
            category,
            collapsed,
            count: items.len(),
        });
        if !collapsed {
            rows.extend(items);
        }
    }
    rows
}

fn cell(list: Option<Vec<String>>) -> Cell {
    match list {
        None => Cell::NotAvailable,
        Some(l) if l.is_empty() => Cell::Unbound,
        Some(l) => Cell::Keys(l[0].clone(), l.len() - 1),
    }
}

fn builtin_cell(keys: &[&str]) -> Cell {
    match keys.split_first() {
        None => Cell::NotAvailable,
        Some((first, rest)) => Cell::Keys((*first).to_string(), rest.len()),
    }
}

pub fn row_view(app: &App, row: KeymapRow) -> RowView {
    match row {
        KeymapRow::Header { category, .. } => RowView {
            row,
            label: category.label().to_string(),
            std: Cell::Unbound,
            vim: Cell::Unbound,
            changed: false,
        },
        KeymapRow::Entry(i) => RowView {
            row,
            label: entries()[i].label.to_string(),
            std: cell(bindings(app, i, Profile::Standard)),
            vim: cell(bindings(app, i, Profile::Vim)),
            changed: is_changed(app, i),
        },
        KeymapRow::Builtin(i) => {
            let b = &builtins()[i];
            RowView {
                row,
                label: b.label.to_string(),
                std: builtin_cell(b.std),
                vim: builtin_cell(b.vim),
                changed: false,
            }
        }
    }
}

/// `"g s"` or `["r", "alt+r"]`, as config.toml would hold it.
pub fn toml_value(list: &[String]) -> String {
    match list {
        [one] => format!("{one:?}"),
        [] => "\"\"".into(),
        many => format!(
            "[{}]",
            many.iter()
                .map(|s| format!("{s:?}"))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

/// The config.toml line that holds entry `idx`'s `profile` bindings.
pub fn config_line(app: &App, idx: usize, profile: Profile) -> String {
    let e = &entries()[idx];
    let Some(list) = bindings(app, idx, profile) else {
        return format!("not a {} command", profile.label());
    };
    let key = match (e.storage, profile) {
        (Storage::EditorToggle, _) => "editor.toggle_mode_key".to_string(),
        (Storage::Keymap, Profile::Standard) => format!("keymap.{}", e.id),
        (Storage::Keymap, Profile::Vim) => format!("keymap.vim.{}", e.id),
    };
    format!("config: {key} = {}", toml_value(&list))
}

fn entry_status(app: &App, idx: usize, profile: Profile) -> (String, bool) {
    let e = &entries()[idx];
    let Some(list) = bindings(app, idx, profile) else {
        return (format!("Not available in {}", profile.label()), false);
    };
    let defaults = default_bindings(idx, profile);
    let changed = if list == defaults {
        "default".to_string()
    } else {
        format!("● changed (default: {})", display_list(&defaults))
    };
    let conflicts: Vec<String> = list
        .iter()
        .filter_map(|s| parse_seq(s))
        .flat_map(|s| conflicts_for(&app.keymap, profile, idx, &s))
        .map(|c| c.describe())
        .collect();
    let conflict = if conflicts.is_empty() {
        "no conflicts".to_string()
    } else {
        format!("conflicts with {}", conflicts.join(", "))
    };
    let ctx = e.ctx.labels().join(", ");
    (
        format!("{changed} · {conflict} · in: {ctx}"),
        !conflicts.is_empty(),
    )
}

fn display_list(list: &[String]) -> String {
    if list.is_empty() {
        "unbound".into()
    } else {
        list.join(", ")
    }
}

/// The detail panel for the row under the cursor.
pub fn detail(app: &App, page: &KeymapPageState, row: Option<KeymapRow>) -> DetailView {
    let mut view = match row {
        None => DetailView {
            title: "No action matches the search".into(),
            ..DetailView::default()
        },
        Some(KeymapRow::Header {
            category, count, ..
        }) => DetailView {
            title: format!("{} — {count} rows", category.label()),
            config: String::new(),
            status: "Enter or Space folds the group".into(),
            status_error: false,
        },
        Some(KeymapRow::Builtin(i)) => {
            let b = &builtins()[i];
            DetailView {
                title: format!("{}: {}", b.label, b.desc),
                config: format!("read-only: {}", b.why),
                status: String::new(),
                status_error: false,
            }
        }
        Some(KeymapRow::Entry(i)) => {
            let e = &entries()[i];
            let (status, status_error) = entry_status(app, i, page.column);
            DetailView {
                title: format!("{}: {}", e.label, e.desc),
                config: config_line(app, i, page.column),
                status,
                status_error,
            }
        }
    };
    if let Some(cap) = page.capture.as_ref() {
        let typed = format_seq(&cap.keys);
        view.status = match cap.profile {
            Profile::Standard => "Press the new chord for Standard — Esc cancels".into(),
            Profile::Vim => format!("Type the Vim keys, Enter to finish — Esc cancels: {typed}_"),
        };
        view.status_error = false;
    } else if let Some(n) = page.notice.as_ref() {
        view.status = n.text.clone();
        view.status_error = n.error;
    }
    view
}

/// Everything the Keymaps section draws.
pub fn keymaps_view(app: &App, page: &KeymapPageState) -> crate::ui::settings_keymaps::KeymapsView {
    let rows = keymap_rows(app, page);
    let cursor = page.cursor.min(rows.len().saturating_sub(1));
    crate::ui::settings_keymaps::KeymapsView {
        rows: rows.iter().map(|r| row_view(app, *r)).collect(),
        cursor,
        column: page.column,
        detail: detail(app, page, rows.get(cursor).copied()),
        search: page.search.clone(),
        searching: page.searching,
        capturing: page.capture.as_ref().map(|c| c.profile),
    }
}

#[cfg(test)]
#[path = "settings_keymaps_view_tests.rs"]
mod tests;
