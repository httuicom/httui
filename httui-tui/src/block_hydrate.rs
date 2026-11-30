//! Rehydrate `BlockNode.cached_result` from the `block_results`
//! SQLite table (the same one the desktop writes), so a reopened file
//! shows each block's last result without a re-run, and `{{alias.…}}`
//! refs resolve against captured values.
//!
//! A block finds its row by content hash — the key the runners write
//! under — so two blocks sharing an alias (templates default to
//! `db1` / `req1`) never pick up each other's result. The alias lookup
//! is only a fallback, and only for an alias that is unique in the
//! document.
//!
//! Best-effort: a missing row / bad JSON / pool error leaves
//! `cached_result` as it was. Never errors.

use std::collections::HashMap;
use std::path::Path;

use sqlx::sqlite::SqlitePool;

use crate::buffer::block::BlockNode;
use crate::buffer::{Document, Segment};

/// Cache keys a document's rows may live under: the vault-relative
/// path (what the runners write) first, then the absolute path older
/// BLOCKS-view runs used.
pub fn file_keys(vault: &Path, path: &Path) -> Vec<String> {
    let rel = crate::app::vault_relative(vault, path);
    let abs = vault.join(&rel);
    let mut keys = vec![rel.to_string_lossy().into_owned()];
    let abs = abs.to_string_lossy().into_owned();
    if abs != keys[0] {
        keys.push(abs);
    }
    keys
}

pub async fn hydrate_document(
    pool: &SqlitePool,
    doc: &mut Document,
    env_vars: &HashMap<String, String>,
    vault: &Path,
    path: &Path,
) {
    let found = lookup_all(pool, doc.segments(), env_vars, vault, path).await;
    for (idx, value) in found {
        if let Some(b) = doc.block_at_mut(idx) {
            b.cached_result = Some(value);
            b.result_idx = 0;
        }
    }
}

/// Same lookup over an owned segment snapshot (ref resolution and the
/// ref popup work on copies of the document).
pub async fn hydrate_segments(
    pool: &SqlitePool,
    segments: &mut [Segment],
    env_vars: &HashMap<String, String>,
    vault: &Path,
    path: &Path,
) {
    let found = lookup_all(pool, segments, env_vars, vault, path).await;
    for (idx, value) in found {
        if let Some(Segment::Block(b)) = segments.get_mut(idx) {
            b.cached_result = Some(value);
            b.result_idx = 0;
        }
    }
}

async fn lookup_all(
    pool: &SqlitePool,
    segments: &[Segment],
    env_vars: &HashMap<String, String>,
    vault: &Path,
    path: &Path,
) -> Vec<(usize, serde_json::Value)> {
    let keys = file_keys(vault, path);
    let mut alias_count: HashMap<&str, usize> = HashMap::new();
    for seg in segments {
        if let Segment::Block(b) = seg {
            if let Some(a) = b.alias.as_deref().filter(|a| !a.trim().is_empty()) {
                *alias_count.entry(a).or_default() += 1;
            }
        }
    }
    let mut out = Vec::new();
    for (idx, seg) in segments.iter().enumerate() {
        let Segment::Block(b) = seg else { continue };
        // A shell result belongs to the exact command, cwd and env it ran
        // with; an edited command shows nothing rather than stale output.
        let unique_alias = b
            .alias
            .as_deref()
            .filter(|a| alias_count.get(a).copied() == Some(1) && !b.is_shell());
        if let Some(value) = lookup(pool, &keys, b, env_vars, unique_alias).await {
            out.push((idx, value));
        }
    }
    out
}

