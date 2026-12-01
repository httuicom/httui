//! Comment-preserving config.toml writes.
//!
//! The canonical rendering of a [`Config`] is merged into the file the
//! user already has instead of replacing it: keys and tables keep their
//! order, comments and formatting; only values that changed are
//! rewritten, missing keys are appended, and keys the config no longer
//! knows are dropped (as a full rewrite would).

use toml_edit::{DocumentMut, Item, TableLike};

use super::Config;
use crate::error::{TuiError, TuiResult};

/// Serialize `cfg` on its own — the first-run file.
pub(super) fn render_config(cfg: &Config) -> TuiResult<String> {
    toml::to_string(cfg).map_err(|e| TuiError::Config(format!("serialize config: {e}")))
}

/// `cfg` merged into `existing`. A file that does not parse is replaced
/// by the canonical rendering.
pub(super) fn render_merged(existing: &str, cfg: &Config) -> TuiResult<String> {
    let canonical = render_config(cfg)?;
    let Ok(mut doc) = existing.parse::<DocumentMut>() else {
        return Ok(canonical);
    };
    let canon = canonical
        .parse::<DocumentMut>()
        .map_err(|e| TuiError::Config(format!("reparse config: {e}")))?;
    merge(doc.as_table_mut(), canon.as_table());
    Ok(doc.to_string())
}

fn merge(user: &mut dyn TableLike, canon: &dyn TableLike) {
    let stale: Vec<String> = user
        .iter()
        .map(|(k, _)| k.to_string())
        .filter(|k| !canon.contains_key(k))
        .collect();
    for key in stale {
        user.remove(&key);
    }
    for (key, citem) in canon.iter() {
        match user.get_mut(key) {
            None => {
                user.insert(key, detached(citem));
            }
            Some(uitem) => {
                if uitem.is_table_like() && citem.is_table_like() {
                    if let (Some(ut), Some(ct)) = (uitem.as_table_like_mut(), citem.as_table_like())
                    {
                        merge(ut, ct);
                    }
                } else if !same_value(uitem, citem) {
                    replace(uitem, citem);
                }
            }
        }
    }
}

/// A copy of a canonical item without its document position, so an
/// appended table renders right after its parent.
fn detached(item: &Item) -> Item {
    let mut item = item.clone();
    unposition(&mut item);
    item
}

fn unposition(item: &mut Item) {
    if let Item::Table(t) = item {
        t.set_position(None);
        for (_, child) in t.iter_mut() {
            unposition(child);
        }
    }
}

/// Swap the value but keep the user's spacing and trailing comment.
fn replace(uitem: &mut Item, citem: &Item) {
    match (uitem.as_value_mut(), citem.as_value()) {
        (Some(uv), Some(cv)) => {
            let decor = uv.decor().clone();
            *uv = cv.clone();
            *uv.decor_mut() = decor;
        }
        _ => *uitem = detached(citem),
    }
}

/// Semantic equality, blind to formatting.
fn same_value(a: &Item, b: &Item) -> bool {
    let parse = |item: &Item| {
        let v = item.as_value()?;
        toml::from_str::<toml::Table>(&format!("v = {v}\n")).ok()
    };
    match (parse(a), parse(b)) {
        (Some(x), Some(y)) => x == y,
        _ => false,
    }
}

#[cfg(test)]
#[path = "write_tests.rs"]
mod tests;
