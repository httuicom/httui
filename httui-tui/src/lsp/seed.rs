//! Seed the host's stores without a server, so render tests can paint
//! tokens and diagnostics they chose.

use super::diagnostics::Diagnostic;
use super::host::LspHost;
use super::position::Range;
use super::protocol::SemanticToken;
use super::requests::Stamped;

impl LspHost {
    /// The server has `text` for `uri` at `version`.
    pub(crate) fn seed_text(&mut self, uri: &str, version: i32, text: &str) {
        self.record_text(uri, version, text);
    }

    /// Tokens the server sent for `uri` at `version`.
    pub(crate) fn seed_tokens(&mut self, uri: &str, version: i32, tokens: Vec<SemanticToken>) {
        let stamped = Stamped {
            ticket: 0,
            uri: uri.to_string(),
            version,
            value: tokens,
        };
        self.results
            .semantic_tokens
            .insert(uri.to_string(), stamped);
    }

    /// Reference ranges the server sent for `uri` at `version`, about
    /// the alias the document shows now.
    pub(crate) fn seed_references(&mut self, uri: &str, version: i32, ranges: Vec<Range>) {
        let stamped = Stamped {
            ticket: 0,
            uri: uri.to_string(),
            version,
            value: ranges,
        };
        let anchor = *self.reference_anchors.entry(uri.to_string()).or_insert(0);
        self.results
            .references
            .insert(uri.to_string(), (anchor, stamped));
    }

    /// The document `uri` now shows the alias at char `at`.
    pub(crate) fn seed_reference_anchor(&mut self, uri: &str, at: usize) {
        self.reference_anchors.insert(uri.to_string(), at);
    }

    /// Diagnostics the server published for `uri` at `version`.
    pub(crate) fn seed_diagnostics(&mut self, uri: &str, version: i32, items: Vec<Diagnostic>) {
        self.diagnostics
            .publish(uri.to_string(), Some(version), items);
    }
}
