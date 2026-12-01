use super::*;

#[test]
fn multiline_edit_pans_to_keep_caret_visible() {
    use ratatui::backend::{Backend, TestBackend};
    use ratatui::Terminal;
    let sql = format!("SELECT {} AS TAILCOL", "x".repeat(60));
    let mut doc = crate::buffer::Document::from_markdown(&format!("{sql}\n")).unwrap();
    // Caret on the line's last char → the stateless pan must bring
    // the tail into a 40-col region.
    doc.set_cursor(crate::buffer::Cursor::InProse {
        segment_idx: 0,
        offset: sql.chars().count() - 1,
    });
    let mut pane = crate::pane::Pane::empty();
    pane.block_edit = Some(Box::new(crate::app::RegionEdit {
        field: EditField::DbQuery,
        input: crate::app::TextInput {
            doc,
            sub_mode: crate::app::EditSubMode::Insert,
        },
    }));
    let backend = TestBackend::new(40, 4);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal
        .draw(|f| {
            render_multiline_region(
                f,
                Rect::new(0, 0, 40, 4),
                EditField::DbQuery,
                &FieldMarks::default(),
                "",
                "(no query)",
                &pane,
                None,
            );
        })
        .unwrap();
    let cur = terminal.backend_mut().get_cursor_position().unwrap();
    let buf = terminal.backend().buffer().clone();
    let text: String = (0..4)
        .flat_map(|y| (0..40).map(move |x| (x, y)))
        .map(|(x, y)| buf.cell((x, y)).unwrap().symbol().to_string())
        .collect();
    assert!(text.contains("TAILCOL"), "tail visible under pan: {text:?}");
    assert!(cur.x < 40, "caret inside the region, got {}", cur.x);
}

#[test]
fn multiline_edit_scrolls_vertically_to_the_caret_row() {
    use ratatui::backend::{Backend, TestBackend};
    use ratatui::Terminal;
    // 30-line body, caret on the last line — a 4-row region must
    // scroll down to show it instead of clipping at the top.
    let body: String = (0..29).map(|i| format!("line{i}\n")).collect::<String>() + "SELECT TAILROW";
    let mut doc = crate::buffer::Document::from_markdown(&format!("{body}\n")).unwrap();
    doc.set_cursor(crate::buffer::Cursor::InProse {
        segment_idx: 0,
        offset: body.chars().count() - 1,
    });
    let mut pane = crate::pane::Pane::empty();
    pane.block_edit = Some(Box::new(crate::app::RegionEdit {
        field: EditField::DbQuery,
        input: crate::app::TextInput {
            doc,
            sub_mode: crate::app::EditSubMode::Insert,
        },
    }));
    let backend = TestBackend::new(40, 4);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal
        .draw(|f| {
            render_multiline_region(
                f,
                Rect::new(0, 0, 40, 4),
                EditField::DbQuery,
                &FieldMarks::default(),
                "",
                "(no query)",
                &pane,
                None,
            );
        })
        .unwrap();
    let cur = terminal.backend_mut().get_cursor_position().unwrap();
    let buf = terminal.backend().buffer().clone();
    let text: String = (0..4)
        .flat_map(|y| (0..40).map(move |x| (x, y)))
        .map(|(x, y)| buf.cell((x, y)).unwrap().symbol().to_string())
        .collect();
    assert!(text.contains("TAILROW"), "last line visible: {text:?}");
    assert!(!text.contains("line0"), "top scrolled off: {text:?}");
    assert!(cur.y < 4, "caret row inside the region, got {}", cur.y);
}

