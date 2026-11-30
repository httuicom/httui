//! Diagnostics published by the server, per document.

use std::collections::HashMap;

use serde::Deserialize;
use serde_json::Value;

use super::position::{Position, Range};

/// LSP severities; lower is more severe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Error = 1,
    Warning = 2,
    Information = 3,
    Hint = 4,
}

impl Severity {
    fn from_lsp(n: Option<u8>) -> Self {
        match n {
            Some(2) => Self::Warning,
            Some(3) => Self::Information,
            Some(4) => Self::Hint,
            // The spec leaves a missing severity to the client.
            _ => Self::Error,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub range: Range,
    pub severity: Severity,
    pub message: String,
    pub source: Option<String>,
}

/// One `textDocument/publishDiagnostics`, decoded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Published {
    pub uri: String,
    pub version: Option<i32>,
    pub diagnostics: Vec<Diagnostic>,
}

#[derive(Deserialize)]
struct RawParams {
    uri: String,
    #[serde(default)]
    version: Option<i32>,
    diagnostics: Vec<RawDiagnostic>,
}

#[derive(Deserialize)]
struct RawDiagnostic {
    range: Range,
    #[serde(default)]
    severity: Option<u8>,
    message: Value,
    #[serde(default)]
    source: Option<String>,
}

impl Published {
    pub fn parse(params: Value) -> Option<Self> {
        let raw: RawParams = serde_json::from_value(params).ok()?;
        let diagnostics = raw
            .diagnostics
            .into_iter()
            .map(|d| Diagnostic {
                range: d.range,
                severity: Severity::from_lsp(d.severity),
                message: message_text(d.message),
                source: d.source,
            })
            .collect();
        Some(Self {
            uri: raw.uri,
            version: raw.version,
            diagnostics,
        })
    }
}

/// `message` is a string, or a `MarkupContent` in LSP 3.18.
fn message_text(message: Value) -> String {
    match message {
        Value::String(s) => s,
        Value::Object(mut o) => match o.remove("value") {
            Some(Value::String(s)) => s,
            _ => String::new(),
        },
        other => other.to_string(),
    }
}

/// Diagnostics of a document and the document version they describe.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DocDiagnostics {
    pub version: Option<i32>,
    pub items: Vec<Diagnostic>,
}

#[derive(Debug, Default)]
pub struct DiagnosticsStore {
    by_uri: HashMap<String, DocDiagnostics>,
}

impl DiagnosticsStore {
    /// Replace a document's diagnostics, as each publish does.
    pub fn publish(&mut self, uri: String, version: Option<i32>, items: Vec<Diagnostic>) {
        self.by_uri.insert(uri, DocDiagnostics { version, items });
    }

    pub fn get(&self, uri: &str) -> Option<&DocDiagnostics> {
        self.by_uri.get(uri)
    }

    pub fn remove(&mut self, uri: &str) {
        self.by_uri.remove(uri);
    }

    pub fn clear(&mut self) {
        self.by_uri.clear();
    }

    /// The most severe diagnostic whose range holds `pos`; among equals,
    /// the one starting last (the innermost).
    pub fn at(&self, uri: &str, pos: Position) -> Option<&Diagnostic> {
        self.by_uri
            .get(uri)?
            .items
            .iter()
            .filter(|d| d.range.contains(pos))
            .min_by(|a, b| {
                a.severity
                    .cmp(&b.severity)
                    .then(b.range.start.cmp(&a.range.start))
            })
    }

