//! Completion popup rows and how they are chosen.
//!
//! - [`CompletionItem`] / [`CompletionKind`]: what the popup lists.
//! - [`from_lsp`] + [`rank_items`]: candidates come from `httui-lsp`,
//!   which returns every candidate for the slot; the popup keeps those
//!   matching the word at the cursor, best first (`matching`).
//! - [`prefix_at_cursor`] / [`detect_ref_context`]: the word being
//!   completed, in SQL and inside an open `{{ref}}`.
//! - [`Dialect`] / [`explain_wrap`]: the `EXPLAIN` form per dialect.

use crate::buffer::block::BlockNode;

mod lsp_items;
mod matching;
mod refs;

pub use self::lsp_items::*;
pub use self::refs::*;

/// One row in the completion popup, whatever produced it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionItem {
    /// What gets inserted when the user accepts.
    pub label: String,
    /// Category — drives the dim suffix in the popup.
    pub kind: CompletionKind,
    /// Shown instead of the kind when set: a column type, a schema
    /// name, what a ref alias or field holds.
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompletionKind {
    Keyword,
    Function,
    Table,
    Column,
    /// A block alias, an environment variable or a ref path segment.
    Reference,
    Schema,
    /// A vault folder or note on the way to a ref into another note; its
    /// text ends in `/` to keep the path going.
    Folder,
    Note,
    /// A server item of a kind the popup has no category for.
    Text,
}

impl CompletionKind {
    pub fn label(self) -> &'static str {
        match self {
            CompletionKind::Keyword => "keyword",
            CompletionKind::Function => "function",
            CompletionKind::Table => "table",
            CompletionKind::Column => "column",
            CompletionKind::Reference => "ref",
            CompletionKind::Schema => "schema",
            CompletionKind::Folder => "folder",
            CompletionKind::Note => "note",
            CompletionKind::Text => "text",
        }
    }
}

/// SQL dialect — picked from `block.block_type` (`db-postgres`,
/// `db-mysql`, `db-sqlite`). Drives which builtin list is used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dialect {
    Postgres,
    MySql,
    Sqlite,
    /// Generic fallback — ANSI keywords only, no dialect builtins.
    Generic,
}

impl Dialect {
    pub fn from_block(block: &BlockNode) -> Self {
        Self::from_block_type(&block.block_type)
    }

    pub fn from_block_type(block_type: &str) -> Self {
        match block_type {
            "db-postgres" => Dialect::Postgres,
            "db-mysql" => Dialect::MySql,
            "db-sqlite" => Dialect::Sqlite,
            _ => Dialect::Generic,
        }
    }
}

/// Wrap a query in the dialect's EXPLAIN keyword so the result
/// contains the planner's execution plan instead of (or alongside)
/// the actual rows. Postgres / MySQL use bare `EXPLAIN <query>`;
/// SQLite uses `EXPLAIN QUERY PLAN <query>` (its plain `EXPLAIN`
/// dumps VDBE bytecode which isn't useful to most users).
///
/// Trailing semicolon is stripped so `EXPLAIN SELECT 1;` reads as
/// `EXPLAIN SELECT 1` — the executor's multi-statement splitter
/// would otherwise see two statements (the EXPLAIN and an empty one)
/// and emit a confusing extra result.
///
/// Only the *first* statement of a multi-statement query is wrapped.
pub fn explain_wrap(query: &str, dialect: Dialect) -> String {
    // Splits on the first literal `;`, even inside a string or a
    // comment — the approximation `is_unscoped_destructive` uses too,
    // good enough for the common case (single SELECT / UPDATE).
    let trimmed = query.trim();
    let first_stmt = match trimmed.find(';') {
        Some(idx) => trimmed[..idx].trim(),
        None => trimmed,
    };
    let prefix = match dialect {
        Dialect::Sqlite => "EXPLAIN QUERY PLAN ",
        Dialect::Postgres | Dialect::MySql | Dialect::Generic => "EXPLAIN ",
    };
    format!("{prefix}{first_stmt}")
}

// `Ord` for `CompletionKind` so the dedup tie-breaker is well-defined.
// Order is informational only (not user-facing).
impl PartialOrd for CompletionKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for CompletionKind {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (*self as u8).cmp(&(*other as u8))
    }
}