#[test]
fn multiline_fields_take_the_server_marks_and_placeholders_stay_plain() {
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;
    const URI: &str = "file:///v/n.md#blocks";
    let note = "```http alias=a\nPOST https://x\n\n{\n  \"k\": {{a.b}}\n}\n```\n";
    let doc = crate::lsp::blocks_doc::BlocksDoc::build(note, 0, "http", None, None).unwrap();
    let mut lsp = crate::lsp::LspHost::default();
    lsp.seed_text(URI, 1, &doc.text);
    lsp.seed_tokens(
        URI,
        1,
        vec![crate::lsp::SemanticToken {
            line: 4,
            start: 9,
            length: 1,
            token_type: "httui.alias".into(),
            modifiers: Vec::new(),
        }],
    );
    let marks = FieldMarks::of(&doc, URI, &lsp);
    let pane = crate::pane::Pane::empty();
    let paint = |body: &str| {
        let mut terminal = Terminal::new(TestBackend::new(30, 4)).unwrap();
        terminal
            .draw(|f| {
                render_multiline_region(
                    f,
                    Rect::new(0, 0, 30, 4),
                    EditField::HttpBody,
                    &marks,
                    body,
                    "(no body)",
                    &pane,
                    None,
                );
            })
            .unwrap();
        terminal.backend().buffer().clone()
    };
    let buf = paint("{\n  \"k\": {{a.b}}\n}");
    assert_eq!(buf.cell((9, 1)).unwrap().symbol(), "a");
    assert_eq!(
        buf.cell((9, 1)).unwrap().fg,
        crate::ui::palette::syntax_variable()
    );
    assert_eq!(buf.cell((10, 1)).unwrap().fg, ratatui::style::Color::Reset);
    let empty = paint("");
    assert_eq!(empty.cell((0, 0)).unwrap().symbol(), "(");
    assert_eq!(empty.cell((0, 0)).unwrap().fg, ratatui::style::Color::Reset);
}

#[test]
fn multiline_nav_mode_renders_unpanned() {
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;
    let pane = crate::pane::Pane::empty();
    let backend = TestBackend::new(40, 3);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal
        .draw(|f| {
            render_multiline_region(
                f,
                Rect::new(0, 0, 40, 3),
                EditField::DbQuery,
                &FieldMarks::default(),
                "SELECT HEADCOL FROM t",
                "(no query)",
                &pane,
                None,
            );
        })
        .unwrap();
    let buf = terminal.backend().buffer().clone();
    let text: String = (0..3)
        .flat_map(|y| (0..40).map(move |x| (x, y)))
        .map(|(x, y)| buf.cell((x, y)).unwrap().symbol().to_string())
        .collect();
    assert!(text.contains("HEADCOL"), "NAV stays unpanned: {text:?}");
}

#[test]
fn windowed_counts_the_chars_it_skips() {
    assert_eq!(windowed("abcdefghij", 3, 4), (3, "defg"));
    assert_eq!(windowed("ñbc", 0, 2), (0, "ñb"));
    assert_eq!(windowed("abc", 0, 0), (0, ""));
}

#[test]
fn body_hint_reads_the_content_type_then_the_body() {
    let mut pv = view::ParsedView::empty();
    assert_eq!(http::body_hint(&pv), None, "no body");
    pv.body = "{\"a\": 1}".into();
    assert_eq!(http::body_hint(&pv).as_deref(), Some("json"));
    pv.body = "a=1&b=2".into();
    assert_eq!(http::body_hint(&pv).as_deref(), Some("text"));
    for (ct, hint) in [
        ("application/xml", "xml"),
        ("application/x-www-form-urlencoded", "form"),
        ("application/vnd.api+json", "json"),
    ] {
        pv.headers = vec![("Content-Type".into(), ct.into(), true)];
        assert_eq!(http::body_hint(&pv).as_deref(), Some(hint), "{ct}");
    }
    pv.headers = vec![("content-type".into(), "application/xml".into(), false)];
    assert_eq!(
        http::body_hint(&pv).as_deref(),
        Some("text"),
        "a disabled header is ignored"
    );
}

#[test]
fn response_tabs_count_headers_and_cookies_and_dim_before_a_run() {
    let variants = crate::app::ResultPanelTab::variants_for("http");
    let before = http::response_tab_cells(variants, None);
    assert!(before.iter().all(|c| c.empty));
    let result = serde_json::json!({
        "headers": [{"key": "a", "value": "1"}, {"key": "b", "value": "2"}],
        "cookies": []
    });
    let cells = http::response_tab_cells(variants, Some(&result));
    let by = |l: &str| cells.iter().find(|c| c.label == l).unwrap().clone();
    assert_eq!(by("Headers"), TabCell::counted("Headers", 2));
    assert!(by("Cookies").empty);
    assert!(!by("Body").empty);
    let obj = serde_json::json!({"headers": {"a": "1"}, "cookies": "x"});
    let cells = http::response_tab_cells(variants, Some(&obj));
    assert_eq!(cells[1], TabCell::counted("Headers", 1), "object headers");
    assert!(cells[2].empty, "non-array cookies count as none");
}
