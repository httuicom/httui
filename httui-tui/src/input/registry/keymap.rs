//! The resolved keymap: every entry's effective bindings per profile,
//! built from `[keymap]` / `[keymap.vim]` over the registry defaults,
//! plus the lookup the input router runs on each key.

use crossterm::event::KeyEvent;

use super::seq::{parse_seq, Seq};
use super::{entries, Ctx, Entry, Profile, Storage};
use crate::config::KeymapConfig;
use crate::input::action::Action;

/// One effective binding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bound {
    /// Index into [`entries`].
    pub entry: usize,
    pub seq: Seq,
}

#[derive(Debug, Clone)]
pub struct Keymap {
    std: Vec<Bound>,
    vim: Vec<Bound>,
    /// Problems found in the config, reported once at startup.
    pub warnings: Vec<String>,
}

/// One stage of a lookup, most specific first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    Ctx(Ctx),
    /// Command-key bindings of `global` entries, inside the file tree.
    TreeGlobal,
}

/// What the router knows about where a key lands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Situation {
    pub layers: Vec<Layer>,
    /// How many leading layers are BLOCKS contexts.
    pub blocks_layers: usize,
    /// The user is typing: only bindings that start with a command key.
    pub typing: bool,
    /// Editor-context entries must be `global` (vim outside normal mode).
    pub global_only: bool,
    /// Vim insert mode (or Standard, which always inserts).
    pub insert: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    Exact(Action),
    Prefix,
}

impl Keymap {
    /// The keymap of a whole config: `[keymap]` / `[keymap.vim]` plus the
    /// profile toggle chord (`editor.toggle_mode_key`).
    pub fn from_config(cfg: &crate::config::Config) -> Self {
        let mut km = Self::resolve(&cfg.keymap);
        let toggle = super::index_of("toggle_editor_mode");
        if let (Some(entry), Some(seq)) = (toggle, parse_seq(&cfg.editor.toggle_mode_key)) {
            for list in [&mut km.std, &mut km.vim] {
                list.push(Bound {
                    entry,
                    seq: seq.clone(),
                });
            }
        }
        for profile in Profile::BOTH {
            let found = super::conflicts::conflict_warnings(&km, profile);
            km.warnings.extend(found);
        }
        km
    }

    /// Every entry on its defaults.
    #[cfg(test)]
    pub fn defaults() -> Self {
        Self::resolve(&KeymapConfig::empty())
    }

    pub fn resolve(cfg: &KeymapConfig) -> Self {
        let mut warnings: Vec<String> = cfg
            .invalid()
            .iter()
            .map(|k| format!("{k}: expected a string or an array of strings"))
            .collect();
        let mut per_profile = |profile: Profile| -> Vec<Bound> {
            let mut out = Vec::new();
            for (idx, entry) in entries().iter().enumerate() {
                if entry.storage != Storage::Keymap {
                    continue;
                }
                let Some(defaults) = entry.defaults(profile) else {
                    continue;
                };
                let configured = cfg.bindings(profile, entry.id);
                let seqs = match configured.as_deref().map(parse_all) {
                    None => parse_all_defaults(defaults),
                    Some(Ok(seqs)) => seqs,
                    Some(Err(bad)) => {
                        warnings.push(format!(
                            "{}{} = \"{bad}\" is not a valid binding — using the default",
                            section(profile),
                            entry.id
                        ));
                        parse_all_defaults(defaults)
                    }
                };
                out.extend(seqs.into_iter().map(|seq| Bound { entry: idx, seq }));
            }
            for id in cfg.ids(profile) {
                let known = super::find(id)
                    .is_some_and(|e| e.available(profile) && e.storage == Storage::Keymap);
                if !known {
                    warnings.push(format!("{}{id}: unknown action", section(profile)));
                }
            }
            out
        };
        let std = per_profile(Profile::Standard);
        let vim = per_profile(Profile::Vim);
        Self { std, vim, warnings }
    }

    /// One status-bar line for the config problems, `None` when clean.
    pub fn warning_summary(&self) -> Option<String> {
        let first = self.warnings.first()?;
        Some(match self.warnings.len() {
            1 => format!("config: {first}"),
            n => format!("config: {first} (+{} more)", n - 1),
        })
    }

    pub fn bound(&self, profile: Profile) -> &[Bound] {
        match profile {
            Profile::Standard => &self.std,
            Profile::Vim => &self.vim,
        }
    }

    /// The effective bindings of `id` in `profile`, in config order.
    pub fn seqs(&self, profile: Profile, id: &str) -> Vec<&Seq> {
        let Some(idx) = super::index_of(id) else {
            return Vec::new();
        };
        self.bound(profile)
            .iter()
            .filter(|b| b.entry == idx)
            .map(|b| &b.seq)
            .collect()
    }

    /// `true` when `key` alone is a binding of `id` in `profile`.
    pub fn is_bound(&self, profile: Profile, id: &str, key: KeyEvent) -> bool {
        self.seqs(profile, id)
            .iter()
            .any(|s| s.len() == 1 && s[0].matches(key))
    }

    /// Match `keys` (the pending prefix plus the new key) against the
    /// bindings live in `sit`. The first layer with any match decides;
    /// within it an exact match beats a longer binding it prefixes.
    /// Returns the deciding layer's index.
    pub fn lookup(
        &self,
        profile: Profile,
        sit: &Situation,
        keys: &[KeyEvent],
    ) -> Option<(usize, Hit)> {
        for (li, layer) in sit.layers.iter().enumerate() {
            let mut prefix = false;
            for b in self.bound(profile) {
                let entry = &entries()[b.entry];
                if !admits(entry, b, *layer, sit) || b.seq.len() < keys.len() {
                    continue;
                }
                if !keys.iter().zip(&b.seq).all(|(k, s)| s.matches(*k)) {
                    continue;
                }
                if b.seq.len() == keys.len() {
                    return Some((li, Hit::Exact(entry.action)));
                }
                prefix = true;
            }
            if prefix {
                return Some((li, Hit::Prefix));
            }
        }
        None
    }
}

/// Whether binding `b` of `entry` is live in `layer` of `sit`.
fn admits(entry: &Entry, b: &Bound, layer: Layer, sit: &Situation) -> bool {
    if sit.typing && !b.seq[0].is_command() {
        return false;
    }
    if entry.insert_only && !sit.insert {
        return false;
    }
    match layer {
        Layer::TreeGlobal => entry.global && b.seq[0].is_command(),
        Layer::Ctx(ctx) => {
            if !entry.ctx.intersects(ctx) {
                return false;
            }
            let editor = ctx == Ctx::EDITOR;
            !editor || !sit.global_only || entry.global || entry.insert_only
        }
    }
}

fn section(profile: Profile) -> &'static str {
    match profile {
        Profile::Standard => "keymap.",
        Profile::Vim => "keymap.vim.",
    }
}

fn parse_all(list: &[String]) -> Result<Vec<Seq>, String> {
    list.iter()
        .map(|s| parse_seq(s).ok_or_else(|| s.clone()))
        .collect()
}

fn parse_all_defaults(keys: &[&str]) -> Vec<Seq> {
    keys.iter().filter_map(|k| parse_seq(k)).collect()
}

#[cfg(test)]
#[path = "keymap_tests.rs"]
mod tests;
