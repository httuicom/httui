//! Writing a finished shell run out: its result goes to `block_results`
//! under the block's cache hash, so a reopened note shows it and
//! `{{alias.…}}` refs resolve without a re-run; a metadata-only row
//! goes to the run history (`gh` modal, BLOCKS sidebar dot).

use std::collections::HashMap;
use std::path::PathBuf;

use httui_core::block_history::InsertEntry;
use httui_core::executor::shell::SECRET_MASK;
use serde_json::Value;

use crate::app::App;
use crate::buffer::block::BlockNode;
use crate::buffer::shell_result::ShellView;

/// The executor leaves values shorter than this unmasked (masking every
/// `a` or `1` would hide more than it protects); re-masking matches it.
const MIN_SECRET_LEN: usize = 4;

/// Hash a shell block's result is stored under: its command and cwd as
/// written (refs unresolved) plus the env vars they reference. Shared
/// with hydration so reads compute the hash the runner wrote. `None`
/// without a cwd: such a block never runs.
pub(crate) fn shell_cache_hash(
    block: &BlockNode,
    env_vars: &HashMap<String, String>,
) -> Option<String> {
    let text = |key: &str| block.params.get(key).and_then(Value::as_str);
    let cwd = text("cwd")?;
    let command = text("command").unwrap_or("");
    Some(httui_core::block_results::compute_shell_cache_hash(
        command, cwd, env_vars,
    ))
}

/// `(vault-relative note, hash)` for a run starting now, taken before
/// spawning so the env snapshot is the one the command runs with.
pub(super) fn cache_key(
    app: &App,
    block: &BlockNode,
    env_vars: &HashMap<String, String>,
) -> Option<(String, String)> {
    let file = app.active_doc_key()?.to_string_lossy().into_owned();
    Some((file, shell_cache_hash(block, env_vars)?))
}

/// Values of the active environment's secrets, read when a run ends.
pub(super) fn active_secrets(app: &App) -> Vec<String> {
    let env_vars = tokio::task::block_in_place(|| {
        tokio::runtime::Handle::current().block_on(crate::commands::db::load_active_env_vars(
            &app.environments_store,
        ))
    })
    .unwrap_or_default();
    super::secret_values(app, &env_vars)
}

/// Mask secrets in a result's text again. The executor masks each chunk
/// and the final output, but a cancelled run keeps the streamed chunks,
/// where a secret split across two reads slipped through.
pub(super) fn mask_secrets(result: &mut Value, secrets: &[String]) {
    let Some(obj) = result.as_object_mut() else {
        return;
    };
    for key in ["stdout", "stderr", "raw"] {
        if let Some(Value::String(text)) = obj.get_mut(key) {
            for secret in secrets.iter().filter(|s| s.len() >= MIN_SECRET_LEN) {
                *text = text.replace(secret.as_str(), SECRET_MASK);
            }
        }
    }
}

/// What a finished run leaves on its block, read once the outcome has
/// been folded in.
pub(super) struct FinishedRun {
    pub alias: Option<String>,
    pub command: String,
    /// `None` when the command never started.
    pub result: Option<Value>,
}

impl FinishedRun {
    pub(super) fn of(block: &BlockNode) -> Self {
        Self {
            alias: block.alias.clone().filter(|a| !a.trim().is_empty()),
            command: block
                .params
                .get("command")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            result: block.cached_result.clone(),
        }
    }
}

/// A result is kept once the command ended: always when it exited (the
/// exit code is the result, even without output), after a cancel only
/// when something was printed.
fn worth_keeping(view: &ShellView<'_>) -> bool {
    if view.running {
        return false;
    }
    !view.cancelled || !view.stdout.is_empty() || !view.stderr.is_empty()
}

/// Store the run's result under `cache_key`, fire-and-forget like the
/// HTTP and DB caches. A failed exit is kept too, as status `error`, so
/// a reopened note shows what the command printed. The only writer of
/// shell rows to `block_results`, called once per finished run.
pub(super) fn save_shell_result_async(
    app: &App,
    cache_key: Option<(String, String)>,
    run: &FinishedRun,
) {
    let (Some((file_path, hash)), Some(result)) = (cache_key, run.result.as_ref()) else {
        return;
    };
    let view = ShellView::of(result);
    if !worth_keeping(&view) {
        return;
    }
    let status = if view.succeeded() { "success" } else { "error" };
    let elapsed_ms = view.duration_ms.unwrap_or(0) as i64;
    let response = result.to_string();
    let alias = run.alias.clone();
    let pool = app.pool_manager.app_pool().clone();
    let refresh = app.lsp.refresh_handle();
    tokio::spawn(async move {
        match httui_core::block_results::save_block_result_with_alias(
            &pool,
            &file_path,
            &hash,
            alias.as_deref(),
            status,
            &response,
            elapsed_ms,
            None,
        )
        .await
        {
            // The language server reads saved results for typed hovers.
            Ok(_) => refresh.notify(),
            Err(e) => tracing::warn!("shell cache: save failed: {e}"),
        }
    });
}

