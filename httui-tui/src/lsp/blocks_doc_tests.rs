use super::*;

const NOTE: &str = "# Title\n\n\
```http alias=login\n\
POST https://api.test/login?debug=1\n\
Accept: */*\n\
\n\
{\"user\": \"{{USER}}\"}\n\
```\n\n\
```db-postgres alias=q connection=main\n\
SELECT * FROM users WHERE id = {{login.response.body.id}}\n\
```\n\n\
```shell alias=s\n\
echo {{q.response.rows}}\n\
```\n\
tail\n";

fn parsed(text: &str, line_start: usize) -> ParsedBlock {
    httui_core::blocks::parse_blocks(text)
        .into_iter()
        .find(|p| p.line_start == line_start)
        .unwrap()
}

fn slice(doc: &BlocksDoc, field: &EditField) -> String {
    let r = doc.field(field).expect("field has a span");
    let by_chars: String = doc.text.chars().skip(r.start).take(r.len()).collect();
    assert_eq!(doc.field_text(field), Some(by_chars.as_str()), "{field:?}");
    by_chars
}

fn char_at(doc: &BlocksDoc, offset: usize) -> Option<char> {
    doc.text.chars().nth(offset)
}

#[test]
fn an_unedited_block_keeps_the_note_and_spans_each_field() {
    let doc = BlocksDoc::build(NOTE, 2, "http", None, None).unwrap();
    assert_eq!(doc.text, NOTE, "canonical blocks serialize to themselves");
    assert_eq!(slice(&doc, &EditField::HttpUrl), "https://api.test/login");
    assert_eq!(slice(&doc, &EditField::HttpParamKey(0)), "debug");
    assert_eq!(slice(&doc, &EditField::HttpParamValue(0)), "1");
    assert_eq!(slice(&doc, &EditField::HttpHeaderKey(0)), "Accept");
    assert_eq!(slice(&doc, &EditField::HttpHeaderValue(0)), "*/*");
    assert_eq!(
        slice(&doc, &EditField::HttpBody),
        "{\"user\": \"{{USER}}\"}"
    );
    assert_eq!(doc.fields().count(), 6);
    assert_eq!(doc.caret, None);
    let alias = doc.alias.unwrap();
    let name: String = doc.text.chars().skip(alias).take(5).collect();
    assert_eq!(name, "login");
}

#[test]
fn db_and_shell_blocks_span_their_body() {
    let db = BlocksDoc::build(NOTE, 9, "db-postgres", None, None).unwrap();
    assert_eq!(db.text, NOTE);
    assert_eq!(
        slice(&db, &EditField::DbQuery),
        "SELECT * FROM users WHERE id = {{login.response.body.id}}"
    );
    let shell = BlocksDoc::build(NOTE, 13, "shell", None, None).unwrap();
    assert_eq!(
        slice(&shell, &EditField::ShellCommand),
        "echo {{q.response.rows}}"
    );
    assert_eq!(shell.fields().count(), 1);
}

#[test]
fn the_open_field_replaces_its_value_and_places_the_caret() {
    let edit = FieldEdit {
        field: &EditField::HttpHeaderValue(0),
        text: "Bearer {{to",
        caret: 11,
    };
    let doc = BlocksDoc::build(NOTE, 2, "http", None, Some(edit)).unwrap();
    assert!(doc.text.contains("\nAccept: Bearer {{to\n"), "{}", doc.text);
    assert_eq!(slice(&doc, &EditField::HttpHeaderValue(0)), "Bearer {{to");
    let caret = doc.caret.unwrap();
    let before: String = doc.text.chars().take(caret).collect();
    assert!(before.ends_with("Accept: Bearer {{to"), "{before:?}");
    assert_eq!(char_at(&doc, caret), Some('\n'));
}

#[test]
fn a_caret_lands_in_every_kind_of_field() {
    let cases: [(usize, &str, EditField, &str, usize, &str); 5] = [
        (
            2,
            "http",
            EditField::HttpUrl,
            "https://x/{{a",
            13,
            "POST https://x/{{a",
        ),
        (
            2,
            "http",
            EditField::HttpParamValue(0),
            "{{p",
            3,
            "POST https://api.test/login?debug={{p",
        ),
        (
            2,
            "http",
            EditField::HttpBody,
            "{\n  \"k\": {{v",
            12,
            "  \"k\": {{v",
        ),
        (
            9,
            "db-postgres",
            EditField::DbQuery,
            "SELECT se",
            9,
            "SELECT se",
        ),
        (
            13,
            "shell",
            EditField::ShellCommand,
            "ls\necho {{q",
            11,
            "echo {{q",
        ),
    ];
    for (line, kind, field, text, caret, line_head) in cases {
        let edit = FieldEdit {
            field: &field,
            text,
            caret,
        };
        let doc = BlocksDoc::build(NOTE, line, kind, None, Some(edit)).unwrap();
        let at = doc.caret.unwrap_or_else(|| panic!("{field:?}: no caret"));
        let before: String = doc.text.chars().take(at).collect();
        let current_line = before.rsplit('\n').next().unwrap();
        assert_eq!(current_line, line_head, "{field:?}");
        assert_eq!(slice(&doc, &field), text, "{field:?}");
    }
}