/// Walk back from `(line, offset)` in `body` and return the start
/// offset of the current "word" (alphanumeric / underscore run) plus
/// the prefix string. Returns `None` when the cursor isn't in a
/// completable position (e.g. just after a non-word char or at line
/// start). The dispatcher uses this to decide whether to open the
/// popup and, when accepting, where to splice the chosen label in.
pub fn prefix_at_cursor(body: &str, line: usize, offset: usize) -> Option<(usize, String)> {
    let line_text = body.lines().nth(line)?;
    if offset > line_text.chars().count() {
        return None;
    }
    let chars: Vec<char> = line_text.chars().collect();
    // Walk backwards while the previous char is a word char. The
    // resulting `start` is where the prefix begins; everything from
    // there to `offset` is what the user has typed for the current
    // token.
    let mut start = offset;
    while start > 0 && is_word_char(chars[start - 1]) {
        start -= 1;
    }
    if start == offset {
        return None;
    }
    let prefix: String = chars[start..offset].iter().collect();
    Some((start, prefix))
}

fn is_word_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefix_at_cursor_returns_word_start_and_chars_typed() {
        // Cursor at the end of `SELE` → prefix is `SELE`, start is 0.
        let body = "SELE";
        let got = prefix_at_cursor(body, 0, 4).expect("has prefix");
        assert_eq!(got.0, 0);
        assert_eq!(got.1, "SELE");
    }

    #[test]
    fn prefix_at_cursor_walks_back_from_mid_word() {
        // `SELECT * FRO` — cursor at end → prefix `FRO`, start at 9.
        let body = "SELECT * FRO";
        let got = prefix_at_cursor(body, 0, 12).expect("has prefix");
        assert_eq!(got.1, "FRO");
        assert_eq!(got.0, 9);
    }

    #[test]
    fn prefix_at_cursor_returns_none_after_non_word_char() {
        // Cursor right after a space → no prefix to complete on.
        let body = "SELECT ";
        assert!(prefix_at_cursor(body, 0, 7).is_none());
    }

    #[test]
    fn prefix_at_cursor_handles_underscore_in_word() {
        // `DATE_TR` includes the underscore as part of the word so
        // mid-word completion still works.
        let body = "DATE_TR";
        let got = prefix_at_cursor(body, 0, 7).expect("has prefix");
        assert_eq!(got.0, 0);
        assert_eq!(got.1, "DATE_TR");
    }

    #[test]
    fn prefix_at_cursor_works_on_second_line() {
        // Multi-line bodies: line 1 starts after the first newline.
        let body = "SELECT *\nFROM us";
        let got = prefix_at_cursor(body, 1, 7).expect("has prefix");
        assert_eq!(got.1, "us");
    }

    #[test]
    fn dialect_from_block_maps_known_types() {
        // `db-postgres` → Postgres; unknown → Generic. Smoke test
        // for the reverse mapping the dispatcher uses.
        use crate::buffer::block::{BlockId, ExecutionState};
        let mk = |ty: &str| BlockNode {
            id: BlockId(0),
            raw: ropey::Rope::new(),
            block_type: ty.to_string(),
            alias: None,
            display_mode: None,
            params: serde_json::json!({}),
            state: ExecutionState::Idle,
            cached_result: None,
            result_idx: 0,
        };
        assert_eq!(Dialect::from_block(&mk("db-postgres")), Dialect::Postgres);
        assert_eq!(Dialect::from_block(&mk("db-mysql")), Dialect::MySql);
        assert_eq!(Dialect::from_block(&mk("db-sqlite")), Dialect::Sqlite);
        assert_eq!(Dialect::from_block(&mk("http")), Dialect::Generic);
    }

    // ───────────── explain_wrap ──────────────────────────

    #[test]
    fn explain_wrap_postgres_uses_bare_explain() {
        let got = explain_wrap("SELECT * FROM users", Dialect::Postgres);
        assert_eq!(got, "EXPLAIN SELECT * FROM users");
    }

    #[test]
    fn explain_wrap_mysql_uses_bare_explain() {
        let got = explain_wrap("SELECT id FROM users", Dialect::MySql);
        assert_eq!(got, "EXPLAIN SELECT id FROM users");
    }

    #[test]
    fn explain_wrap_sqlite_uses_explain_query_plan() {
        // SQLite's plain EXPLAIN dumps VDBE bytecode; QUERY PLAN
        // is the human-readable variant — match desktop's choice.
        let got = explain_wrap("SELECT * FROM users", Dialect::Sqlite);
        assert_eq!(got, "EXPLAIN QUERY PLAN SELECT * FROM users");
    }

    #[test]
    fn explain_wrap_strips_trailing_semicolon() {
        // Otherwise the executor's `;`-splitter would see an empty
        // second statement and emit a confusing extra result.
        let got = explain_wrap("SELECT 1;", Dialect::Postgres);
        assert_eq!(got, "EXPLAIN SELECT 1");
    }

    #[test]
    fn explain_wrap_takes_only_first_statement() {
        // Only the first statement of a multi-statement query is
        // explained.
        let got = explain_wrap("SELECT 1; SELECT 2", Dialect::Postgres);
        assert_eq!(got, "EXPLAIN SELECT 1");
    }
}
