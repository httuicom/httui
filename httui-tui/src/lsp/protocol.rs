//! JSON shapes exchanged with `httui-lsp`: what the client announces at
//! `initialize`, the document-sync payloads, and decoders for the
//! replies later features consume.

use serde::Deserialize;
use serde_json::{json, Value};

use super::position::{Position, Range};

/// Every token type the client can render. The server registers an
/// `httui.*` kind only when it is announced here and otherwise falls
/// back to the standard type in its slot, so all of them are listed.
pub const TOKEN_TYPES: &[&str] = &[
    "keyword",
    "operator",
    "string",
    "number",
    "boolean",
    "comment",
    "function",
    "variable",
    "parameter",
    "property",
    "type",
    "namespace",
    "punctuation",
    "delimiter",
    "httui.alias",
    "httui.env_var",
    "httui.ref_path",
    "httui.note",
    "httui.http_method",
    "httui.http_header_name",
    "httui.http_header_value",
    "httui.fence_lang",
    "httui.fence_info",
    "httui.sql_keyword",
    "httui.sql_identifier",
    "httui.sql_string",
    "httui.sql_number",
    "httui.sql_comment",
];

pub const TOKEN_MODIFIERS: &[&str] = &[
    "declaration",
    "definition",
    "readonly",
    "static",
    "deprecated",
    "abstract",
    "async",
    "modification",
    "documentation",
    "defaultLibrary",
    "secret",
    "unresolved",
    "inferred",
];

/// `initialize` params. The server parses them strictly: a capability
/// object it can't decode makes it drop every `httui.*` token kind, so
/// each object here carries all the fields the spec marks required.
pub fn initialize_params(root_uri: Option<&str>) -> Value {
    json!({
        "processId": std::process::id(),
        "clientInfo": { "name": "httui-tui", "version": env!("CARGO_PKG_VERSION") },
        "rootUri": root_uri,
        "capabilities": {
            "general": { "positionEncodings": ["utf-16"] },
            "textDocument": {
                "synchronization": {
                    "dynamicRegistration": false,
                    "willSave": false,
                    "willSaveWaitUntil": false,
                    "didSave": false
                },
                "completion": {
                    "dynamicRegistration": false,
                    "completionItem": { "snippetSupport": false },
                    "contextSupport": false
                },
                "hover": {
                    "dynamicRegistration": false,
                    "contentFormat": ["markdown", "plaintext"]
                },
                "references": { "dynamicRegistration": false },
                "publishDiagnostics": {
                    "relatedInformation": false,
                    "versionSupport": true
                },
                "semanticTokens": {
                    "dynamicRegistration": false,
                    "requests": { "full": true },
                    "tokenTypes": TOKEN_TYPES,
                    "tokenModifiers": TOKEN_MODIFIERS,
                    "formats": ["relative"],
                    "overlappingTokenSupport": false,
                    "multilineTokenSupport": false
                }
            },
            "window": { "workDoneProgress": false }
        }
    })
}

pub fn did_open(uri: &str, version: i32, text: &str) -> Value {
    json!({
        "textDocument": { "uri": uri, "languageId": "markdown", "version": version, "text": text }
    })
}

/// Full sync: the server only supports whole-document changes.
pub fn did_change(uri: &str, version: i32, text: &str) -> Value {
    json!({
        "textDocument": { "uri": uri, "version": version },
        "contentChanges": [{ "text": text }]
    })
}

pub fn did_close(uri: &str) -> Value {
    json!({ "textDocument": { "uri": uri } })
}

pub fn text_document_position(uri: &str, pos: Position) -> Value {
    json!({ "textDocument": { "uri": uri }, "position": pos })
}

/// `textDocument/references` at `pos`, the declaration left out.
pub fn reference_params(uri: &str, pos: Position) -> Value {
    json!({
        "textDocument": { "uri": uri },
        "position": pos,
        "context": { "includeDeclaration": false }
    })
}

pub fn text_document(uri: &str) -> Value {
    json!({ "textDocument": { "uri": uri } })
}

/// The semantic-token legend the server registered for this client.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Legend {
    pub token_types: Vec<String>,
    pub token_modifiers: Vec<String>,
}

