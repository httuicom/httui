//! SQL classifiers + cache helpers (hash, summary, on-disk save).

/// Strip leading whitespace + line/block comments so query classifiers
/// see the first *real* statement word.
pub fn strip_leading_sql_comments(query: &str) -> &str {
    let mut s = query.trim_start();
    loop {
        if let Some(rest) = s.strip_prefix("--") {
            s = match rest.find('\n') {
                Some(idx) => rest[idx + 1..].trim_start(),
                None => "",
            };
        } else if let Some(rest) = s.strip_prefix("/*") {
            s = match rest.find("*/") {
                Some(idx) => rest[idx + 2..].trim_start(),
                None => "",
            };
        } else {
            break;
        }
    }
    s
}

/// The `;`-separated statements of a block, as the executor runs them.
/// The classifiers below judge EVERY statement: `SELECT 1; DELETE …`
/// is a write, needs the confirm, and must never be served from cache.
fn statements(query: &str) -> Vec<String> {
    let stmts = httui_core::db::sql_scanner::split_statements(query);
    if stmts.is_empty() {
        vec![query.to_string()]
    } else {
        stmts
    }
}

/// Read-only statements cache (SELECT/EXPLAIN/WITH/SHOW/PRAGMA/DESC);
/// a block with any other statement (UPDATE/DELETE/INSERT/DDL) bypasses
/// the cache.
pub fn is_cacheable_query(query: &str) -> bool {
    statements(query).iter().all(|s| stmt_is_cacheable(s))
}

/// Read-only gate uses this — strict allowlist, true when any statement
/// writes. Anything not recognized as a write counts as a read (safer
/// default: let a weird read through rather than block one).
pub fn is_writing_query(query: &str) -> bool {
    statements(query).iter().any(|s| stmt_is_writing(s))
}

/// Any statement is an `UPDATE`/`DELETE` without a `WHERE` clause — the
/// kind of slip that nukes an entire table.
pub fn is_unscoped_destructive(query: &str) -> bool {
    statements(query)
        .iter()
        .any(|s| stmt_is_unscoped_destructive(s))
}

/// Leading verb of the statement the write confirm is about — the
/// unscoped destructive one when there is one, else the first write.
/// `SELECT 1; DELETE FROM t` names `DELETE`, not `SELECT`.
pub fn writing_statement_verb(query: &str) -> Option<String> {
    let stmts = statements(query);
    let target = stmts
        .iter()
        .find(|s| stmt_is_unscoped_destructive(s))
        .or_else(|| stmts.iter().find(|s| stmt_is_writing(s)))?;
    Some(
        strip_leading_sql_comments(target)
            .chars()
            .take_while(|c| c.is_ascii_alphabetic())
            .collect::<String>()
            .to_ascii_uppercase(),
    )
}

fn stmt_is_cacheable(query: &str) -> bool {
    let s = strip_leading_sql_comments(query);
    let first_word: String = s.chars().take_while(|c| c.is_ascii_alphabetic()).collect();
    matches!(
        first_word.to_ascii_uppercase().as_str(),
        "SELECT" | "WITH" | "EXPLAIN" | "SHOW" | "PRAGMA" | "DESC" | "DESCRIBE"
    )
}

fn stmt_is_writing(query: &str) -> bool {
    let s = strip_leading_sql_comments(query);
    let first_word: String = s.chars().take_while(|c| c.is_ascii_alphabetic()).collect();
    matches!(
        first_word.to_ascii_uppercase().as_str(),
        "UPDATE"
            | "DELETE"
            | "INSERT"
            | "REPLACE"
            | "MERGE"
            | "CREATE"
            | "DROP"
            | "ALTER"
            | "TRUNCATE"
            | "GRANT"
            | "REVOKE"
            | "VACUUM"
    )
}

/// Word-boundary aware so `whereabouts` doesn't register as `WHERE`.
fn stmt_is_unscoped_destructive(query: &str) -> bool {
    let s = strip_leading_sql_comments(query);
    let first_word: String = s.chars().take_while(|c| c.is_ascii_alphabetic()).collect();
    let kind = first_word.to_ascii_uppercase();
    if kind != "UPDATE" && kind != "DELETE" {
        return false;
    }
    let stmt_end = s.find(';').unwrap_or(s.len());
    let stmt = &s[..stmt_end];
    let upper = stmt.to_ascii_uppercase();
    let mut start = 0;
    while let Some(pos) = upper[start..].find("WHERE") {
        let abs = start + pos;
        let before_ok = abs == 0
            || !upper.as_bytes()[abs - 1].is_ascii_alphanumeric()
                && upper.as_bytes()[abs - 1] != b'_';
        let after = abs + 5;
        let after_ok = after >= upper.len()
            || (!upper.as_bytes()[after].is_ascii_alphanumeric()
                && upper.as_bytes()[after] != b'_');
        if before_ok && after_ok {
            return false;
        }
        start = abs + 5;
    }
    true
}

/// Hash text is the raw SQL body plus, when any env vars are
/// referenced via `{{KEY}}`, a sorted `KEY=VALUE` snapshot of just
/// those vars. Connection id is a separate hash input so the same
/// query against two connections can't collide.
pub fn compute_db_cache_hash(
    body: &str,
    conn_id: Option<&str>,
    env_vars: &std::collections::HashMap<String, String>,
) -> String {
    let mut used: Vec<(&String, &String)> = env_vars
        .iter()
        .filter(|(k, _)| body.contains(&format!("{{{{{k}}}}}")))
        .collect();
    used.sort_by(|a, b| a.0.cmp(b.0));
    let env_block: String = used
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("\n");
    let keyed = if env_block.is_empty() {
        body.to_string()
    } else {
        format!("{body}\n__ENV__\n{env_block}")
    };
    httui_core::block_results::compute_block_hash(&keyed, None, conn_id)
}

/// Fire-and-forget save to the on-disk cache. Failure is logged but
/// never surfaces — cache writes are best-effort. `alias` is optional
/// — anonymous blocks still get a hash-keyed row but won't be findable
/// by `get_latest_block_result_by_alias`. The task resolves to whether
/// the row landed, for callers that react to the save.
#[allow(clippy::too_many_arguments)]
pub fn save_db_cache_async(
    pool: sqlx::SqlitePool,
    file_path: String,
    hash: String,
    alias: Option<String>,
    value: serde_json::Value,
    elapsed_ms: u64,
    results: &[httui_core::executor::db::types::DbResult],
) -> tokio::task::JoinHandle<bool> {
    use httui_core::executor::db::types::DbResult;
    let total_rows: Option<i64> = results.first().and_then(|r| match r {
        DbResult::Select { rows, .. } => Some(rows.len() as i64),
        _ => None,
    });
    let response_str = value.to_string();
    tokio::spawn(async move {
        httui_core::block_results::save_block_result_with_alias(
            &pool,
            &file_path,
            &hash,
            alias.as_deref(),
            "success",
            &response_str,
            elapsed_ms as i64,
            total_rows,
        )
        .await
        .is_ok()
    })
}