async fn lookup(
    pool: &SqlitePool,
    keys: &[String],
    block: &BlockNode,
    env_vars: &HashMap<String, String>,
    unique_alias: Option<&str>,
) -> Option<serde_json::Value> {
    if let Some(hash) = compute_hash_for(block, env_vars) {
        for key in keys {
            match httui_core::block_results::get_block_result(pool, key, &hash).await {
                Ok(Some(row)) => return parse(&row.response),
                Ok(None) => {}
                Err(e) => tracing::warn!("hydrate: get_block_result {key} failed: {e}"),
            }
        }
    }
    let alias = unique_alias?;
    for key in keys {
        match httui_core::block_results::get_latest_block_result_by_alias(pool, key, alias).await {
            Ok(Some(row)) => return parse(&row.response),
            Ok(None) => {}
            Err(e) => tracing::warn!("hydrate: latest_by_alias {key} failed: {e}"),
        }
    }
    None
}

fn parse(response: &str) -> Option<serde_json::Value> {
    serde_json::from_str(response)
        .map_err(|e| tracing::warn!("hydrate: parse cached body failed: {e}"))
        .ok()
}

/// The hash the runners store a block's result under — HTTP via
/// `commands::http` cache inputs, DB via `compute_db_cache_hash` over
/// the trimmed query and the block's connection id, shell via
/// `commands::shell::shell_cache_hash`.
fn compute_hash_for(block: &BlockNode, env_vars: &HashMap<String, String>) -> Option<String> {
    if block.is_http() {
        let (method, url, params, headers, body) =
            crate::commands::http::http_cache_inputs_of(block);
        return Some(httui_core::block_results::compute_http_cache_hash(
            &method, &url, &params, &headers, &body, env_vars,
        ));
    }
    if block.is_db() {
        let query = block.params.get("query").and_then(|v| v.as_str())?.trim();
        let conn_id = block
            .params
            .get("connection_id")
            .or_else(|| block.params.get("connection"))
            .and_then(|v| v.as_str())?;
        return Some(crate::commands::db::compute_db_cache_hash(
            query,
            Some(conn_id),
            env_vars,
        ));
    }
    if block.is_shell() {
        return crate::commands::shell::shell_cache_hash(block, env_vars);
    }
    None
}

pub fn hydrate_segments_blocking(
    pool: &SqlitePool,
    segments: &mut [Segment],
    env_vars: &HashMap<String, String>,
    vault: &Path,
    path: &Path,
) {
    if tokio::runtime::Handle::try_current().is_err() {
        return;
    }
    tokio::task::block_in_place(|| {
        tokio::runtime::Handle::current()
            .block_on(hydrate_segments(pool, segments, env_vars, vault, path))
    });
}