impl Legend {
    /// From an `initialize` result; empty when the server announces no
    /// semantic tokens.
    pub fn from_initialize(result: &Value) -> Self {
        result
            .pointer("/capabilities/semanticTokensProvider/legend")
            .and_then(|l| serde_json::from_value(l.clone()).ok())
            .unwrap_or_default()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionItem {
    pub label: String,
    /// `CompletionItemKind` number.
    pub kind: Option<u32>,
    pub detail: Option<String>,
    /// Text to insert when it differs from the label.
    pub insert_text: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawCompletionItem {
    label: String,
    #[serde(default)]
    kind: Option<u32>,
    #[serde(default)]
    detail: Option<String>,
    #[serde(default)]
    insert_text: Option<String>,
}

/// A `CompletionItem[]`, a `CompletionList` or `null`.
pub fn parse_completion(result: Value) -> Vec<CompletionItem> {
    let items = match result {
        Value::Array(items) => items,
        Value::Object(mut list) => match list.remove("items") {
            Some(Value::Array(items)) => items,
            _ => Vec::new(),
        },
        _ => Vec::new(),
    };
    items
        .into_iter()
        .filter_map(|v| serde_json::from_value::<RawCompletionItem>(v).ok())
        .map(|r| CompletionItem {
            label: r.label,
            kind: r.kind,
            detail: r.detail,
            insert_text: r.insert_text,
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hover {
    /// Markdown (or plain text) to show.
    pub contents: String,
    pub range: Option<Range>,
}

/// `null`, or a hover whose contents are `MarkupContent`, a
/// `MarkedString` or a list of them.
pub fn parse_hover(result: Value) -> Option<Hover> {
    let mut obj = match result {
        Value::Object(obj) => obj,
        _ => return None,
    };
    let contents = marked_text(obj.remove("contents")?);
    let range = obj
        .remove("range")
        .and_then(|r| serde_json::from_value(r).ok());
    Some(Hover { contents, range })
}

fn marked_text(contents: Value) -> String {
    match contents {
        Value::String(s) => s,
        Value::Array(parts) => parts
            .into_iter()
            .map(marked_text)
            .collect::<Vec<_>>()
            .join("\n\n"),
        Value::Object(mut o) => match (o.remove("value"), o.remove("language")) {
            (Some(Value::String(v)), Some(Value::String(lang))) => {
                format!("```{lang}\n{v}\n```")
            }
            (Some(Value::String(v)), _) => v,
            _ => String::new(),
        },
        _ => String::new(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Location {
    pub uri: String,
    pub range: Range,
}

/// A `Location[]` or `null`; malformed entries are skipped.
pub fn parse_locations(result: Value) -> Vec<Location> {
    match result {
        Value::Array(items) => items
            .into_iter()
            .filter_map(|v| serde_json::from_value(v).ok())
            .collect(),
        _ => Vec::new(),
    }
}

/// One decoded semantic token. `start` and `length` are UTF-16 units,
/// like every LSP column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemanticToken {
    pub line: u32,
    pub start: u32,
    pub length: u32,
    pub token_type: String,
    pub modifiers: Vec<String>,
}

/// Decode a `SemanticTokens` result's relative int stream against the
/// legend. Types outside the legend come out as an empty string.
pub fn parse_semantic_tokens(result: Value, legend: &Legend) -> Vec<SemanticToken> {
    let data: Vec<u32> = result
        .get("data")
        .and_then(|d| serde_json::from_value(d.clone()).ok())
        .unwrap_or_default();
    let mut line = 0u32;
    let mut start = 0u32;
    data.chunks_exact(5)
        .map(|t| {
            if t[0] > 0 {
                line += t[0];
                start = t[1];
            } else {
                start += t[1];
            }
            let token_type = legend
                .token_types
                .get(t[3] as usize)
                .cloned()
                .unwrap_or_default();
            let modifiers = legend
                .token_modifiers
                .iter()
                .enumerate()
                .filter(|(bit, _)| *bit < 32 && t[4] & (1 << bit) != 0)
                .map(|(_, m)| m.clone())
                .collect();
            SemanticToken {
                line,
                start,
                length: t[2],
                token_type,
                modifiers,
            }
        })
        .collect()
}

#[cfg(test)]
#[path = "protocol_tests.rs"]
mod tests;
