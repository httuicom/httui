use std::path::PathBuf;

use httui_core::blocks::parser::ParsedBlock;

use super::EditField;

/// The two key/value tables of an HTTP request, stored as arrays of
/// `{key, value, enabled?}` under `params` / `headers`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KvList {
    Params,
    Headers,
}

impl KvList {
    pub fn key(self) -> &'static str {
        match self {
            KvList::Params => "params",
            KvList::Headers => "headers",
        }
    }

    /// Singular noun for prompts and hints (`param`, `header`).
    pub fn noun(self) -> &'static str {
        match self {
            KvList::Params => "param",
            KvList::Headers => "header",
        }
    }
}

/// Pending edits for the block currently selected in a pane. Stored as
/// a mutable `ParsedBlock` so committing a field edit is a simple
/// in-place mutation and saving is `serialize_block` → replace by
/// `[line_start..=line_end]` → `write_note`.
///
/// `file_path` is vault-relative (matches `BlockMeta` / `FileBlocks`),
/// so it survives a workspace switch unchanged. `block_line_start`
/// identifies the block within the file (the pair `(line_start,
/// block_type)` is the same identity the renderer uses in
/// `load_parsed`).
#[derive(Debug, Clone)]
pub struct BlockDraft {
    pub file_path: PathBuf,
    pub block_line_start: usize,
    pub block: ParsedBlock,
}

impl BlockDraft {
    /// Whether these edits belong to the block at `line_start` in
    /// `file_path` (vault-relative). A pane keeps its draft while the
    /// selection moves, so every reader checks this first.
    pub fn is_for(&self, file_path: &std::path::Path, line_start: usize, block_type: &str) -> bool {
        self.file_path == file_path
            && self.block_line_start == line_start
            && self.block.block_type == block_type
    }

    /// The rows of `list`, created empty when the block has none yet.
    pub fn kv_rows_mut(&mut self, list: KvList) -> &mut Vec<serde_json::Value> {
        let params = self
            .block
            .params
            .as_object_mut()
            .expect("ParsedBlock.params is always an object after parse");
        let rows = params
            .entry(list.key().to_string())
            .or_insert_with(|| serde_json::Value::Array(Vec::new()));
        if !rows.is_array() {
            *rows = serde_json::Value::Array(Vec::new());
        }
        rows.as_array_mut().expect("just made an array")
    }

    /// Write the key (`col` 0) or value (`col` 1) of row `row` in
    /// `list`, growing the table to fit. `false` for any other `col`.
    pub fn set_kv(&mut self, list: KvList, row: usize, col: usize, value: String) -> bool {
        if col > 1 {
            return false;
        }
        let arr = self.kv_rows_mut(list);
        while arr.len() <= row {
            arr.push(serde_json::json!({"key": "", "value": ""}));
        }
        let Some(row_obj) = arr[row].as_object_mut() else {
            return false;
        };
        let field = if col == 0 { "key" } else { "value" };
        row_obj.insert(field.to_string(), serde_json::Value::String(value));
        true
    }

    /// The key (`col` 0) or value (`col` 1) at `row` of `list`; empty
    /// when the row doesn't exist yet.
    pub fn kv_at(&self, list: KvList, row: usize, col: usize) -> &str {
        let field = if col == 0 { "key" } else { "value" };
        self.block
            .params
            .get(list.key())
            .and_then(|v| v.as_array())
            .and_then(|a| a.get(row))
            .and_then(|r| r.get(field))
            .and_then(|v| v.as_str())
            .unwrap_or("")
    }

    pub fn kv_count(&self, list: KvList) -> usize {
        self.block
            .params
            .get(list.key())
            .and_then(|v| v.as_array())
            .map_or(0, |a| a.len())
    }

    /// Toggle row `row` of `list` on/off. Disabling inserts `enabled:
    /// false`; re-enabling removes the flag (omit-when-true keeps the
    /// canonical shape the serializer round-trips). Returns the new
    /// state, or `None` when the row doesn't exist.
    pub fn toggle_kv_enabled(&mut self, list: KvList, row: usize) -> Option<bool> {
        let row_obj = self
            .block
            .params
            .as_object_mut()?
            .get_mut(list.key())?
            .as_array_mut()?
            .get_mut(row)?
            .as_object_mut()?;
        let currently = row_obj
            .get("enabled")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        if currently {
            row_obj.insert("enabled".to_string(), serde_json::Value::Bool(false));
            Some(false)
        } else {
            row_obj.remove("enabled");
            Some(true)
        }
    }

    fn set_string(&mut self, key: &str, value: String) {
        self.block
            .params
            .as_object_mut()
            .expect("ParsedBlock.params is always an object")
            .insert(key.to_string(), serde_json::Value::String(value));
    }

    fn string(&self, key: &str) -> &str {
        self.block
            .params
            .get(key)
            .and_then(|v| v.as_str())
            .unwrap_or("")
    }

    /// Replace the URL on an HTTP block.
    pub fn set_url(&mut self, value: String) {
        self.set_string("url", value);
    }

    pub fn url(&self) -> &str {
        self.string("url")
    }

    /// Set the HTTP body string. The serializer reads `body` directly.
    pub fn set_body(&mut self, value: String) {
        self.set_string("body", value);
    }

    pub fn body(&self) -> &str {
        self.string("body")
    }

    /// Set the DB query string; the serializer renders the body from it.
    pub fn set_query(&mut self, value: String) {
        self.set_string("query", value);
    }

