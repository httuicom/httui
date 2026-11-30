//! Last-run outcome per block for the BLOCKS sidebar dot. The run
//! history (read with the block index) covers every note; results held
//! by the open panes are fresher and win.

use std::collections::HashMap;
use std::path::PathBuf;

use super::App;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunDot {
    Ok,
    Warn,
    Fail,
}

impl RunDot {
    /// 2xx → ok, 3xx-4xx → warn, anything else → fail.
    fn from_http_status(status: i64) -> Self {
        match status {
            200..=299 => Self::Ok,
            300..=499 => Self::Warn,
            _ => Self::Fail,
        }
    }

    /// A run history row. Cancelled runs leave no dot.
    pub fn from_history(is_http: bool, status: Option<i64>, outcome: &str) -> Option<Self> {
        match (outcome, status) {
            ("cancelled", _) => None,
            ("error", _) => Some(Self::Fail),
            (_, Some(s)) if is_http => Some(Self::from_http_status(s)),
            _ => Some(Self::Ok),
        }
    }

    /// A block's in-memory `cached_result`: an HTTP status, a shell exit
    /// (none while running or after a cancel), or DB statements where
    /// any error fails the run.
    pub fn from_result(result: &serde_json::Value) -> Option<Self> {
        if let Some(status) = result.get("status").and_then(|s| s.as_i64()) {
            return Some(Self::from_http_status(status));
        }
        if result.get("stdout").is_some() {
            let view = crate::buffer::shell_result::ShellView::of(result);
            if view.running || view.cancelled {
                return None;
            }
            return Some(if view.succeeded() {
                Self::Ok
            } else {
                Self::Fail
            });
        }
        let results = crate::buffer::db_result::results_of(result);
        if results.is_empty() {
            return None;
        }
        let failed = results
            .iter()
            .any(|r| crate::buffer::db_result::kind_of(r) == "error");
        Some(if failed { Self::Fail } else { Self::Ok })
    }
}

/// Last-run dot per `(vault-relative note, block alias)`.
pub type HistoryDots = HashMap<(PathBuf, String), RunDot>;

impl App {
    /// Re-read the run history of every note in the BLOCKS index. Needs
    /// a multi-thread runtime (the reads block in place); elsewhere the
    /// dots keep their last value.
    pub fn refresh_history_dots(&mut self) {
        let Some(ws) = self.blocks_workspace.as_ref() else {
            return;
        };
        let multi_thread = tokio::runtime::Handle::try_current()
            .is_ok_and(|h| h.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread);
        if !multi_thread {
            return;
        }
        let pool = self.pool_manager.app_pool().clone();
        let mut dots = HistoryDots::new();
        for file in &ws.index.files {
            let mut entries = Vec::new();
            for key in crate::block_hydrate::file_keys(&self.vault_path, &file.path) {
                let rows = tokio::task::block_in_place(|| {
                    tokio::runtime::Handle::current().block_on(
                        httui_core::block_history::list_history_for_file(&pool, &key, 200),
                    )
                });
                entries.extend(rows.unwrap_or_default());
            }
            entries.sort_by(|a, b| b.ran_at.cmp(&a.ran_at));
            for block in &file.blocks {
                let Some(alias) = block.alias.as_deref() else {
                    continue;
                };
                let last = entries.iter().find(|e| e.block_alias == alias);
                if let Some(dot) = last.and_then(|e| {
                    RunDot::from_history(block.block_type == "http", e.status, &e.outcome)
                }) {
                    dots.insert((file.path.clone(), alias.to_string()), dot);
                }
            }
        }
        self.history_dots = dots;
    }

    /// `(file_idx, block_idx)` → dot for the sidebar: the run history,
    /// overlaid with the results of notes open in the active tab.
    pub fn run_dots(&self) -> HashMap<(usize, usize), RunDot> {
        let mut out = HashMap::new();
        let Some(ws) = self.blocks_workspace.as_ref() else {
            return out;
        };
        let leaves = self
            .tabs
            .tabs
            .get(self.tabs.active)
            .map(|t| t.root.leaf_panes())
            .unwrap_or_default();
        for (file_idx, file) in ws.index.files.iter().enumerate() {
            let doc = leaves
                .iter()
                .find(|p| {
                    p.document_path
                        .as_deref()
                        .is_some_and(|d| super::vault_relative(&self.vault_path, d) == file.path)
                })
                .and_then(|p| p.document.as_ref());
            for (block_idx, block) in file.blocks.iter().enumerate() {
                let live = doc
                    .and_then(|d| {
                        super::block_segment(d, block_idx, &block.block_type).map(|i| (d, i))
                    })
                    .and_then(|(d, i)| d.block_at(i))
                    .and_then(|b| b.cached_result.as_ref())
                    .and_then(RunDot::from_result);
                let stored = block
                    .alias
                    .as_ref()
                    .and_then(|a| self.history_dots.get(&(file.path.clone(), a.clone())))
                    .copied();
                if let Some(dot) = live.or(stored) {
                    out.insert((file_idx, block_idx), dot);
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::RunDot;

    #[test]
    fn history_rows_map_to_dots() {
        assert_eq!(
            RunDot::from_history(true, Some(204), "success"),
            Some(RunDot::Ok)
        );
        assert_eq!(
            RunDot::from_history(true, Some(404), "success"),
            Some(RunDot::Warn)
        );
        assert_eq!(
            RunDot::from_history(true, Some(503), "success"),
            Some(RunDot::Fail)
        );
        assert_eq!(
            RunDot::from_history(true, None, "error"),
            Some(RunDot::Fail)
        );
        assert_eq!(
            RunDot::from_history(false, Some(3), "success"),
            Some(RunDot::Ok),
            "DB status is a row count"
        );
        assert_eq!(RunDot::from_history(true, None, "cancelled"), None);
    }

    #[test]
    fn cached_results_map_to_dots() {
        let http = serde_json::json!({"status": 302});
        assert_eq!(RunDot::from_result(&http), Some(RunDot::Warn));
        let ok = serde_json::json!({"results": [{"kind": "select", "rows": []}]});
        assert_eq!(RunDot::from_result(&ok), Some(RunDot::Ok));
        let bad = serde_json::json!({"results": [{"kind": "select", "rows": []}, {"kind": "error", "message": "x"}]});
        assert_eq!(RunDot::from_result(&bad), Some(RunDot::Fail));
        assert_eq!(RunDot::from_result(&serde_json::json!({})), None);
    }

    #[test]
    fn shell_results_map_to_dots() {
        let dot = |v: serde_json::Value| RunDot::from_result(&v);
        assert_eq!(
            dot(serde_json::json!({"exit_code": 0, "stdout": "x"})),
            Some(RunDot::Ok)
        );
        assert_eq!(
            dot(serde_json::json!({"exit_code": 3, "stdout": ""})),
            Some(RunDot::Fail)
        );
        assert_eq!(
            dot(serde_json::json!({"timed_out": true, "stdout": ""})),
            Some(RunDot::Fail)
        );
        assert_eq!(
            dot(crate::buffer::shell_result::partial()),
            None,
            "still running"
        );
        assert_eq!(
            dot(serde_json::json!({"cancelled": true, "stdout": "half"})),
            None
        );
        assert_eq!(
            RunDot::from_history(false, Some(3), "error"),
            Some(RunDot::Fail),
            "a failed shell exit in the history"
        );
    }
}
