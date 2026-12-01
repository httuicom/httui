//! Render tests, continued: the standard-profile selection, search
//! highlights, settings and environment modals, and the BLOCKS view.

use super::*;

// ---- Standard-profile selection overlay -------------------------

/// Same as `render` but returns the raw cell buffer so a test can
/// assert per-cell `bg`. The selection overlay only mutates the
/// background, so the bg is the load-bearing signal.
fn render_buf(app: &mut App, w: u16, h: u16) -> ratatui::buffer::Buffer {
    let backend = TestBackend::new(w, h);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal
        .draw(|f| {
            crate::ui::render(f, app);
        })
        .unwrap();
    terminal.backend().buffer().clone()
}

fn sel_bg() -> ratatui::style::Color {
    crate::ui::palette::selection_bg()
}

#[tokio::test(flavor = "multi_thread")]
async fn standard_mode_selection_paints_highlight_bg() {
    // Standard profile, a non-empty Shift-selection (anchor + moved caret) → cells in the range
    // carry the selection bg. Proves the highlight is *visible*.
    let (mut app, _d, _v) = app_with_files(&[("a.md", "select this line\n")]).await;
    open_doc(&mut app, "select this line\n");
    app.config.editor.mode = EditorMode::Standard;
    app.vim.mode = Mode::Normal; // Standard has no Mode::Visual
    app.vim.visual_anchor = None;
    app.standard.anchor = Some(Cursor::InProse {
        segment_idx: 0,
        offset: 0,
    });
    if let Some(d) = app.tabs.active_document_mut() {
        d.set_cursor(Cursor::InProse {
            segment_idx: 0,
            offset: 6,
        });
    }
    let buf = render_buf(&mut app, 60, 10);
    let painted = (0..10)
        .flat_map(|y| (0..60).map(move |x| (x, y)))
        .filter(|&(x, y)| buf.cell((x, y)).unwrap().bg == sel_bg())
        .count();
    assert!(
        painted >= 6,
        "Standard selection must paint the highlight bg over the \
             selected run; painted {painted} cells with sel_bg()"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn vim_profile_ignores_standard_anchor_no_highlight() {
    // Vim profile, no vim visual anchor, but a
    // stray `standard.anchor` set → the Standard arm resolves to
    // `None` (helper returns None for Vim), so NO cell gets the
    // selection bg. The Standard path can never leak into vim.
    let (mut app, _d, _v) = app_with_files(&[("a.md", "select this line\n")]).await;
    open_doc(&mut app, "select this line\n");
    app.config.editor.mode = EditorMode::Vim;
    app.vim.mode = Mode::Normal;
    app.vim.visual_anchor = None;
    app.standard.anchor = Some(Cursor::InProse {
        segment_idx: 0,
        offset: 0,
    });
    if let Some(d) = app.tabs.active_document_mut() {
        d.set_cursor(Cursor::InProse {
            segment_idx: 0,
            offset: 6,
        });
    }
    let buf = render_buf(&mut app, 60, 10);
    let painted = (0..10)
        .flat_map(|y| (0..60).map(move |x| (x, y)))
        .filter(|&(x, y)| buf.cell((x, y)).unwrap().bg == sel_bg())
        .count();
    assert_eq!(
        painted, 0,
        "Vim profile must never paint a Standard-anchor selection \
             (vim stays byte-identical); painted {painted}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn render_in_search_mode_with_non_search_prompt_does_not_blow_up() {
    // Exercise the `_` fallback of the live-search prompt match in
    // render(): mode is Search but the active modal isn't a Search
    // prompt (e.g. Cmdline). The branch should produce live_search_buf
    // = None and render cleanly.
    let (mut app, _d, _v) = app_with_files(&[]).await;
    open_doc(&mut app, "alpha\n");
    app.vim.mode = Mode::Search;
    app.modal = Some(crate::modal::Modal::Prompt(
        crate::modal::PromptKind::Cmdline,
        crate::vim::lineedit::LineEdit::new(),
    ));
    let (_frame, _cursor) = render(&mut app, 60, 6);
}

#[tokio::test(flavor = "multi_thread")]
async fn render_in_search_mode_with_empty_search_prompt_does_not_blow_up() {
    // Empty search buffer hits the guard `!le.is_empty()` → falls
    // through to the `_` arm, returning None.
    let (mut app, _d, _v) = app_with_files(&[]).await;
    open_doc(&mut app, "alpha\n");
    app.vim.mode = Mode::Search;
    app.modal = Some(crate::modal::Modal::Prompt(
        crate::modal::PromptKind::Search { forward: true },
        crate::vim::lineedit::LineEdit::new(),
    ));
    let (_frame, _cursor) = render(&mut app, 60, 6);
}

#[tokio::test(flavor = "multi_thread")]
async fn render_with_active_search_buffer_paints_live_match() {
    let (mut app, _d, _v) = app_with_files(&[]).await;
    open_doc(&mut app, "alpha beta gamma\n");
    app.vim.mode = Mode::Search;
    app.modal = Some(crate::modal::Modal::Prompt(
        crate::modal::PromptKind::Search { forward: true },
        crate::vim::lineedit::LineEdit::from_str("beta"),
    ));
    let (_frame, _cursor) = render(&mut app, 80, 10);
}

#[tokio::test(flavor = "multi_thread")]
async fn render_paints_env_var_delete_confirm_modals() {
    let (mut app, _d, _v) = app_with_files(&[]).await;
    open_doc(&mut app, "x\n");
    app.modal = Some(crate::modal::Modal::ConfirmPrompt(ConfirmPromptState {
        title: "Delete env".into(),
        body: "Delete env \"dev\"?".into(),
        on_confirm: crate::input::action::Action::ConfirmEnvOrVarDelete,
        on_cancel: crate::input::action::Action::CancelEnvOrVarDelete,
        payload: crate::app::ConfirmPayload::EnvName("dev".into()),
    }));
    let _ = render(&mut app, 80, 20);
    app.modal = Some(crate::modal::Modal::ConfirmPrompt(ConfirmPromptState {
        title: "Delete var".into(),
        body: "Delete var \"KEY\" from \"dev\"?".into(),
        on_confirm: crate::input::action::Action::ConfirmEnvOrVarDelete,
        on_cancel: crate::input::action::Action::CancelEnvOrVarDelete,
        payload: crate::app::ConfirmPayload::Var {
            env_name: "dev".into(),
            key: "KEY".into(),
        },
    }));
    let _ = render(&mut app, 80, 20);
}

#[tokio::test(flavor = "multi_thread")]
async fn render_paints_settings_page_modal() {
    let (mut app, _d, _v) = app_with_files(&[("a.md", "x\n")]).await;
    open_doc(&mut app, "x\n");
    app.modal = Some(crate::modal::Modal::Settings(
        crate::app::SettingsPageState::new(std::path::PathBuf::from("/tmp/cfg.toml")),
    ));
    let (text, _) = render(&mut app, 120, 24);
    assert!(text.contains("Settings"));
    assert!(text.contains("Keymaps"));
}

#[tokio::test(flavor = "multi_thread")]
async fn render_paints_env_form_and_var_form() {
    let (mut app, _d, _v) = app_with_files(&[]).await;
    open_doc(&mut app, "x\n");
    app.modal = Some(crate::modal::Modal::EnvForm(crate::app::EnvFormState {
        name: crate::vim::lineedit::LineEdit::from_str("dev"),
        editing: None,
        error: None,
        input: Some(crate::app::TextInput::new(
            "dev",
            crate::app::EditSubMode::Insert,
        )),
    }));
    let _ = render(&mut app, 80, 20);
    app.modal = Some(crate::modal::Modal::VarForm(crate::app::VarFormState {
        env_name: "dev".into(),
        key: crate::vim::lineedit::LineEdit::from_str("K"),
        value: crate::vim::lineedit::LineEdit::from_str("V"),
        is_secret: false,
        focus: crate::app::VarFormFocus::Key,
        editing: None,
        error: None,
        input: Some(crate::app::TextInput::new(
            "K",
            crate::app::EditSubMode::Insert,
        )),
    }));
    let _ = render(&mut app, 80, 20);
}

// ---- BLOCKS view render coverage -------------------------------

async fn blocks_app() -> (App, TempDir, TempDir) {
    let (mut app, data, vault) = app_with_files(&[
        (
            "api.md",
            "# api\n\n```http alias=req1\nGET https://x.com\nAuthorization: Bearer {{TOKEN}}\n```\n",
        ),
        ("db.md", "# db\n\n```db-postgres alias=q1\nSELECT 1\n```\n"),
    ])
    .await;
    crate::input::apply::blocks_view::apply_blocks_view(
        &mut app,
        crate::input::action::Action::ToggleAppView,
    );
    (app, data, vault)
}

fn block_ref_of(app: &App, want_http: bool) -> crate::app::BlockRef {
    let ws = app.blocks_workspace.as_ref().expect("workspace built");
    for (fi, f) in ws.index.files.iter().enumerate() {
        for (bi, b) in f.blocks.iter().enumerate() {
            if (b.block_type == "http") == want_http {
                return crate::app::BlockRef {
                    file_idx: fi,
                    block_idx: bi,
                };
            }
        }
    }
    panic!("no matching block in index");
}

fn select_ref(app: &mut App, sel: crate::app::BlockRef) {
    if let Some(ws) = app.blocks_workspace.as_mut() {
        ws.selected = Some(sel);
    }
    if let Some(p) = app.active_pane_mut() {
        p.block_selected = Some(sel);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn blocks_view_renders_http_block() {
    let (mut app, _d, _v) = blocks_app().await;
    let sel = block_ref_of(&app, true);
    select_ref(&mut app, sel);
    let (text, _) = render(&mut app, 120, 40);
    assert!(
        text.contains("Request"),
        "expected Request region: {text:?}"
    );
    assert!(text.contains("Response"));
}

#[tokio::test(flavor = "multi_thread")]
async fn blocks_view_renders_header_checkboxes() {
    let (mut app, _d, _v) = app_with_files(&[(
        "api.md",
        "# api\n\n```http alias=req1\nGET https://x.com\nAccept: application/json\n# X-Debug: on\n```\n",
    )])
    .await;
    crate::input::apply::blocks_view::apply_blocks_view(
        &mut app,
        crate::input::action::Action::ToggleAppView,
    );
    let sel = block_ref_of(&app, true);
    select_ref(&mut app, sel);
    let (text, _) = render(&mut app, 120, 40);
    assert!(
        text.contains("[x]"),
        "enabled header shows checked marker: {text:?}"
    );
    assert!(
        text.contains("[ ]"),
        "disabled header shows unchecked marker: {text:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn blocks_view_renders_db_block() {
    let (mut app, _d, _v) = blocks_app().await;
    let sel = block_ref_of(&app, false);
    select_ref(&mut app, sel);
    let (text, _) = render(&mut app, 120, 40);
    assert!(text.contains("Query"), "expected Query region: {text:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn blocks_view_empty_selection_paints_placeholder() {
    let (mut app, _d, _v) = blocks_app().await;
    let (text, _) = render(&mut app, 120, 40);
    assert!(
        text.contains("Select a block"),
        "expected placeholder: {text:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn blocks_view_renders_vertical_split() {
    let (mut app, _d, _v) = blocks_app().await;
    let http = block_ref_of(&app, true);
    let db = block_ref_of(&app, false);
    select_ref(&mut app, http);
    let active = app.tabs.active;
    let tab = app.tabs.tabs.get_mut(active).unwrap();
    let old = std::mem::replace(
        &mut tab.root,
        crate::pane::PaneNode::Leaf(crate::pane::Pane::empty()),
    );
    let mut second = crate::pane::Pane::empty();
    second.view = crate::app::AppView::Blocks;
    second.block_selected = Some(db);
    tab.root = crate::pane::PaneNode::Split {
        direction: crate::pane::SplitDir::Vertical,
        ratio: 0.5,
        first: Box::new(old),
        second: Box::new(crate::pane::PaneNode::Leaf(second)),
    };
    // Focus must point at a leaf, not the new split root.
    tab.focused = vec![0];
    let (text, _) = render(&mut app, 160, 40);
    assert!(text.contains("Request"));
    assert!(text.contains("Query"));
}

#[tokio::test(flavor = "multi_thread")]
async fn blocks_view_renders_edit_buffer() {
    let (mut app, _d, _v) = blocks_app().await;
    let sel = block_ref_of(&app, true);
    select_ref(&mut app, sel);
    crate::input::apply::blocks_view::apply_blocks_view(
        &mut app,
        crate::input::action::Action::BlocksRegionEnterEdit,
    );
    let (text, _) = render(&mut app, 120, 40);
    assert!(text.contains("EDIT"), "edit chip expected: {text:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn blocks_view_renders_http_response_with_cached_result() {
    let (mut app, _d, v) = blocks_app().await;
    let sel = block_ref_of(&app, true);
    select_ref(&mut app, sel);
    let text = httui_core::fs::read_note(&v.path().to_string_lossy(), "api.md").unwrap();
    let mut doc = Document::from_markdown(&text).unwrap();
    let idx = doc
        .segments()
        .iter()
        .position(|s| matches!(s, crate::buffer::Segment::Block(b) if b.block_type == "http"))
        .unwrap();
    if let Some(b) = doc.block_at_mut(idx) {
        b.cached_result = Some(serde_json::json!({
            "status": 200, "status_text": "OK",
            "headers": [{"key": "content-type", "value": "application/json"}],
            "body": "{\"ok\":true}", "elapsed_ms": 12, "size_bytes": 11
        }));
    }
    if let Some(p) = app.active_pane_mut() {
        p.document = Some(doc);
        p.document_path = Some(v.path().join("api.md"));
        p.block_region = 3;
    }
    let (text, _) = render(&mut app, 120, 40);
    assert!(text.contains("200"), "status badge expected: {text:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn blocks_unsaved_prompt_renders_over_pane() {
    let (mut app, _d, _v) = blocks_app().await;
    let sel = block_ref_of(&app, true);
    select_ref(&mut app, sel);
    app.modal = Some(crate::modal::Modal::BlocksUnsavedPrompt(
        crate::app::BlocksUnsavedPromptState {
            dirty: vec![std::path::PathBuf::from("api.md")],
            focus: crate::app::BlocksUnsavedPromptFocus::default(),
        },
    ));
    let (text, _) = render(&mut app, 120, 40);
    assert!(!text.trim().is_empty());
}

fn enter_edit_region(app: &mut App, region: usize) {
    if let Some(p) = app.active_pane_mut() {
        p.block_region = region;
    }
    crate::input::apply::blocks_view::apply_blocks_view(
        app,
        crate::input::action::Action::BlocksRegionEnterEdit,
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn blocks_view_renders_http_headers_edit() {
    let (mut app, _d, _v) = blocks_app().await;
    let sel = block_ref_of(&app, true);
    select_ref(&mut app, sel);
    enter_edit_region(&mut app, 1); // Headers value
    let (text, cur) = render(&mut app, 120, 40);
    assert!(text.contains("EDIT"));
    assert!(cur.is_some(), "caret placed in edited header cell");
}

#[tokio::test(flavor = "multi_thread")]
async fn blocks_view_renders_http_body_edit() {
    let (mut app, _d, _v) = blocks_app().await;
    let sel = block_ref_of(&app, true);
    select_ref(&mut app, sel);
    enter_edit_region(&mut app, 2); // Body
    let (text, _) = render(&mut app, 120, 40);
    assert!(text.contains("EDIT"));
}

#[tokio::test(flavor = "multi_thread")]
async fn blocks_view_renders_db_query_edit() {
    let (mut app, _d, _v) = blocks_app().await;
    let sel = block_ref_of(&app, false);
    select_ref(&mut app, sel);
    enter_edit_region(&mut app, 1); // Query
    let (text, _) = render(&mut app, 120, 40);
    assert!(text.contains("SELECT") || text.contains("EDIT"));
}

#[tokio::test(flavor = "multi_thread")]
async fn blocks_view_renders_db_result_table() {
    let (mut app, _d, v) = blocks_app().await;
    let sel = block_ref_of(&app, false);
    select_ref(&mut app, sel);
    let text = httui_core::fs::read_note(&v.path().to_string_lossy(), "db.md").unwrap();
    let mut doc = Document::from_markdown(&text).unwrap();
    let idx = doc
        .segments()
        .iter()
        .position(
            |s| matches!(s, crate::buffer::Segment::Block(b) if b.block_type.starts_with("db")),
        )
        .unwrap();
    if let Some(b) = doc.block_at_mut(idx) {
        b.cached_result = Some(serde_json::json!({
            "results": [{
                "kind": "select",
                "columns": ["id", "name"],
                "rows": [{"id": 1, "name": "a"}, {"id": 2, "name": "b"}]
            }]
        }));
    }
    if let Some(p) = app.active_pane_mut() {
        p.document = Some(doc);
        p.document_path = Some(v.path().join("db.md"));
        p.block_region = 2; // Result
    }
    let (text, _) = render(&mut app, 120, 40);
    // Rows rendered → not the empty placeholder, so the table-build
    // path in `render_db_result_region` executed.
    assert!(
        !text.contains("no result"),
        "result table should render rows: {text:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn blocks_view_renders_pane_picker_overlay() {
    let (mut app, _d, _v) = blocks_app().await;
    let sel = block_ref_of(&app, true);
    select_ref(&mut app, sel);
    if let Some(ws) = app.blocks_workspace.as_mut() {
        ws.pane_picker = Some(crate::app::PanePickerIntent {
            target: sel,
            action: crate::app::PanePickerAction::Open,
        });
    }
    let (text, _) = render(&mut app, 120, 40);
    assert!(text.contains('A'), "picker label expected: {text:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn render_modals_overlay_stack_dispatch() {
    let (mut app, _d, _v) = app_with_files(&[("a.md", "# a\n")]).await;
    open_doc(&mut app, "# a\n");
    let modals: Vec<crate::modal::Modal> = vec![
        crate::modal::Modal::Help(Default::default()),
        crate::modal::Modal::Connections(Default::default()),
        crate::modal::Modal::EnvsPage(Default::default()),
        crate::modal::Modal::ConfirmPrompt(crate::app::ConfirmPromptState {
            title: "Delete connection".into(),
            body: "Delete \"conn\"?".into(),
            on_confirm: crate::input::action::Action::ConfirmConnectionDelete,
            on_cancel: crate::input::action::Action::CancelConnectionDelete,
            payload: crate::app::ConfirmPayload::ConnectionName("conn".into()),
        }),
        crate::modal::Modal::GitSetUpstreamConfirm(crate::git::GitSetUpstreamConfirmState {
            remote: "origin".into(),
            branch: "main".into(),
        }),
        crate::modal::Modal::GitBranchPicker(crate::git::GitBranchPickerState {
            branches: vec![],
            selected: 0,
            error: None,
        }),
        crate::modal::Modal::VaultPicker(crate::app::VaultPickerState {
            entries: vec!["vault".into()],
            selected: 0,
            active: None,
        }),
        crate::modal::Modal::VaultOpenPicker(crate::app::VaultOpenPickerState {
            cwd: std::path::PathBuf::from("/tmp"),
            entries: vec![],
            selected: 0,
        }),
        crate::modal::Modal::VaultCreateForm(Default::default()),
        crate::modal::Modal::VaultCloneForm(Default::default()),
    ];
    for m in modals {
        app.modal = Some(m);
        let _ = render(&mut app, 120, 40);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn http_response_detail_renders_in_visual_mode() {
    let (mut app, _d, v) = blocks_app().await;
    let sel = block_ref_of(&app, true);
    select_ref(&mut app, sel);
    let text = httui_core::fs::read_note(&v.path().to_string_lossy(), "api.md").unwrap();
    let mut doc = Document::from_markdown(&text).unwrap();
    let idx = doc
        .segments()
        .iter()
        .position(|s| matches!(s, crate::buffer::Segment::Block(b) if b.block_type == "http"))
        .unwrap();
    if let Some(b) = doc.block_at_mut(idx) {
        b.cached_result = Some(serde_json::json!({"status": 200, "body": "ok", "headers": []}));
    }
    if let Some(p) = app.active_pane_mut() {
        p.document = Some(doc);
        p.document_path = Some(v.path().join("api.md"));
        p.block_region = 3;
    }
    crate::input::apply::blocks_view::apply_blocks_view(
        &mut app,
        crate::input::action::Action::BlocksRegionEnterEdit,
    );
    // Drive the detail modal's visual-overlay render arm.
    app.vim.mode = crate::vim::mode::Mode::Visual;
    app.vim.visual_anchor = Some(crate::buffer::Cursor::InProse {
        segment_idx: 0,
        offset: 0,
    });
    let _ = render(&mut app, 120, 40);
    app.vim.mode = crate::vim::mode::Mode::VisualLine;
    let _ = render(&mut app, 120, 40);
}

#[tokio::test(flavor = "multi_thread")]
async fn blocks_view_paint_missing_and_db_no_result_region() {
    let (mut app, _d, v) = blocks_app().await;
    // Out-of-range selection → paint_missing branch.
    let bad = crate::app::BlockRef {
        file_idx: 0,
        block_idx: 99,
    };
    if let Some(ws) = app.blocks_workspace.as_mut() {
        ws.selected = Some(bad);
    }
    if let Some(p) = app.active_pane_mut() {
        p.block_selected = Some(bad);
    }
    let _ = render(&mut app, 120, 40);
    // DB block whose file lost its block on disk → render_region "(no result)".
    let dbsel = block_ref_of(&app, false);
    select_ref(&mut app, dbsel);
    std::fs::write(v.path().join("db.md"), "# db\n").unwrap();
    if let Some(p) = app.active_pane_mut() {
        p.block_region = 2;
        p.document = None;
    }
    let _ = render(&mut app, 120, 40);
}