/// Sync wrapper for callers on the dispatch thread (event loop,
/// document loader). Outside a Tokio runtime it skips hydration.
pub fn hydrate_document_blocking(
    pool: &SqlitePool,
    doc: &mut Document,
    env_vars: &HashMap<String, String>,
    vault: &Path,
    path: &Path,
) {
    if tokio::runtime::Handle::try_current().is_err() {
        return;
    }
    tokio::task::block_in_place(|| {
        tokio::runtime::Handle::current()
            .block_on(hydrate_document(pool, doc, env_vars, vault, path))
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use httui_core::block_results::{compute_http_cache_hash, save_block_result_with_alias};
    use httui_core::db::init_db;
    use tempfile::TempDir;

    async fn pool() -> (SqlitePool, TempDir) {
        let tmp = TempDir::new().unwrap();
        let p = init_db(tmp.path()).await.unwrap();
        (p, tmp)
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn http_block_picks_up_persisted_response() {
        let (pool, _tmp) = pool().await;
        let envs: HashMap<String, String> = HashMap::new();
        let md = "```http alias=ping\nGET https://example.com/health\n```\n";
        let mut doc = Document::from_markdown(md).unwrap();
        let file_path = std::path::PathBuf::from("api.md");

        // Pre-save a fake response keyed by alias so hydration's
        // latest-by-alias lookup has something to find.
        let hash =
            compute_http_cache_hash("GET", "https://example.com/health", &[], &[], "", &envs);
        save_block_result_with_alias(
            &pool,
            "api.md",
            &hash,
            Some("ping"),
            "success",
            r#"{"status":200,"body":{"ok":true}}"#,
            42,
            None,
        )
        .await
        .unwrap();

        hydrate_document(
            &pool,
            &mut doc,
            &envs,
            std::path::Path::new("/v"),
            &file_path,
        )
        .await;

        let cached = doc
            .segments()
            .iter()
            .find_map(|s| match s {
                Segment::Block(b) if b.alias.as_deref() == Some("ping") => b.cached_result.clone(),
                _ => None,
            })
            .expect("cached result populated");
        assert_eq!(cached.get("status").and_then(|v| v.as_i64()), Some(200));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn missing_row_leaves_cached_result_none() {
        let (pool, _tmp) = pool().await;
        let envs: HashMap<String, String> = HashMap::new();
        let md = "```http alias=ping\nGET https://nowhere\n```\n";
        let mut doc = Document::from_markdown(md).unwrap();
        hydrate_document(
            &pool,
            &mut doc,
            &envs,
            std::path::Path::new("/v"),
            std::path::Path::new("api.md"),
        )
        .await;
        let has_cache = doc.segments().iter().any(|s| match s {
            Segment::Block(b) => b.cached_result.is_some(),
            _ => false,
        });
        assert!(!has_cache);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn compute_hash_for_returns_none_for_unknown_block_type() {
        // Any block_type the registry doesn't know (e.g. a hypothetical
        // `grpc` block) has no cacheable result — `compute_hash_for`
        // returns `None` so hydration silently skips it.
        let node = crate::buffer::block::BlockNode {
            id: crate::buffer::block::BlockId(0),
            raw: ropey::Rope::new(),
            block_type: "grpc".into(),
            alias: None,
            display_mode: None,
            params: serde_json::json!({}),
            state: crate::buffer::block::ExecutionState::Idle,
            cached_result: None,
            result_idx: 0,
        };
        assert!(compute_hash_for(&node, &HashMap::new()).is_none());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn corrupt_cache_body_is_skipped_not_panic() {
        let (pool, _tmp) = pool().await;
        let envs: HashMap<String, String> = HashMap::new();
        let md = "```http alias=ping\nGET https://example.com/health\n```\n";
        let mut doc = Document::from_markdown(md).unwrap();
        let hash =
            compute_http_cache_hash("GET", "https://example.com/health", &[], &[], "", &envs);
        save_block_result_with_alias(
            &pool,
            "api.md",
            &hash,
            Some("ping"),
            "success",
            "not json{{{",
            1,
            None,
        )
        .await
        .unwrap();
        hydrate_document(
            &pool,
            &mut doc,
            &envs,
            std::path::Path::new("/v"),
            std::path::Path::new("api.md"),
        )
        .await;
        let has_cache = doc.segments().iter().any(|s| match s {
            Segment::Block(b) => b.cached_result.is_some(),
            _ => false,
        });
        assert!(!has_cache);
    }

    fn cached_by_segment(doc: &Document) -> Vec<Option<serde_json::Value>> {
        doc.segments()
            .iter()
            .filter_map(|s| match s {
                Segment::Block(b) => Some(b.cached_result.clone()),
                _ => None,
            })
            .collect()
    }

    async fn save(pool: &SqlitePool, key: &str, hash: &str, alias: &str, body: &str) {
        save_block_result_with_alias(pool, key, hash, Some(alias), "success", body, 1, None)
            .await
            .unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn same_alias_db_blocks_each_get_their_own_result() {
        let (pool, _tmp) = pool().await;
        let envs: HashMap<String, String> = HashMap::new();
        let md = "```db-postgres alias=db1 connection=c\nSELECT 1\n```\n\n```db-postgres alias=db1 connection=c\nSELECT 2\n```\n\n```db-postgres alias=db1 connection=c\nSELECT 3\n```\n";
        let mut doc = Document::from_markdown(md).unwrap();
        let h1 = crate::commands::db::compute_db_cache_hash("SELECT 1", Some("c"), &envs);
        let h3 = crate::commands::db::compute_db_cache_hash("SELECT 3", Some("c"), &envs);
        save(
            &pool,
            "api.md",
            &h1,
            "db1",
            r#"{"results":[{"kind":"select","rows":[{"n":1}]}]}"#,
        )
        .await;
        save(
            &pool,
            "api.md",
            &h3,
            "db1",
            r#"{"results":[{"kind":"select","rows":[{"n":3}]}]}"#,
        )
        .await;

        hydrate_document(&pool, &mut doc, &envs, Path::new("/v"), Path::new("api.md")).await;

        let got = cached_by_segment(&doc);
        assert_eq!(got[0].as_ref().unwrap()["results"][0]["rows"][0]["n"], 1);
        assert!(
            got[1].is_none(),
            "never-run block stays empty, not db1's latest"
        );
        assert_eq!(got[2].as_ref().unwrap()["results"][0]["rows"][0]["n"], 3);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn alias_fallback_only_for_a_unique_alias() {
        let (pool, _tmp) = pool().await;
        let envs: HashMap<String, String> = HashMap::new();
        // Row saved under a hash no block matches (query edited since).
        save(&pool, "api.md", "stale-hash", "solo", r#"{"status":200}"#).await;
        save(&pool, "api.md", "stale-hash-2", "dup", r#"{"status":201}"#).await;
        let md = "```http alias=solo\nGET https://a\n```\n\n```http alias=dup\nGET https://b\n```\n\n```http alias=dup\nGET https://c\n```\n";
        let mut doc = Document::from_markdown(md).unwrap();
        hydrate_document(&pool, &mut doc, &envs, Path::new("/v"), Path::new("api.md")).await;
        let got = cached_by_segment(&doc);
        assert_eq!(got[0].as_ref().unwrap()["status"], 200);
        assert!(
            got[1].is_none() && got[2].is_none(),
            "duplicated alias never spreads"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn rows_under_the_absolute_path_still_hydrate() {
        let (pool, _tmp) = pool().await;
        let envs: HashMap<String, String> = HashMap::new();
        let hash =
            compute_http_cache_hash("GET", "https://example.com/health", &[], &[], "", &envs);
        save(&pool, "/v/api.md", &hash, "ping", r#"{"status":204}"#).await;
        let md = "```http alias=ping\nGET https://example.com/health\n```\n";
        let mut doc = Document::from_markdown(md).unwrap();
        hydrate_document(&pool, &mut doc, &envs, Path::new("/v"), Path::new("api.md")).await;
        assert_eq!(cached_by_segment(&doc)[0].as_ref().unwrap()["status"], 204);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_shell_block_hydrates_only_by_its_exact_hash() {
        let (pool, _tmp) = pool().await;
        let envs: HashMap<String, String> = HashMap::new();
        let hash = httui_core::block_results::compute_shell_cache_hash("echo hi", ".", &envs);
        save(
            &pool,
            "ops.md",
            &hash,
            "hi",
            r#"{"exit_code":0,"stdout":"hi\n"}"#,
        )
        .await;
        let md = "```shell alias=hi cwd=.\necho hi\n```\n";
        let mut doc = Document::from_markdown(md).unwrap();
        hydrate_document(&pool, &mut doc, &envs, Path::new("/v"), Path::new("ops.md")).await;
        assert_eq!(
            cached_by_segment(&doc)[0].as_ref().unwrap()["stdout"],
            "hi\n"
        );

        let edited = "```shell alias=hi cwd=.\necho bye\n```\n";
        let mut doc = Document::from_markdown(edited).unwrap();
        hydrate_document(&pool, &mut doc, &envs, Path::new("/v"), Path::new("ops.md")).await;
        assert!(
            cached_by_segment(&doc)[0].is_none(),
            "a unique alias is no fallback for a shell block"
        );
    }

    #[test]
    fn file_keys_lists_relative_then_absolute() {
        assert_eq!(
            file_keys(Path::new("/v"), Path::new("/v/a/b.md")),
            vec!["a/b.md".to_string(), "/v/a/b.md".to_string()]
        );
        assert_eq!(
            file_keys(Path::new("/v"), Path::new("a/b.md")),
            vec!["a/b.md".to_string(), "/v/a/b.md".to_string()]
        );
    }
}
