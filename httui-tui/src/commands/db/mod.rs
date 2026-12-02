//! DB block domain commands and helpers.
//!
//! Pulled out of `vim::dispatch` so the vim layer stops growing
//! database-specific logic. Today this module owns:
//! - SQL query classification helpers (`is_writing_query`,
//!   `is_unscoped_destructive`)
//! - Cache key derivation (`compute_db_cache_hash`) and async save
//! - Connection slug → UUID resolver (`resolve_connection_id_sync`)
//! - Ref / bind resolution (`resolve_block_refs` and friends)
//! - Env vars + connection lookup (`load_active_env_vars`,
//!   `resolve_connection_id`)
//! - Executor params builder + response summary
//!   (`build_db_executor_params`, `summarize_db_response`)
//! - The full block-execution flow (`apply_run_block`,
//!   `run_db_block_inner`, `spawn_db_query`,
//!   `handle_db_block_result`, `cancel_running_query`,
//!   `load_more_db_block`)
//! - The EXPLAIN entry point (`run_explain`, bound to `<C-x>`)

use crate::app::{App, StatusKind};
use crate::buffer::{Cursor, Segment};
use crate::commands::xref::RefScope;

mod alias_rename;
mod export_all;
mod export_picker;
mod history;
mod result;
mod run;
mod settings_modal;
mod sql;
pub(crate) use alias_rename::{rename_refs_on_disk, RefsRenamed};
pub(crate) use export_all::PendingDbExport;
pub use export_picker::*;
pub use history::*;
pub use result::*;
pub use run::*;
pub use settings_modal::*;
pub use sql::*;

/// Resolve a fence's `connection=` value (UUID or slug) to the
/// canonical UUID using the in-memory `connection_names` map. The
/// async `resolve_connection_id` (used by the executor) hits the
/// SQLite pool and we can't await on every keystroke; the names map
/// is loaded at startup and refreshed after CRUD, so a sync scan
/// is enough for popup-time lookups.
///
/// Returns the input verbatim when neither a key nor a value
/// matches — that way an unknown id still flows through and
/// `schema_cache.get(...)` simply yields `None`.
pub fn resolve_connection_id_sync(
    raw: &str,
    names: &std::collections::HashMap<String, String>,
) -> String {
    if names.contains_key(raw) {
        return raw.to_string();
    }
    for (id, name) in names {
        if name.eq_ignore_ascii_case(raw) {
            return id.clone();
        }
    }
    raw.to_string()
}

/// `<C-x>` — wrap the focused DB block's query in the dialect's
/// EXPLAIN keyword and run it. The block's own query text stays
/// untouched (override flows only to the executor); the explain
/// output lands in the block's `cached_result` like any other run.
pub fn run_explain(app: &mut App) {
    let Some(doc) = app.document() else { return };
    let segment_idx = match doc.cursor() {
        Cursor::InBlock { segment_idx, .. } => segment_idx,
        Cursor::InBlockResult { segment_idx, .. } => segment_idx,
        _ => {
            app.set_status(StatusKind::Info, "place the cursor on a DB block first");
            return;
        }
    };
    let block = match doc.segments().get(segment_idx) {
        Some(Segment::Block(b)) => b.clone(),
        _ => return,
    };
    if !block.is_db() {
        app.set_status(StatusKind::Info, "not a DB block");
        return;
    }
    let raw = block
        .params
        .get("query")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let dialect = crate::sql_completion::Dialect::from_block(&block);
    let wrapped = crate::sql_completion::explain_wrap(raw, dialect);
    run_db_block_inner(
        app,
        segment_idx,
        /* force_unscoped = */ true,
        Some(wrapped),
        /* as_explain = */ true,
    );
}

// ───────────── ref / bind resolution ─────────────

