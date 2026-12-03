//! `[keymap]` / `[keymap.vim]` — per-action binding overrides.
//!
//! `[keymap]` holds the Standard profile's bindings and `[keymap.vim]`
//! the Vim profile's, both keyed by registry id
//! (`crate::input::registry`). A value is one binding string or an
//! array of alternates; a vim binding may be a space-separated sequence
//! (`"g s"`). `""` / `[]` leaves the action unbound.
//!
//! Every known id missing from the file is filled with its default, so
//! the rewritten config.toml lists every binding. Values that are not a
//! string or an array of strings are remembered in `invalid` (the
//! runtime keymap reports them) instead of failing the whole load.

use std::collections::BTreeMap;

use serde::de::Deserializer;
use serde::ser::{SerializeMap, Serializer};
use serde::{Deserialize, Serialize};

use crate::input::registry::{self, Profile, Storage};

/// One configured value: a single binding or alternates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Binding {
    One(String),
    Many(Vec<String>),
}

impl Binding {
    /// The bindings, with `""` meaning none.
    pub fn list(&self) -> Vec<String> {
        match self {
            Binding::One(s) if s.trim().is_empty() => Vec::new(),
            Binding::One(s) => vec![s.clone()],
            Binding::Many(v) => v.iter().filter(|s| !s.trim().is_empty()).cloned().collect(),
        }
    }

    pub fn from_list(list: Vec<String>) -> Binding {
        match list.len() {
            0 => Binding::One(String::new()),
            1 => Binding::One(list.into_iter().next().unwrap_or_default()),
            _ => Binding::Many(list),
        }
    }

    fn defaults(keys: &[&str]) -> Binding {
        Binding::from_list(keys.iter().map(|s| (*s).to_string()).collect())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeymapConfig {
    std: BTreeMap<String, Binding>,
    vim: BTreeMap<String, Binding>,
    invalid: Vec<String>,
}

impl KeymapConfig {
    /// No configured value at all — every action resolves to its default.
    pub fn empty() -> Self {
        Self {
            std: BTreeMap::new(),
            vim: BTreeMap::new(),
            invalid: Vec::new(),
        }
    }

    fn map(&self, profile: Profile) -> &BTreeMap<String, Binding> {
        match profile {
            Profile::Standard => &self.std,
            Profile::Vim => &self.vim,
        }
    }

    fn map_mut(&mut self, profile: Profile) -> &mut BTreeMap<String, Binding> {
        match profile {
            Profile::Standard => &mut self.std,
            Profile::Vim => &mut self.vim,
        }
    }

    /// The first configured Standard binding of `id`, if any is set.
    pub fn chord_for(&self, id: &str) -> Option<&str> {
        match self.std.get(id)? {
            Binding::One(s) => Some(s.as_str()),
            Binding::Many(v) => v.first().map(String::as_str),
        }
    }

    /// Set a single Standard binding.
    pub fn set(&mut self, id: &str, chord: String) {
        self.std.insert(id.to_string(), Binding::One(chord));
    }

    /// Move `from`'s values, in both profiles, onto `to` (replacing
    /// what `to` had) — a renamed action keeps the user's keys.
    pub fn rename(&mut self, from: &str, to: &str) {
        for profile in Profile::BOTH {
            if let Some(b) = self.map_mut(profile).remove(from) {
                self.map_mut(profile).insert(to.to_string(), b);
            }
        }
    }

    /// Drop the Standard value so `id` falls back to its default.
    #[cfg(test)]
    pub fn remove(&mut self, id: &str) {
        self.std.remove(id);
    }

    /// The configured bindings of `id` in `profile`; `None` = unset.
    pub fn bindings(&self, profile: Profile, id: &str) -> Option<Vec<String>> {
        self.map(profile).get(id).map(Binding::list)
    }

    pub fn set_bindings(&mut self, profile: Profile, id: &str, list: Vec<String>) {
        self.map_mut(profile)
            .insert(id.to_string(), Binding::from_list(list));
    }

    /// Every configured id of `profile`.
    pub fn ids(&self, profile: Profile) -> impl Iterator<Item = &String> {
        self.map(profile).keys()
    }

    /// `section.id` of values that were neither a string nor an array
    /// of strings.
    pub fn invalid(&self) -> &[String] {
        &self.invalid
    }

    /// Fill every known id that has no value with its default.
    pub fn backfill(&mut self) {
        for entry in registry::entries() {
            if entry.storage != Storage::Keymap {
                continue;
            }
            for profile in Profile::BOTH {
                if let Some(keys) = entry.defaults(profile) {
                    self.map_mut(profile)
                        .entry(entry.id.to_string())
                        .or_insert_with(|| Binding::defaults(keys));
                }
            }
        }
    }
}

impl Default for KeymapConfig {
    fn default() -> Self {
        let mut cfg = Self::empty();
        cfg.backfill();
        cfg
    }
}

fn binding_from(value: toml::Value) -> Option<Binding> {
    match value {
        toml::Value::String(s) => Some(Binding::One(s)),
        toml::Value::Array(items) => items
            .into_iter()
            .map(|v| match v {
                toml::Value::String(s) => Some(s),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()
            .map(Binding::Many),
        _ => None,
    }
}

impl<'de> Deserialize<'de> for KeymapConfig {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let raw = BTreeMap::<String, toml::Value>::deserialize(d)?;
        let mut cfg = Self::empty();
        for (key, value) in raw {
            match (key.as_str(), value) {
                ("vim", toml::Value::Table(table)) => {
                    for (id, v) in table {
                        match binding_from(v) {
                            Some(b) => {
                                cfg.vim.insert(id, b);
                            }
                            None => cfg.invalid.push(format!("keymap.vim.{id}")),
                        }
                    }
                }
                (_, v) => match binding_from(v) {
                    Some(b) => {
                        cfg.std.insert(key, b);
                    }
                    None => cfg.invalid.push(format!("keymap.{key}")),
                },
            }
        }
        cfg.backfill();
        Ok(cfg)
    }
}

/// Serializes one value as a string or an array.
struct Value<'a>(&'a Binding);

impl Serialize for Value<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self.0 {
            Binding::One(v) => s.serialize_str(v),
            Binding::Many(v) => v.serialize(s),
        }
    }
}

/// One profile's table, in registry order with unknown ids last.
struct Section<'a>(&'a BTreeMap<String, Binding>);

impl Serialize for Section<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut map = s.serialize_map(Some(self.0.len()))?;
        for (id, b) in ordered(self.0) {
            map.serialize_entry(id, &Value(b))?;
        }
        map.end()
    }
}

fn ordered(map: &BTreeMap<String, Binding>) -> Vec<(&String, &Binding)> {
    let rank = |id: &str| registry::index_of(id).unwrap_or(usize::MAX);
    let mut out: Vec<(&String, &Binding)> = map.iter().collect();
    out.sort_by_key(|(id, _)| rank(id));
    out
}

impl Serialize for KeymapConfig {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut map = s.serialize_map(Some(self.std.len() + 1))?;
        for (id, b) in ordered(&self.std) {
            map.serialize_entry(id, &Value(b))?;
        }
        map.serialize_entry("vim", &Section(&self.vim))?;
        map.end()
    }
}

#[cfg(test)]
#[path = "keymap_tests.rs"]
mod tests;
