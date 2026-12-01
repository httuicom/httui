//! Ref resolution at run time: named refs read the `{response, status}`
//! envelope (HTTP, DB) or the result itself (shell), and `$prev` names
//! the closest aliased block above with its result as the root.

use std::collections::HashMap;

use serde_json::{json, Value};

use super::{resolve_block_refs, resolve_one_ref};
use crate::buffer::{Document, Segment};
use crate::commands::http::refs::resolve_text_refs;
use crate::commands::xref::RefScope;

/// The note's segments, each block's cache set from `results` in
/// block order (`None` leaves a block unrun).
fn segments(md: &str, results: &[Option<Value>]) -> Vec<Segment> {
    let mut doc = Document::from_markdown(md).unwrap();
    let blocks: Vec<usize> = block_indices(doc.segments());
    for (idx, result) in blocks.iter().zip(results) {
        doc.block_at_mut(*idx).unwrap().cached_result = result.clone();
    }
    doc.segments().to_vec()
}

fn block_indices(segments: &[Segment]) -> Vec<usize> {
    segments
        .iter()
        .enumerate()
        .filter_map(|(i, s)| matches!(s, Segment::Block(_)).then_some(i))
        .collect()
}

fn last_block(segments: &[Segment]) -> usize {
    *block_indices(segments).last().unwrap()
}

fn resolve(segments: &[Segment], inner: &str) -> Result<Value, String> {
    resolve_one_ref(
        &RefScope::local(segments, last_block(segments), &HashMap::new()),
        inner,
    )
}

const HTTP_NOTE: &str = "```http alias=req\nGET /a\n```\n\n```http alias=use\nGET /b\n```\n";

fn http_result() -> Value {
    json!({ "status": 200, "body": { "id": 7, "tags": ["a", "b"] } })
}

fn db_result(rows: Value) -> Value {
    json!({
        "results": [{ "kind": "select", "columns": [], "rows": rows, "has_more": false }],
        "messages": [],
        "stats": { "elapsed_ms": 3 }
    })
}

#[test]
fn http_refs_go_through_response() {
    let segs = segments(HTTP_NOTE, &[Some(http_result())]);
    assert_eq!(resolve(&segs, "req.response.body.id"), Ok(json!(7)));
    assert_eq!(resolve(&segs, "req.response.status"), Ok(json!(200)));
    assert_eq!(resolve(&segs, "req.response.body.tags.1"), Ok(json!("b")));
}

#[test]
fn http_short_form_names_the_fix() {
    let segs = segments(HTTP_NOTE, &[Some(http_result())]);
    assert_eq!(
        resolve(&segs, "req.body.id"),
        Err("`{{req.body.id}}` needs `response`: use `{{req.response.body.id}}`".into())
    );
    assert_eq!(
        resolve(&segs, "req.status"),
        Err("`{{req.status}}` needs `response`: use `{{req.response.status}}`".into())
    );
}

#[test]
fn http_text_substitution_rejects_the_short_form() {
    let segs = segments(HTTP_NOTE, &[Some(http_result())]);
    let at = last_block(&segs);
    let env = HashMap::new();
    let ok = resolve_text_refs(
        "/users/{{req.response.body.id}}",
        &RefScope::local(&segs, at, &env),
    );
    assert_eq!(ok.as_deref(), Ok("/users/7"));
    let err = resolve_text_refs(
        "/users/{{ req.body.id }}",
        &RefScope::local(&segs, at, &env),
    )
    .unwrap_err();
    assert!(err.contains("use `{{req.response.body.id}}`"), "{err}");
}

#[test]
fn a_bare_alias_keeps_its_meaning() {
    let segs = segments(HTTP_NOTE, &[Some(http_result())]);
    assert!(resolve(&segs, "req").unwrap_err().contains("non-scalar"));
    let segs = segments(HTTP_NOTE, &[Some(json!("plain"))]);
    assert_eq!(resolve(&segs, "req"), Ok(json!("plain")));
}