#[test]
fn an_empty_field_has_no_span_but_still_a_caret() {
    let edit = FieldEdit {
        field: &EditField::DbQuery,
        text: "",
        caret: 0,
    };
    let doc = BlocksDoc::build(NOTE, 9, "db-postgres", None, Some(edit)).unwrap();
    assert!(doc.field(&EditField::DbQuery).is_none());
    let caret = doc.caret.unwrap();
    let before: String = doc.text.chars().take(caret).collect();
    assert!(before.ends_with("connection=main\n"), "{before:?}");
}

#[test]
fn a_header_row_without_key_is_dropped_with_its_value() {
    let mut draft = parsed(NOTE, 2);
    draft.params["headers"] = serde_json::json!([
        {"key": "", "value": "orphan"},
        {"key": "X-Id", "value": "7"}
    ]);
    let doc = BlocksDoc::build(NOTE, 2, "http", Some(&draft), None).unwrap();
    assert!(!doc.text.contains("orphan"));
    assert!(doc.field(&EditField::HttpHeaderValue(0)).is_none());
    assert_eq!(slice(&doc, &EditField::HttpHeaderValue(1)), "7");
}

#[test]
fn a_draft_shifts_the_lines_after_the_block() {
    let mut draft = parsed(NOTE, 2);
    draft.params["headers"] = serde_json::json!([
        {"key": "Accept", "value": "*/*"},
        {"key": "X-One", "value": "1"},
        {"key": "X-Two", "value": "2"}
    ]);
    let doc = BlocksDoc::build(NOTE, 2, "http", Some(&draft), None).unwrap();
    let shell_line = doc
        .text
        .lines()
        .position(|l| l.starts_with("echo {{q"))
        .unwrap();
    assert_eq!(doc.disk_line(shell_line), 14, "two lines longer than disk");
    assert_eq!(doc.disk_line(3), 3, "inside the block stays put");
    assert_eq!(doc.disk_line(0), 0);
    assert!(doc.text.ends_with("```\ntail\n"));
}

#[test]
fn trailing_newlines_stay_outside_the_span() {
    let edit = FieldEdit {
        field: &EditField::HttpBody,
        text: "{}\n\n",
        caret: 0,
    };
    let doc = BlocksDoc::build(NOTE, 2, "http", None, Some(edit)).unwrap();
    assert_eq!(slice(&doc, &EditField::HttpBody), "{}");
    assert!(doc.text.contains("\n\n{}\n```"), "trimmed like a save");
}

#[test]
fn a_non_canonical_block_is_rewritten_in_place() {
    let note = "intro\r\n```http alias=a\r\nGET  https://x.test\r\n```\r\nafter\r\n";
    let doc = BlocksDoc::build(note, 1, "http", None, None).unwrap();
    assert_eq!(
        doc.text,
        "intro\r\n```http alias=a\nGET https://x.test\n```\nafter\r\n"
    );
    assert_eq!(slice(&doc, &EditField::HttpUrl), "https://x.test");
}

#[test]
fn an_unterminated_block_runs_to_the_end() {
    let note = "```shell\nls";
    let doc = BlocksDoc::build(note, 0, "shell", None, None).unwrap();
    assert_eq!(doc.text, "```shell\nls\n```");
    assert_eq!(doc.alias, None, "no alias in the fence");
    assert_eq!(slice(&doc, &EditField::ShellCommand), "ls");
}

#[test]
fn missing_blocks_and_marker_text_build_nothing() {
    assert!(BlocksDoc::build(NOTE, 3, "http", None, None).is_none());
    assert!(BlocksDoc::build(NOTE, 2, "shell", None, None).is_none());
    let edit = FieldEdit {
        field: &EditField::HttpUrl,
        text: "https://x/\u{F0001}",
        caret: 0,
    };
    assert!(BlocksDoc::build(NOTE, 2, "http", None, Some(edit)).is_none());
}

#[test]
fn other_block_kinds_have_no_fields() {
    let mut draft = parsed(NOTE, 2);
    draft.block_type = "json".into();
    let plain = BlockDraft {
        file_path: Default::default(),
        block_line_start: 2,
        block: draft,
    };
    assert!(fields_of(&plain).is_empty());
}

#[test]
fn stray_markers_are_ignored_when_stripping() {
    let s = strip("a\u{F0004}b\u{F0001}c\u{F0000}", 1);
    assert_eq!(s.text, "abc");
    assert_eq!(s.spans, vec![None], "close before open");
    let a = Span {
        chars: 1..2,
        bytes: 1..3,
    };
    assert_eq!(
        a.shifted(10, 20),
        Span {
            chars: 11..12,
            bytes: 21..23
        }
    );
    assert_eq!(line_bytes("ab", 5, 9), (2, 2));
}