    /// Diagnostics touching `line`, in published order.
    pub fn on_line(&self, uri: &str, line: u32) -> Vec<&Diagnostic> {
        self.by_uri.get(uri).map_or_else(Vec::new, |doc| {
            doc.items
                .iter()
                .filter(|d| d.range.start.line <= line && line <= d.range.end.line)
                .collect()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn diag(sl: u32, sc: u32, el: u32, ec: u32, severity: Severity, msg: &str) -> Diagnostic {
        Diagnostic {
            range: Range {
                start: Position::new(sl, sc),
                end: Position::new(el, ec),
            },
            severity,
            message: msg.into(),
            source: None,
        }
    }

    #[test]
    fn parses_the_servers_publish_shape() {
        let params = json!({
            "uri": "file:///v/n.md",
            "diagnostics": [{
                "range": {"start": {"line": 2, "character": 4}, "end": {"line": 2, "character": 9}},
                "severity": 2,
                "source": "httui",
                "message": "unknown alias `foo`"
            }, {
                "range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 1}},
                "message": {"kind": "markdown", "value": "boom"}
            }]
        });
        let p = Published::parse(params).unwrap();
        assert_eq!(p.uri, "file:///v/n.md");
        assert_eq!(p.version, None);
        assert_eq!(p.diagnostics[0].severity, Severity::Warning);
        assert_eq!(p.diagnostics[0].source.as_deref(), Some("httui"));
        assert_eq!(p.diagnostics[0].message, "unknown alias `foo`");
        assert_eq!(p.diagnostics[1].severity, Severity::Error);
        assert_eq!(p.diagnostics[1].message, "boom");
    }

    #[test]
    fn rejects_malformed_params_and_keeps_odd_messages() {
        assert!(Published::parse(json!({"uri": 1})).is_none());
        let p = Published::parse(json!({
            "uri": "u", "version": 3,
            "diagnostics": [{"range": {"start": {"line": 0, "character": 0},
                "end": {"line": 0, "character": 0}}, "severity": 4, "message": 7}]
        }))
        .unwrap();
        assert_eq!(p.version, Some(3));
        assert_eq!(p.diagnostics[0].severity, Severity::Hint);
        assert_eq!(p.diagnostics[0].message, "7");
        assert_eq!(message_text(json!({"kind": "plaintext"})), "");
        assert_eq!(Severity::from_lsp(Some(3)), Severity::Information);
    }

    #[test]
    fn lookup_prefers_severity_then_the_innermost_range() {
        let mut store = DiagnosticsStore::default();
        store.publish(
            "u".into(),
            Some(4),
            vec![
                diag(1, 0, 1, 20, Severity::Warning, "outer warning"),
                diag(1, 5, 1, 8, Severity::Warning, "inner warning"),
                diag(3, 0, 3, 2, Severity::Error, "error"),
                diag(3, 0, 3, 4, Severity::Hint, "hint"),
            ],
        );
        assert_eq!(store.get("u").unwrap().version, Some(4));
        assert_eq!(
            store.at("u", Position::new(1, 6)).unwrap().message,
            "inner warning"
        );
        assert_eq!(
            store.at("u", Position::new(1, 12)).unwrap().message,
            "outer warning"
        );
        assert_eq!(store.at("u", Position::new(3, 1)).unwrap().message, "error");
        assert_eq!(store.at("u", Position::new(3, 3)).unwrap().message, "hint");
        assert!(store.at("u", Position::new(2, 0)).is_none());
        assert!(store.at("other", Position::new(1, 6)).is_none());
    }

    #[test]
    fn line_query_includes_multi_line_ranges() {
        let mut store = DiagnosticsStore::default();
        store.publish(
            "u".into(),
            None,
            vec![
                diag(0, 0, 2, 1, Severity::Error, "spans"),
                diag(1, 0, 1, 1, Severity::Error, "one"),
            ],
        );
        let msgs: Vec<_> = store
            .on_line("u", 1)
            .iter()
            .map(|d| d.message.as_str())
            .collect();
        assert_eq!(msgs, ["spans", "one"]);
        assert_eq!(store.on_line("u", 3).len(), 0);
        assert_eq!(store.on_line("missing", 0).len(), 0);
    }

    #[test]
    fn publish_replaces_and_remove_and_clear_drop() {
        let mut store = DiagnosticsStore::default();
        store.publish(
            "a".into(),
            Some(1),
            vec![diag(0, 0, 0, 1, Severity::Error, "x")],
        );
        store.publish("a".into(), Some(2), Vec::new());
        assert_eq!(store.get("a").unwrap().items.len(), 0);
        store.publish("b".into(), None, Vec::new());
        store.remove("a");
        assert!(store.get("a").is_none());
        store.clear();
        assert!(store.get("b").is_none());
    }
}