/// Replace `{{alias.response.path...}}` placeholders in `query` with
/// SQL bind placeholders (`?`) and collect each resolved value into a
/// parallel array. Mirrors `resolveRefsToBindParams` on the desktop
/// (`src/components/blocks/db/fenced/DbFencedPanel.tsx:340-360`):
/// values **never** become part of the SQL string — sqlx binds them
/// at the driver layer, so a malicious upstream value like
/// `'7; DROP TABLE x'` lands as a single literal string parameter,
/// not as injected SQL.
///
/// The function is pure: callers gather the scope (segments, variables,
/// other notes' blocks) in. That keeps tests free of `App` plumbing and
/// matches how the run paths split the read-only pre-flight from the
/// spawn (mutates `app`).
pub(crate) fn resolve_block_refs(
    scope: &RefScope<'_>,
    query: &str,
) -> Result<(String, Vec<serde_json::Value>), String> {
    let mut out = String::with_capacity(query.len());
    let mut binds: Vec<serde_json::Value> = Vec::new();
    let bytes = query.as_bytes();
    let mut i = 0usize;
    // Text between placeholders is copied as `&str` slices (`{` is
    // ASCII, so every split lands on a char boundary) — copying byte
    // by byte as `char` mangled any non-ASCII SQL (`'São Paulo'`).
    let mut verbatim_from = 0usize;
    while i < bytes.len() {
        // `{{` opens a placeholder; an unclosed one stays verbatim.
        if i + 1 < bytes.len() && bytes[i] == b'{' && bytes[i + 1] == b'{' {
            let Some(close) = find_close_marker(&bytes[i + 2..]).map(|rel| i + 2 + rel) else {
                i += 1;
                continue;
            };
            out.push_str(&query[verbatim_from..i]);
            let inner = query[i + 2..close].trim();
            let value = resolve_one_ref(scope, inner)?;
            out.push('?');
            binds.push(value);
            i = close + 2;
            verbatim_from = i;
        } else {
            i += 1;
        }
    }
    out.push_str(&query[verbatim_from..]);
    Ok((out, binds))
}

