//! Bindings as on-screen hints show them, for the active profile with
//! the user's remaps applied.

use super::seq::{display_seq, parse_seq};
use super::{Builtin, Profile};
use crate::app::App;

/// The first binding of `id` in the active profile (`Alt-R`, `gs`);
/// empty when it is unbound there.
pub fn key(app: &App, id: &str) -> String {
    keys(app, id).into_iter().next().unwrap_or_default()
}

/// The first of `ids` that has a binding — e.g. block settings, else
/// the contextual settings chord.
pub fn first_key(app: &App, ids: &[&str]) -> String {
    ids.iter()
        .map(|id| key(app, id))
        .find(|k| !k.is_empty())
        .unwrap_or_default()
}

/// Every binding of `id` in the active profile that this terminal can
/// deliver: Cmd chords are left out when it can't report them.
pub fn keys(app: &App, id: &str) -> Vec<String> {
    let profile = Profile::from(app.config.editor.mode);
    app.keymap
        .seqs(profile, id)
        .into_iter()
        .filter(|s| app.cmd_keys || !s.iter().any(|k| k.cmd))
        .map(|s| display_seq(s))
        .collect()
}

/// The first key of the built-in `b` in the active profile, displayed
/// like the remappable ones (`Ctrl-C`, `Esc`).
pub fn builtin_key(app: &App, b: &Builtin) -> String {
    let keys = match Profile::from(app.config.editor.mode) {
        Profile::Standard => b.std,
        Profile::Vim => b.vim,
    };
    keys.first()
        .and_then(|k| parse_seq(k))
        .map(|s| display_seq(&s))
        .unwrap_or_default()
}
