//! `textDocument/rename` of a block alias: the edits for its declaration
//! and every ref that resolves to it, over a text the caller holds.

use std::ops::Range;
use std::time::Duration;

use serde::Deserialize;
use serde_json::{json, Value};

use super::host::LspHost;
use super::position::{LineIndex, Position};
use super::protocol;

/// Long enough for the server to scan a note, short enough that a hung
/// server doesn't freeze the UI for long: the caller waits on it.
const RENAME_TIMEOUT: Duration = Duration::from_secs(3);

/// Replace chars `range` of the text the rename was asked about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharEdit {
    pub range: Range<usize>,
    pub new_text: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TextEdit {
    range: super::Range,
    new_text: String,
}

impl LspHost {
    /// The server's edits renaming the alias at char `offset` of `text`
    /// to `new_name`. `text` goes out as its own short-lived document
    /// under `<note_uri>#rename`, so the edits describe exactly that
    /// text whatever the panes show (the server reads results and
    /// environments by path, which the fragment keeps). `None` while no
    /// server is ready, or when it answers with no edit or not in time.
    pub fn rename_alias(
        &self,
        note_uri: &str,
        text: &str,
        offset: usize,
        new_name: &str,
    ) -> Option<Vec<CharEdit>> {
        let client = self.ready_client()?.clone();
        let uri = format!("{note_uri}#rename");
        let index = LineIndex::new(text);
        let params = rename_params(&uri, index.position_of(offset), new_name);
        client
            .notify("textDocument/didOpen", protocol::did_open(&uri, 1, text))
            .ok()?;
        let reply = tokio::task::block_in_place(|| {
            tokio::runtime::Handle::current().block_on(tokio::time::timeout(
                RENAME_TIMEOUT,
                client.request("textDocument/rename", params),
            ))
        });
        let _ = client.notify("textDocument/didClose", protocol::did_close(&uri));
        let edits = parse_workspace_edit(reply.ok()?.ok()?, &uri)?;
        Some(
            edits
                .into_iter()
                .map(|e| CharEdit {
                    range: index.offset_of(e.range.start)..index.offset_of(e.range.end),
                    new_text: e.new_text,
                })
                .collect(),
        )
    }
}

fn rename_params(uri: &str, pos: Position, new_name: &str) -> Value {
    json!({ "textDocument": { "uri": uri }, "position": pos, "newName": new_name })
}

/// The edits a `WorkspaceEdit` makes to `uri`, from `changes` or
/// `documentChanges`. `None` for a `null` reply or one without either.
fn parse_workspace_edit(result: Value, uri: &str) -> Option<Vec<TextEdit>> {
    let edits = if let Some(changes) = result.get("changes") {
        changes
            .get(uri)
            .cloned()
            .unwrap_or(Value::Array(Vec::new()))
    } else {
        let docs = result.get("documentChanges")?.as_array()?;
        let mine = docs.iter().filter(|d| d["textDocument"]["uri"] == uri);
        Value::Array(
            mine.flat_map(|d| d["edits"].as_array().cloned().unwrap_or_default())
                .collect(),
        )
    };
    serde_json::from_value(edits).ok()
}

/// Char offset of the alias value in an opening fence line, when it
/// holds an `alias=<alias>` token.
pub fn alias_offset(fence_line: &str, alias: &str) -> Option<usize> {
    let token = format!("alias={alias}");
    let mut chars = 0;
    for word in fence_line.split(' ') {
        if word.trim_end() == token {
            return Some(chars + "alias=".len());
        }
        chars += word.chars().count() + 1;
    }
    None
}

/// The edits outside `declaration` that replace exactly `old`: the refs
/// a rename carries along. The declaration is left to the caller, which
/// rewrites the fence itself.
pub fn ref_edits(
    text: &str,
    edits: Vec<CharEdit>,
    declaration: &Range<usize>,
    old: &str,
) -> Vec<CharEdit> {
    edits
        .into_iter()
        .filter(|e| !declaration.contains(&e.range.start))
        .filter(|e| {
            let replaced: String = text
                .chars()
                .skip(e.range.start)
                .take(e.range.len())
                .collect();
            replaced == old
        })
        .collect()
}

/// `text` with `edits` applied; they must not overlap.
pub fn apply_edits(text: &str, mut edits: Vec<CharEdit>) -> String {
    edits.sort_by_key(|e| std::cmp::Reverse(e.range.start));
    let mut chars: Vec<char> = text.chars().collect();
    for e in edits {
        let end = e.range.end.min(chars.len());
        let start = e.range.start.min(end);
        chars.splice(start..end, e.new_text.chars());
    }
    chars.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(range: Range<usize>, new_text: &str) -> CharEdit {
        CharEdit {
            range,
            new_text: new_text.into(),
        }
    }

    #[test]
    fn the_alias_is_found_by_its_token() {
        assert_eq!(alias_offset("```http alias=req timeout=5", "req"), Some(14));
        assert_eq!(
            alias_offset("```db-sqlite connection=c alias=q", "q"),
            Some(32)
        );
        assert_eq!(alias_offset("```http alias=req2", "req"), None);
        assert_eq!(alias_offset("```http", "req"), None);
    }

    #[test]
    fn workspace_edits_come_from_changes_or_document_changes() {
        let range =
            json!({"start": {"line": 1, "character": 2}, "end": {"line": 1, "character": 5}});
        let changes = json!({"changes": {"u": [{"range": range, "newText": "b"}], "other": []}});
        let got = parse_workspace_edit(changes, "u").unwrap();
        assert_eq!((got.len(), got[0].new_text.as_str()), (1, "b"));
        assert_eq!(got[0].range.start, Position::new(1, 2));
        let docs = json!({"documentChanges": [
            {"textDocument": {"uri": "x"}, "edits": [{"range": range, "newText": "no"}]},
            {"textDocument": {"uri": "u"}, "edits": [{"range": range, "newText": "c"}]}
        ]});
        let got = parse_workspace_edit(docs, "u").unwrap();
        assert_eq!(got[0].new_text, "c");
        assert!(parse_workspace_edit(Value::Null, "u").is_none());
        assert!(parse_workspace_edit(json!({"changes": {}}), "u")
            .unwrap()
            .is_empty());
    }

    #[test]
    fn ref_edits_skip_the_declaration_and_misplaced_ranges() {
        let text = "a=old x {{old.r}} {{olx.r}}";
        let edits = vec![edit(2..5, "new"), edit(10..13, "new"), edit(20..23, "new")];
        let kept = ref_edits(text, edits, &(0..8), "old");
        assert_eq!(kept, vec![edit(10..13, "new")]);
    }

    #[test]
    fn edits_apply_back_to_front_over_chars() {
        let text = "é {{a.x}} {{a.y}}";
        let out = apply_edits(text, vec![edit(4..5, "bb"), edit(12..13, "bb")]);
        assert_eq!(out, "é {{bb.x}} {{bb.y}}");
    }

    #[test]
    fn no_server_means_no_rename() {
        let host = LspHost::default();
        assert_eq!(host.rename_alias("file:///n.md", "x", 0, "y"), None);
    }
}