/// Locate the `}}` closing brace inside a placeholder body. Returns
/// `None` if the placeholder is never closed (the caller falls back
/// to copying the input).
fn find_close_marker(b: &[u8]) -> Option<usize> {
    let mut i = 0usize;
    while i + 1 < b.len() {
        if b[i] == b'}' && b[i + 1] == b'}' {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// Head of the positional ref `{{$prev.path}}`.
pub(crate) const PREV_ALIAS: &str = "$prev";

/// The block `{{$prev…}}` names from `current`: the closest block above
/// that can run and has an alias, as the language server picks it.
pub(crate) fn prev_block_index(
    segments: &[crate::buffer::Segment],
    current: usize,
) -> Option<usize> {
    segments
        .iter()
        .take(current)
        .enumerate()
        .rev()
        .find_map(|(i, s)| match s {
            crate::buffer::Segment::Block(b)
                if b.alias.is_some() && (b.is_http() || b.is_db() || b.is_shell()) =>
            {
                Some(i)
            }
            _ => None,
        })
}

pub(crate) fn resolve_one_ref(
    scope: &RefScope<'_>,
    inner: &str,
) -> Result<serde_json::Value, String> {
    if let Some(cross) = crate::commands::xref::parse(inner) {
        return crate::commands::xref::resolve(scope, &cross?);
    }
    let (segments, current_segment) = (scope.segments, scope.current);
    let parts: Vec<&str> = inner.split('.').map(str::trim).collect();
    let head = parts.first().copied().unwrap_or("").trim();
    if head.is_empty() {
        return Err("empty reference".into());
    }
    if head == PREV_ALIAS {
        let block = prev_block_index(segments, current_segment)
            .and_then(|i| match segments.get(i) {
                Some(crate::buffer::Segment::Block(b)) => Some(b),
                _ => None,
            })
            .ok_or("`{{$prev}}` needs an aliased block above this one")?;
        let alias = block.alias.as_deref().unwrap_or_default();
        let cached = block
            .cached_result
            .as_ref()
            .ok_or_else(|| format!("previous block `{alias}` hasn't run yet — execute it first"))?;
        return resolve_in_result(block, cached, &parts[1..], head);
    }
    // Block refs are dotted (`alias.field…`); when missing, fall back
    // to env vars only for single-segment keys (`{{TOKEN}}`). This
    // mirrors the desktop precedence: blocks win over env collisions.
    let block_match = segments
        .iter()
        .take(current_segment)
        .filter_map(|s| match s {
            crate::buffer::Segment::Block(b) => Some(b),
            _ => None,
        })
        .find(|b| b.alias.as_deref() == Some(head));
    if let Some(block) = block_match {
        let cached = block
            .cached_result
            .as_ref()
            .ok_or_else(|| format!("block `{head}` hasn't run yet — execute it first"))?;
        return resolve_named(block, cached, head, &parts[1..]);
    }
    // No matching block. A dotted reference can only be a block, so
    // fail loudly. Single-segment refs try env vars next.
    if parts.len() > 1 {
        return Err(format!("block `{head}` not found above this one"));
    }
    if let Some(v) = scope.env_vars.get(head) {
        // Env values bind as plain strings — same shape every other
        // value gets, so the driver decides numeric coercion.
        return Ok(serde_json::Value::String(v.clone()));
    }
    Err(format!("`{head}` {NOT_ALIAS_OR_ENV}"))
}

/// Walk `nav` from an aliased block's result, written `{{head.nav…}}`.
/// HTTP and DB results sit under `response` in the envelope the desktop
/// and the language server resolve against; shell results are read
/// directly (`{{sh.stdout}}`).
pub(crate) fn resolve_named(
    block: &crate::buffer::block::BlockNode,
    cached: &serde_json::Value,
    head: &str,
    nav: &[&str],
) -> Result<serde_json::Value, String> {
    if block.is_shell() || nav.is_empty() {
        return resolve_in_result(block, cached, nav, head);
    }
    match nav.split_first() {
        Some((&"response", rest)) => resolve_in_result(block, cached, rest, head),
        _ => Err(format!(
            "`{{{{{head}.{0}}}}}` needs `response`: use `{{{{{head}.response.{0}}}}}`",
            nav.join(".")
        )),
    }
}

/// Tail of the error for a single-segment ref that is neither an alias
/// above nor a variable of the active environment; run paths match on
/// it to add the no-active-environment hint.
pub(crate) const NOT_ALIAS_OR_ENV: &str = "is not a block alias above or an env var";

/// Walk `nav` from a block's result itself: what `response` names in a
/// named ref, and where `$prev` starts. A DB result goes through the
/// multi-result view; a shell result skips a leading `response` it has
/// no field for, as the language server does.
fn resolve_in_result(
    block: &crate::buffer::block::BlockNode,
    cached: &serde_json::Value,
    nav: &[&str],
    head: &str,
) -> Result<serde_json::Value, String> {
    if block.is_db() && is_db_response_shape(cached) {
        return resolve_db_response_path(cached, nav);
    }
    let nav = match nav.split_first() {
        Some((&"response", rest)) if block.is_shell() && cached.get("response").is_none() => rest,
        _ => nav,
    };
    let mut value = cached;
    for part in nav {
        value = navigate_json(value, part)
            .ok_or_else(|| format!("path `{part}` not found in `{head}`"))?;
    }
    value_for_bind(value)
}

/// Quick check: does this cached value carry the shape of a serialized
/// `DbResponse` (top-level `results` array)? Used to gate the DB-only
/// ref shim so older / non-DB cached blobs keep navigating raw.
fn is_db_response_shape(v: &serde_json::Value) -> bool {
    v.get("results").map(|r| r.is_array()).unwrap_or(false)
}

/// Navigate the part of a `{{alias.response.…}}` ref that comes
/// *after* the literal `response` segment (all of a `{{$prev.…}}`
/// one). Three access patterns,
/// dispatched on the first remaining segment:
///
/// - `response.results` / `response.messages` / `response.stats` /
///   `response.plan` — passthrough to the matching `DbResponse` field.
/// - `response.<N>` — numeric shortcut for `results[N]`.
/// - `response.<col>` — legacy shim from before multi-result existed:
///   the column is read from `results[0].rows[0]`.
fn resolve_db_response_path(
    cached: &serde_json::Value,
    nav: &[&str],
) -> Result<serde_json::Value, String> {
    // `{{alias.response}}` alone — there's nothing scalar to bind.
    let Some((first, rest)) = nav.split_first() else {
        return Err("reference points to a non-scalar value".into());
    };

    // Passthrough fields — `response.results`, `response.stats`, etc.
    // We let the user navigate *through* these the long way: it's the
    // shape `{{` autocomplete will guide users toward.
    if matches!(*first, "results" | "messages" | "stats" | "plan") {
        let mut value = cached
            .get(*first)
            .ok_or_else(|| format!("response has no `{first}`"))?;
        for part in rest {
            value = navigate_json(value, part).ok_or_else(|| format!("path `{part}` not found"))?;
        }
        return value_for_bind(value);
    }

    let results = cached
        .get("results")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "response has no results array".to_string())?;

    // Numeric shortcut: `response.0.rows.0.id` ≡ `response.results.0.rows.0.id`.
    if let Ok(idx) = first.parse::<usize>() {
        let mut value = results.get(idx).ok_or_else(|| {
            format!(
                "result index {idx} out of bounds (have {} result(s))",
                results.len()
            )
        })?;
        for part in rest {
            value = navigate_json(value, part).ok_or_else(|| format!("path `{part}` not found"))?;
        }
        return value_for_bind(value);
    }

    // Legacy column shim: `response.col` → `results[0].rows[0].col`.
    // The pre-redesign refs all looked like this — keep them working
    // so existing notes don't break.
    let first_result = results
        .first()
        .ok_or_else(|| "response has no result sets".to_string())?;
    let rows = first_result
        .get("rows")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "first result has no rows (was it a mutation or error?)".to_string())?;
    let first_row = rows
        .first()
        .ok_or_else(|| "first result has no rows yet".to_string())?;
    let mut value = navigate_json(first_row, first)
        .ok_or_else(|| format!("column `{first}` not found in first row"))?;
    for part in rest {
        value = navigate_json(value, part).ok_or_else(|| format!("path `{part}` not found"))?;
    }
    value_for_bind(value)
}

fn navigate_json<'a>(v: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
    if let Ok(idx) = key.parse::<usize>() {
        if let Some(arr) = v.as_array() {
            return arr.get(idx);
        }
    }
    v.as_object()?.get(key)
}

