//! When the host asks the fake server for semantic tokens: once per
//! synced version, on the tick after a change, and again after
//! `httui/refresh`.

use std::time::Duration;

use serde_json::Value;

use super::harness::Harness;
use super::*;

const TOKENS: &str = "textDocument/semanticTokens/full";

fn token_requests(log: &[Value]) -> usize {
    log.iter().filter(|m| m["method"] == TOKENS).count()
}

#[tokio::test(flavor = "multi_thread")]
async fn tokens_follow_open_change_and_refresh() {
    let mut h = Harness::ready(&[("note.md", "{{req}}\n")]).await;
    let uri = h.uri("note.md");
    h.pump_until(|app| {
        app.lsp
            .results()
            .semantic_tokens
            .get(&uri)
            .is_some_and(|t| t.version == 1)
    })
    .await;
    h.server.wait_for(|m| token_requests(m) == 1).await;

    h.idle(Duration::from_millis(80)).await;
    assert_eq!(
        token_requests(&h.server.received()),
        1,
        "an unchanged note is not asked again"
    );

    h.edit("Z");
    h.pump_until(|app| app.lsp.results().semantic_tokens[&uri].version == 2)
        .await;
    h.server.wait_for(|m| token_requests(m) == 2).await;

    h.app.lsp.refresh_handle().notify();
    h.pump_until(|app| app.lsp.refreshes_seen == 1).await;
    let log = h.server.wait_for(|m| token_requests(m) == 3).await;
    let refresh = log.iter().position(|m| m["method"] == "httui/refresh");
    let third = log
        .iter()
        .enumerate()
        .filter(|(_, m)| m["method"] == TOKENS)
        .nth(2)
        .map(|(i, _)| i);
    assert!(
        refresh.is_some() && refresh < third,
        "asked after the refresh went out: {log:#?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_token_reply_that_lost_the_race_with_an_edit_is_kept_for_its_version() {
    let mut h = Harness::ready(&[("note.md", "abc\n")]).await;
    let uri = h.uri("note.md");
    h.app.lsp.semantic_tokens_full(&uri).unwrap();
    h.edit("Z");
    h.pump_reply_of(RequestKind::SemanticTokens).await;
    let stored = &h.app.lsp.results().semantic_tokens[&uri];
    assert_eq!(stored.version, 1, "older than the document, still mappable");
    assert_eq!(h.app.lsp.doc(&uri).unwrap().version, 2);
    assert_eq!(h.app.lsp.text_at(&uri, 1).unwrap().text(), "abc\n");
}

#[test]
fn no_server_no_requests() {
    let mut host = LspHost::default();
    host.record_text("u", 1, "x");
    host.request_stale_tokens();
    assert!(host.tokens_asked.is_empty());
}