#[test]
fn db_refs_go_through_response_and_its_view() {
    let md = "```db-sqlite alias=q\nSELECT 1\n```\n\n```db-sqlite alias=use\nSELECT 2\n```\n";
    let segs = segments(md, &[Some(db_result(json!([{ "id": 9 }])))]);
    assert_eq!(resolve(&segs, "q.response.id"), Ok(json!(9)));
    assert_eq!(resolve(&segs, "q.response.0.rows.0.id"), Ok(json!(9)));
    assert_eq!(
        resolve(&segs, "q.response.results.0.rows.0.id"),
        Ok(json!(9))
    );
    let err = resolve(&segs, "q.results.0.rows.0.id").unwrap_err();
    assert_eq!(
        err,
        "`{{q.results.0.rows.0.id}}` needs `response`: use `{{q.response.results.0.rows.0.id}}`"
    );
    let (sql, binds) = resolve_block_refs(
        &RefScope::local(&segs, last_block(&segs), &HashMap::new()),
        "SELECT {{q.response.id}}",
    )
    .unwrap();
    assert_eq!((sql.as_str(), binds), ("SELECT ?", vec![json!(9)]));
    let err = resolve_block_refs(
        &RefScope::local(&segs, last_block(&segs), &HashMap::new()),
        "SELECT {{q.id}}",
    )
    .unwrap_err();
    assert!(err.contains("use `{{q.response.id}}`"), "{err}");
}

#[test]
fn shell_refs_read_the_result_directly() {
    let md = "```shell alias=sh cwd=.\necho hi\n```\n\n```http alias=use\nGET /b\n```\n";
    let result = json!({ "stdout": "hi\n", "exit_code": 0 });
    let segs = segments(md, &[Some(result)]);
    assert_eq!(resolve(&segs, "sh.stdout"), Ok(json!("hi\n")));
    assert_eq!(resolve(&segs, "sh.response.stdout"), Ok(json!("hi\n")));
    assert_eq!(resolve(&segs, "sh.exit_code"), Ok(json!(0)));
    // A result that has a `response` field keeps it.
    let segs = segments(md, &[Some(json!({ "response": "own", "stdout": "x" }))]);
    assert_eq!(resolve(&segs, "sh.response"), Ok(json!("own")));
}

const PREV_NOTE: &str = "\
```http alias=first
GET /a
```

```http
GET /anonymous
```

```mermaid alias=diagram
graph TD
```

```http alias=use
GET /b
```
";

#[test]
fn prev_roots_at_the_closest_aliased_block_above() {
    let segs = segments(PREV_NOTE, &[Some(http_result()), Some(json!({ "x": 1 }))]);
    assert_eq!(resolve(&segs, "$prev.body.id"), Ok(json!(7)));
    assert_eq!(resolve(&segs, "$prev.status"), Ok(json!(200)));
    let err = resolve(&segs, "$prev.response.body.id").unwrap_err();
    assert!(
        err.contains("path `response` not found in `$prev`"),
        "{err}"
    );
}

#[test]
fn prev_uses_the_db_view_and_reads_shell_results_directly() {
    let md = "```db-sqlite alias=q\nSELECT 1\n```\n\n```http alias=use\nGET /b\n```\n";
    let segs = segments(md, &[Some(db_result(json!([{ "id": 4 }])))]);
    assert_eq!(resolve(&segs, "$prev.id"), Ok(json!(4)));
    assert_eq!(resolve(&segs, "$prev.0.rows.0.id"), Ok(json!(4)));
    assert_eq!(resolve(&segs, "$prev.stats.elapsed_ms"), Ok(json!(3)));

    let md = "```shell alias=sh cwd=.\necho hi\n```\n\n```http alias=use\nGET /b\n```\n";
    let segs = segments(md, &[Some(json!({ "stdout": "hi\n" }))]);
    assert_eq!(resolve(&segs, "$prev.stdout"), Ok(json!("hi\n")));
    assert_eq!(resolve(&segs, "$prev.response.stdout"), Ok(json!("hi\n")));
}

#[test]
fn prev_without_a_block_or_a_run_says_why() {
    let segs = segments("```http alias=use\nGET /b\n```\n", &[]);
    let err = resolve(&segs, "$prev.body").unwrap_err();
    assert!(err.contains("needs an aliased block above"), "{err}");
    let segs = segments(HTTP_NOTE, &[None]);
    assert_eq!(
        resolve(&segs, "$prev.body"),
        Err("previous block `req` hasn't run yet — execute it first".into())
    );
}