/// Verify a reference's resolved value is bind-safe and clone it for
/// the bind array. Arrays and objects can't go through driver-side
/// parameter binding for the dialects we target, so reject them
/// loudly; the user almost always meant a scalar field anyway and a
/// silent JSON-stringify would mask the typo.
fn value_for_bind(v: &serde_json::Value) -> Result<serde_json::Value, String> {
    match v {
        serde_json::Value::Null
        | serde_json::Value::Bool(_)
        | serde_json::Value::Number(_)
        | serde_json::Value::String(_) => Ok(v.clone()),
        serde_json::Value::Array(_) | serde_json::Value::Object(_) => {
            Err("reference points to a non-scalar value".into())
        }
    }
}

// ───────────── env vars / connection lookups ─────────────

/// Load the active environment's variables into a `key → value` map.
/// Uses `list_vars_resolved` so secrets come through the keychain —
/// `list_vars` would hand back empty values for every secret, which
/// would silently turn `{{TOKEN}}` into the empty string at request
/// dispatch. Returns `None` when there's no active env, the lookup
/// fails, or the env has no vars — callers fall back to an empty map.
pub async fn load_active_env_vars(
    store: &httui_core::vault_config::EnvironmentsStore,
) -> Option<std::collections::HashMap<String, String>> {
    let env_name = store.active_env().await.ok().flatten()?;
    let vars = store.list_vars_resolved(&env_name).await.ok()?;
    Some(vars.into_iter().map(|v| (v.key, v.value)).collect())
}

/// [`load_active_env_vars`] from the dispatch thread; empty without an
/// active environment.
pub(crate) fn active_env_vars(app: &App) -> std::collections::HashMap<String, String> {
    tokio::task::block_in_place(|| {
        tokio::runtime::Handle::current().block_on(load_active_env_vars(&app.environments_store))
    })
    .unwrap_or_default()
}

/// Resolve a fence's `connection=` value to the connection key the
/// pool manager / executor expect. V3 reordering 2026-05-23: the
/// `ConnectionsStore` keys connections by name (TOML row key), so
/// "id" and "name" are the same string. A successful lookup just
/// returns the name back; the only job left is producing a clear
/// "not found" when the block references something that's not in the
/// vault's `connections.toml`.
pub async fn resolve_connection_id(
    store: &httui_core::vault_config::ConnectionsStore,
    key: &str,
) -> Result<String, String> {
    if store
        .get(key)
        .await
        .map_err(|e| format!("connection lookup failed: {e}"))?
        .is_some()
    {
        return Ok(key.to_string());
    }
    Err(format!("Connection '{key}' not found"))
}

#[cfg(test)]
mod ref_tests;
#[cfg(test)]
mod tests;