/// History row for a run: the exit code in `status`, the command
/// preview in `url_canonical`. Never the output.
fn history_entry(file_path: String, block_alias: String, run: &FinishedRun) -> InsertEntry {
    let view = run.result.as_ref().map(ShellView::of);
    let outcome = match &view {
        Some(v) if v.cancelled => "cancelled",
        Some(v) if v.succeeded() => "success",
        _ => "error",
    };
    InsertEntry {
        file_path,
        block_alias,
        method: "shell".into(),
        url_canonical: crate::commands::db::preview_sql(&run.command),
        status: view.as_ref().and_then(|v| v.exit_code),
        request_size: Some(run.command.len() as i64),
        response_size: view
            .as_ref()
            .map(|v| (v.stdout.len() + v.stderr.len()) as i64),
        elapsed_ms: view
            .as_ref()
            .and_then(|v| v.duration_ms)
            .map(|ms| ms as i64),
        outcome: outcome.into(),
        plan: None,
    }
}

/// Record the run in the history, keyed by note and alias; an unsaved
/// note or an anonymous block has no key, so no row.
pub(super) fn record_shell_history_async(app: &App, doc_key: Option<PathBuf>, run: &FinishedRun) {
    let (Some(doc_key), Some(alias)) = (doc_key, run.alias.clone()) else {
        return;
    };
    let entry = history_entry(doc_key.to_string_lossy().into_owned(), alias, run);
    let pool = app.pool_manager.app_pool().clone();
    tokio::spawn(async move {
        if let Err(e) = httui_core::block_history::insert_history_entry(&pool, entry).await {
            tracing::warn!("shell block history insert failed: {e}");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::{Document, Segment};
    use crate::config::Config;
    use crate::vault::ResolvedVault;
    use httui_core::db::init_db;
    use serde_json::json;
    use tempfile::TempDir;

    fn shell_block(md: &str) -> BlockNode {
        let doc = Document::from_markdown(md).unwrap();
        doc.segments()
            .iter()
            .find_map(|s| match s {
                Segment::Block(b) => Some(b.clone()),
                _ => None,
            })
            .unwrap()
    }

    async fn app() -> (App, TempDir, TempDir) {
        let data = TempDir::new().unwrap();
        let vault = TempDir::new().unwrap();
        let pool = init_db(data.path()).await.unwrap();
        let resolved = ResolvedVault {
            vault: vault.path().to_path_buf(),
        };
        (App::new(Config::default(), resolved, pool), data, vault)
    }

    fn run(alias: Option<&str>, result: Option<Value>) -> FinishedRun {
        FinishedRun {
            alias: alias.map(str::to_string),
            command: "echo   hi\n  there".into(),
            result,
        }
    }

    #[test]
    fn the_hash_follows_command_and_cwd_and_needs_a_cwd() {
        let envs = HashMap::from([("NS".to_string(), "prod".to_string())]);
        let b = shell_block("```shell alias=a cwd=~/x\necho {{NS}}\n```\n");
        let hash = shell_cache_hash(&b, &envs).unwrap();
        assert_eq!(
            hash,
            httui_core::block_results::compute_shell_cache_hash("echo {{NS}}", "~/x", &envs)
        );
        let other_cmd = shell_block("```shell alias=a cwd=~/x\necho other\n```\n");
        assert_ne!(shell_cache_hash(&other_cmd, &envs).unwrap(), hash);
        let other_cwd = shell_block("```shell alias=a cwd=.\necho {{NS}}\n```\n");
        assert_ne!(shell_cache_hash(&other_cwd, &envs).unwrap(), hash);
        let staging = HashMap::from([("NS".to_string(), "staging".to_string())]);
        assert_ne!(shell_cache_hash(&b, &staging).unwrap(), hash);
        let no_cwd = shell_block("```shell alias=a\necho {{NS}}\n```\n");
        assert!(shell_cache_hash(&no_cwd, &envs).is_none());
    }

    #[test]
    fn secrets_are_masked_in_every_text_field_but_short_values_stay() {
        let mut r = json!({
            "stdout": "a hunter2-secret b",
            "stderr": "hunter2-secret",
            "raw": "x hunter2-secret",
            "exit_code": 0
        });
        mask_secrets(&mut r, &["hunter2-secret".into(), "a".into()]);
        assert_eq!(r["stdout"], format!("a {SECRET_MASK} b"));
        assert_eq!(r["stderr"], SECRET_MASK);
        assert_eq!(r["raw"], format!("x {SECRET_MASK}"));
        assert_eq!(r["exit_code"], 0);
        let mut not_an_object = Value::Null;
        mask_secrets(&mut not_an_object, &["hunter2-secret".into()]);
        assert!(not_an_object.is_null());
    }

    #[test]
    fn only_ended_runs_with_something_to_show_are_kept() {
        let keep = |v: Value| worth_keeping(&ShellView::of(&v));
        assert!(!keep(crate::buffer::shell_result::partial()), "running");
        assert!(!keep(
            json!({"cancelled": true, "stdout": "", "stderr": ""})
        ));
        assert!(keep(json!({"cancelled": true, "stdout": "half"})));
        assert!(keep(json!({"cancelled": true, "stderr": "warn"})));
        assert!(
            keep(json!({"exit_code": 3, "stdout": ""})),
            "exit code alone"
        );
    }

    #[test]
    fn a_finished_run_reads_alias_command_and_result_off_its_block() {
        let mut b = shell_block("```shell alias=pods cwd=.\nkubectl get pods\n```\n");
        b.cached_result = Some(json!({"exit_code": 0, "stdout": "ok"}));
        let run = FinishedRun::of(&b);
        assert_eq!(run.alias.as_deref(), Some("pods"));
        assert_eq!(run.command, "kubectl get pods");
        assert_eq!(run.result.unwrap()["stdout"], "ok");
        b.alias = Some("  ".into());
        assert!(FinishedRun::of(&b).alias.is_none(), "blank alias is no key");
    }

    #[test]
    fn history_rows_carry_metadata_only() {
        let ok = json!({"exit_code": 0, "stdout": "out", "stderr": "e", "duration_ms": 7});
        let e = history_entry("n.md".into(), "a".into(), &run(Some("a"), Some(ok)));
        assert_eq!(
            (e.method.as_str(), e.outcome.as_str()),
            ("shell", "success")
        );
        assert_eq!(e.status, Some(0));
        assert_eq!(
            e.url_canonical, "echo hi there",
            "one line, spaces collapsed"
        );
        assert_eq!(e.response_size, Some(4));
        assert_eq!(e.elapsed_ms, Some(7));
        assert_eq!(e.request_size, Some(run(None, None).command.len() as i64));
        let failed = json!({"exit_code": 2, "stdout": ""});
        let e = history_entry("n.md".into(), "a".into(), &run(None, Some(failed)));
        assert_eq!((e.outcome.as_str(), e.status), ("error", Some(2)));
        let cancelled = json!({"cancelled": true, "stdout": "x"});
        let e = history_entry("n.md".into(), "a".into(), &run(None, Some(cancelled)));
        assert_eq!(e.outcome, "cancelled");
        let e = history_entry("n.md".into(), "a".into(), &run(None, None));
        assert_eq!((e.outcome.as_str(), e.status), ("error", None));
        assert!(e.response_size.is_none() && e.elapsed_ms.is_none());
    }

    async fn stored(app: &App, hash: &str) -> Option<httui_core::block_results::CachedBlockResult> {
        let pool = app.pool_manager.app_pool();
        for _ in 0..100 {
            if let Some(row) = httui_core::block_results::get_block_result(pool, "n.md", hash)
                .await
                .unwrap()
            {
                return Some(row);
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        None
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn results_are_saved_under_the_cache_key_with_their_status() {
        let (app, _d, _v) = app().await;
        let key = |h: &str| Some(("n.md".to_string(), h.to_string()));
        let ok = json!({"exit_code": 0, "stdout": "hi", "duration_ms": 9});
        save_shell_result_async(&app, key("h-ok"), &run(Some("a"), Some(ok)));
        let row = stored(&app, "h-ok").await.expect("saved");
        assert_eq!((row.status.as_str(), row.elapsed_ms), ("success", 9));
        assert!(row.response.contains("\"stdout\":\"hi\""));

        let failed = json!({"exit_code": 3, "stderr": "boom", "stdout": ""});
        save_shell_result_async(&app, key("h-err"), &run(None, Some(failed)));
        assert_eq!(stored(&app, "h-err").await.expect("saved").status, "error");

        let silent = json!({"cancelled": true, "stdout": "", "stderr": ""});
        save_shell_result_async(&app, key("h-skip"), &run(Some("a"), Some(silent)));
        save_shell_result_async(&app, None, &run(Some("a"), Some(json!({"exit_code": 0}))));
        save_shell_result_async(&app, key("h-none"), &run(Some("a"), None));
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        let pool = app.pool_manager.app_pool();
        for hash in ["h-skip", "h-none"] {
            let row = httui_core::block_results::get_block_result(pool, "n.md", hash).await;
            assert!(row.unwrap().is_none(), "{hash} stored");
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn history_needs_a_note_and_an_alias() {
        let (app, _d, _v) = app().await;
        let ok = || Some(json!({"exit_code": 0, "stdout": "x"}));
        record_shell_history_async(&app, None, &run(Some("a"), ok()));
        record_shell_history_async(&app, Some("n.md".into()), &run(None, ok()));
        record_shell_history_async(&app, Some("n.md".into()), &run(Some("a"), ok()));
        let pool = app.pool_manager.app_pool();
        let list = || httui_core::block_history::list_history_for_file(pool, "n.md", 10);
        for _ in 0..100 {
            if !list().await.unwrap().is_empty() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        let rows = list().await.unwrap();
        assert_eq!(rows.len(), 1, "only the keyed run is recorded");
        assert_eq!(rows[0].block_alias, "a");
        assert_eq!(rows[0].method, "shell");
    }
}
