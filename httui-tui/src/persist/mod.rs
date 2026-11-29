//! Session persistence: reopen a vault with the same view, tabs, pane
//! splits, documents, cursors and BLOCKS selections it was left with.
//!
//! Written to `tui-session.toml` beside `user.toml` on exit, on vault
//! switch, and periodically while running (so a killed terminal still
//! restores). Restore is best-effort — see [`restore`].

mod capture;
mod restore;
pub mod schema;

use std::path::{Path, PathBuf};

pub use capture::capture;
pub(crate) use capture::cursor_snapshot;
pub(crate) use restore::clamp_cursor;
pub use restore::restore;
use schema::{SessionFile, VaultSession};

use crate::app::App;

pub(crate) const VIEW_DOC: &str = "doc";
pub(crate) const VIEW_BLOCKS: &str = "blocks";
pub(crate) const SPLIT_VERTICAL: &str = "vertical";
pub(crate) const SPLIT_HORIZONTAL: &str = "horizontal";

const SESSION_FILE: &str = "tui-session.toml";
/// Ticks between periodic saves (the event loop ticks every 250ms).
const SAVE_EVERY_TICKS: u32 = 8;

/// Runtime bookkeeping for the periodic save.
#[derive(Default)]
pub struct PersistState {
    /// Last snapshot written, to skip identical rewrites.
    last_written: Option<VaultSession>,
    ticks: u32,
    /// Layout captured right before the last tab closed. `:q` quits by
    /// closing everything, so the exit-time capture would be empty.
    before_last_close: Option<VaultSession>,
}

fn session_path(app: &App) -> PathBuf {
    app.user_config_path.with_file_name(SESSION_FILE)
}

fn canonical_key(vault: &Path) -> Option<String> {
    Some(vault.canonicalize().ok()?.to_string_lossy().into_owned())
}

pub fn load(app: &App) -> Option<VaultSession> {
    let key = canonical_key(&app.vault_path)?;
    let mut file: SessionFile =
        httui_core::vault_config::atomic::read_toml(&session_path(app)).ok()?;
    file.vaults.remove(&key)
}

fn write(app: &App, vault: &Path, snap: &VaultSession) {
    let Some(key) = canonical_key(vault) else {
        return;
    };
    let path = session_path(app);
    // A missing or unreadable file starts fresh rather than blocking
    // the save forever.
    let mut file: SessionFile =
        httui_core::vault_config::atomic::read_toml(&path).unwrap_or_default();
    file.vaults.insert(key, snap.clone());
    if let Err(e) = httui_core::vault_config::atomic::write_toml(&path, &file) {
        tracing::warn!(?e, path = %path.display(), "failed to write tui session");
    }
}

/// Persist the current layout for `vault` (the active one unless the
/// caller is mid vault-switch). An empty tab bar is never written over
/// a real layout.
pub fn save(app: &mut App, vault: &Path) {
    let snap = if app.tabs.is_empty() {
        match app.persist.before_last_close.take() {
            Some(s) => s,
            None => return,
        }
    } else {
        capture(app)
    };
    write(app, vault, &snap);
    app.persist.last_written = Some(snap);
}

/// Periodic save from the event loop's tick; writes only on change.
pub fn on_tick(app: &mut App) {
    app.persist.ticks += 1;
    if app.persist.ticks < SAVE_EVERY_TICKS {
        return;
    }
    app.persist.ticks = 0;
    if app.tabs.is_empty() {
        return;
    }
    let snap = capture(app);
    if app.persist.last_written.as_ref() == Some(&snap) {
        return;
    }
    let vault = app.vault_path.clone();
    write(app, &vault, &snap);
    app.persist.last_written = Some(snap);
}

/// Call right before closing the last remaining tab.
pub fn remember_before_last_close(app: &mut App) {
    if app.tabs.len() == 1 {
        app.persist.before_last_close = Some(capture(app));
    }
}

#[cfg(test)]
mod tests;
