use super::*;
use serde_json::json;

#[test]
fn initialize_announces_every_httui_token_kind_the_server_knows() {
    let params = initialize_params(Some("file:///vault"));
    assert_eq!(params["rootUri"], "file:///vault");
    let st = &params["capabilities"]["textDocument"]["semanticTokens"];
    let types: Vec<&str> = st["tokenTypes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    // The kinds `compute_legend` in httui_lsp.ml picks between.
    for kind in [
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
    ] {
        assert!(types.contains(&kind), "{kind}");
    }
    for field in ["requests", "tokenModifiers", "formats"] {
        assert!(!st[field].is_null(), "required field {field}");
    }
    for modifier in ["declaration", "unresolved", "secret"] {
        assert!(TOKEN_MODIFIERS.contains(&modifier));
    }
    assert!(initialize_params(None)["rootUri"].is_null());
}

#[test]
fn sync_payloads_carry_uri_version_and_full_text() {
    assert_eq!(
        did_open("file:///n.md", 3, "# hi\n"),
        json!({"textDocument": {"uri": "file:///n.md", "languageId": "markdown",
            "version": 3, "text": "# hi\n"}})
    );
    assert_eq!(
        did_change("file:///n.md", 4, "x"),
        json!({"textDocument": {"uri": "file:///n.md", "version": 4},
            "contentChanges": [{"text": "x"}]})
    );
    assert_eq!(
        did_close("file:///n.md"),
        json!({"textDocument": {"uri": "file:///n.md"}})
    );
    assert_eq!(
        text_document_position("u", Position::new(1, 2)),
        json!({"textDocument": {"uri": "u"}, "position": {"line": 1, "character": 2}})
    );
    assert_eq!(text_document("u"), json!({"textDocument": {"uri": "u"}}));
}

#[test]
fn legend_comes_from_the_initialize_result() {
    let result = json!({"capabilities": {"semanticTokensProvider": {"legend": {
        "tokenTypes": ["httui.alias", "keyword"], "tokenModifiers": ["unresolved"]}}}});
    let legend = Legend::from_initialize(&result);
    assert_eq!(legend.token_types, ["httui.alias", "keyword"]);
    assert_eq!(legend.token_modifiers, ["unresolved"]);
    assert_eq!(
        Legend::from_initialize(&json!({"capabilities": {}})),
        Legend::default()
    );
}

#[test]
fn completion_accepts_arrays_lists_and_null() {
    let items = parse_completion(json!([
        {"label": "req1", "kind": 6, "detail": "block alias"},
        {"label": "TOKEN", "insertText": "TOKEN}}"},
        {"no_label": true}
    ]));
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].label, "req1");
    assert_eq!(items[0].kind, Some(6));
    assert_eq!(items[0].detail.as_deref(), Some("block alias"));
    assert_eq!(items[1].insert_text.as_deref(), Some("TOKEN}}"));
    let list = parse_completion(json!({"isIncomplete": false, "items": [{"label": "a"}]}));
    assert_eq!(list[0].label, "a");
    assert!(parse_completion(json!({"items": null})).is_empty());
    assert!(parse_completion(Value::Null).is_empty());
}

#[test]
fn hover_reads_markup_marked_strings_and_lists() {
    let h = parse_hover(json!({
        "contents": {"kind": "markdown", "value": "**id**: number"},
        "range": {"start": {"line": 1, "character": 2}, "end": {"line": 1, "character": 8}}
    }))
    .unwrap();
    assert_eq!(h.contents, "**id**: number");
    assert_eq!(h.range.unwrap().end, Position::new(1, 8));
    let h =
        parse_hover(json!({"contents": ["plain", {"language": "json", "value": "{}"}]})).unwrap();
    assert_eq!(h.contents, "plain\n\n```json\n{}\n```");
    assert_eq!(h.range, None);
    assert_eq!(
        parse_hover(json!({"contents": {"kind": "markdown"}}))
            .unwrap()
            .contents,
        ""
    );
    assert_eq!(parse_hover(json!({"contents": 1})).unwrap().contents, "");
    assert!(parse_hover(Value::Null).is_none());
    assert!(parse_hover(json!({"range": null})).is_none());
}

#[test]
fn semantic_tokens_decode_relative_positions_and_modifier_bits() {
    let legend = Legend {
        token_types: vec!["httui.alias".into(), "keyword".into()],
        token_modifiers: vec!["declaration".into(), "unresolved".into()],
    };
    // (line 0, col 3, len 4, alias, declaration), same line +6 cols
    // (keyword, unresolved), next line col 1, unknown type, both bits.
    let data = json!({"data": [0, 3, 4, 0, 1, 0, 6, 2, 1, 2, 1, 1, 5, 9, 3]});
    let tokens = parse_semantic_tokens(data, &legend);
    assert_eq!(tokens.len(), 3);
    assert_eq!(
        tokens[0],
        SemanticToken {
            line: 0,
            start: 3,
            length: 4,
            token_type: "httui.alias".into(),
            modifiers: vec!["declaration".into()],
        }
    );
    assert_eq!((tokens[1].line, tokens[1].start), (0, 9));
    assert_eq!(tokens[1].modifiers, ["unresolved"]);
    assert_eq!((tokens[2].line, tokens[2].start), (1, 1));
    assert_eq!(tokens[2].token_type, "");
    assert_eq!(tokens[2].modifiers, ["declaration", "unresolved"]);
    assert!(parse_semantic_tokens(Value::Null, &legend).is_empty());
}