    pub fn query(&self) -> &str {
        self.string("query")
    }

    /// Set a shell block's command; the serializer writes it as the body.
    pub fn set_command(&mut self, value: String) {
        self.set_string("command", value);
    }

    pub fn command(&self) -> &str {
        self.string("command")
    }

    /// The value of the slot `field` points at; empty when it (or its
    /// table row) doesn't exist yet.
    pub fn field(&self, field: &EditField) -> &str {
        match field {
            EditField::HttpUrl => self.url(),
            EditField::HttpBody => self.body(),
            EditField::DbQuery => self.query(),
            EditField::ShellCommand => self.command(),
            f => f
                .kv_cell()
                .map_or("", |(list, row, col)| self.kv_at(list, row, col)),
        }
    }

    /// Store `value` in the slot `field` points at, growing its table
    /// to fit a cell past the last row.
    pub fn set_field(&mut self, field: &EditField, value: String) {
        match field {
            EditField::HttpUrl => self.set_url(value),
            EditField::HttpBody => self.set_body(value),
            EditField::DbQuery => self.set_query(value),
            EditField::ShellCommand => self.set_command(value),
            f => {
                if let Some((list, row, col)) = f.kv_cell() {
                    self.set_kv(list, row, col, value);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn is_for_matches_file_line_and_type() {
        let draft = super::BlockDraft {
            file_path: std::path::PathBuf::from("a.md"),
            block_line_start: 4,
            block: httui_core::blocks::parse_blocks("```http alias=x\nGET https://x.test\n```\n")
                .remove(0),
        };
        let a = std::path::Path::new("a.md");
        assert!(draft.is_for(a, 4, "http"));
        assert!(!draft.is_for(std::path::Path::new("b.md"), 4, "http"));
        assert!(!draft.is_for(a, 9, "http"));
        assert!(!draft.is_for(a, 4, "shell"));
    }

    use super::*;

    fn http_draft(body: &str) -> BlockDraft {
        let md = format!("```http alias=a\n{body}\n```\n");
        let block = httui_core::blocks::parse_blocks(&md).remove(0);
        BlockDraft {
            file_path: "a.md".into(),
            block_line_start: 0,
            block,
        }
    }

    #[test]
    fn params_rows_edit_and_serialize_into_the_query() {
        let mut d = http_draft("GET https://x.test/users?page=1");
        assert_eq!(d.kv_count(KvList::Params), 1);
        assert_eq!(d.kv_at(KvList::Params, 0, 0), "page");
        assert!(d.set_kv(KvList::Params, 0, 1, "2".into()));
        assert!(d.set_kv(KvList::Params, 1, 0, "q".into()));
        assert!(!d.set_kv(KvList::Params, 0, 2, "x".into()));
        assert_eq!(d.kv_at(KvList::Params, 1, 1), "");
        assert_eq!(d.kv_at(KvList::Params, 7, 0), "");
        let out = httui_core::blocks::serialize_block(&d.block);
        assert!(out.contains("GET https://x.test/users?page=2&q"), "{out}");
        assert_eq!(d.toggle_kv_enabled(KvList::Params, 1), Some(false));
        let out = httui_core::blocks::serialize_block(&d.block);
        assert!(out.contains("\n# &q"), "{out}");
        assert_eq!(d.toggle_kv_enabled(KvList::Params, 1), Some(true));
        assert_eq!(d.toggle_kv_enabled(KvList::Params, 5), None);
    }

    #[test]
    fn a_missing_or_malformed_table_starts_empty() {
        let mut d = http_draft("GET https://x.test");
        d.block.params["headers"] = serde_json::json!("oops");
        assert_eq!(d.kv_count(KvList::Headers), 0);
        assert!(d.kv_rows_mut(KvList::Headers).is_empty());
        d.block.params.as_object_mut().unwrap().remove("params");
        assert!(d.set_kv(KvList::Params, 0, 0, "k".into()));
        assert_eq!(d.kv_count(KvList::Params), 1);
        assert_eq!(KvList::Params.noun(), "param");
        assert_eq!(KvList::Headers.noun(), "header");
    }

    #[test]
    fn every_edit_field_reads_and_writes_its_slot() {
        let mut d = http_draft("GET https://x.test");
        let fields = [
            EditField::HttpUrl,
            EditField::HttpBody,
            EditField::DbQuery,
            EditField::ShellCommand,
            EditField::HttpParamKey(0),
            EditField::HttpParamValue(0),
            EditField::HttpHeaderKey(1),
            EditField::HttpHeaderValue(1),
        ];
        for (i, f) in fields.iter().enumerate() {
            d.set_field(f, format!("v{i}"));
        }
        for (i, f) in fields.iter().enumerate() {
            assert_eq!(d.field(f), format!("v{i}"), "{f:?}");
        }
        assert_eq!(d.kv_count(KvList::Headers), 2, "the table grew to the cell");
        assert_eq!(d.field(&EditField::HttpHeaderKey(0)), "");
    }

    #[test]
    fn string_fields_round_trip() {
        let mut d = http_draft("GET https://x.test");
        d.set_url("https://y.test".into());
        d.set_body("{}".into());
        d.set_query("SELECT 1".into());
        d.set_command("ls".into());
        assert_eq!(
            (d.url(), d.body(), d.query(), d.command()),
            ("https://y.test", "{}", "SELECT 1", "ls")
        );
    }
}
