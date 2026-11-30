use super::*;

/// Open the field at `(region, row, col)` for inline editing. The
/// sub-`Document` is seeded from the draft's current value so vim
/// motions / search / undo land on something real from frame zero.
/// `EnterMode::Auto` defers the sub-mode to the active profile:
/// standard → INSERT, vim → NORMAL. `EnterMode::Insert` forces INSERT
/// (vim `i`/`a`/`o`).
pub(crate) fn enter_edit(app: &mut App, mode: EnterMode) {
    // Result region of a DB block: Enter opens the row-detail modal
    // (reuses the DOC view's `apply_open_db_row_detail` after parking
    // the cursor on the focused row).
    if let Some((segment_idx, row)) = focused_db_result_row(app) {
        if let Some(doc) = app.document_mut() {
            doc.set_cursor(crate::buffer::Cursor::InBlockResult { segment_idx, row });
        }
        crate::input::apply::modal_detail::apply_open_db_row_detail(app);
        return;
    }
    // Response region of an HTTP block: Enter opens the response-detail
    // modal (reuses the DOC view's `apply_open_http_response_detail`
    // after parking the cursor on the block's result).
    if let Some(segment_idx) = focused_http_response_segment(app) {
        if let Some(doc) = app.document_mut() {
            doc.set_cursor(crate::buffer::Cursor::InBlockResult {
                segment_idx,
                row: 0,
            });
        }
        crate::input::apply::modal_detail::apply_open_http_response_detail(app);
        return;
    }
    let Some(field) = field_for_focus(app) else {
        return;
    };
    let needs_hydrate = app
        .active_pane()
        .map(|p| p.block_draft.is_none())
        .unwrap_or(true);
    if needs_hydrate && !hydrate_draft(app) {
        app.set_status(StatusKind::Error, "block missing on disk");
        return;
    }
    let initial = current_field_value(app, &field).unwrap_or_default();
    let vim = app.config.editor.mode == EditorMode::Vim;
    let edit = match mode {
        EnterMode::Insert => RegionEdit::insert(field, initial),
        EnterMode::Auto if vim => RegionEdit::normal(field, initial),
        EnterMode::Auto => RegionEdit::insert(field, initial),
    };
    if let Some(pane) = app.active_pane_mut() {
        pane.block_edit = Some(Box::new(edit));
    }
    // Pin the vim engine to the mode matching the sub-doc so chords
    // arrive at the right parser (`parse_normal` for NORMAL,
    // `parse_insert` for INSERT). Standard profile ignores vim.mode.
    let mode = if matches!(
        app.active_pane()
            .and_then(|p| p.block_edit.as_ref())
            .map(|e| e.sub_mode),
        Some(EditSubMode::Insert)
    ) {
        Mode::Insert
    } else {
        Mode::Normal
    };
    app.vim.mode = mode;
    app.vim.reset_pending();
}

/// Esc on an active buffer: serialize the sub-doc and write it into
/// the draft's matching field, then clear `block_edit`. The trailing
/// newline that `Document::to_markdown` appends is stripped — it's a
/// rendering artefact, not part of the user's value.
pub(crate) fn commit_edit(app: &mut App) {
    let Some(pane) = app.active_pane_mut() else {
        return;
    };
    let Some(edit) = pane.block_edit.take() else {
        return;
    };
    let Some(draft) = pane.block_draft.as_mut() else {
        return;
    };
    let value = edit.current_text();
    match edit.field {
        EditField::HttpUrl => draft.set_url(value),
        EditField::HttpHeaderKey(row) => {
            draft.set_header(row, 0, value);
        }
        EditField::HttpHeaderValue(row) => {
            draft.set_header(row, 1, value);
        }
        EditField::HttpBody => draft.set_body(value),
        EditField::DbQuery => draft.set_query(value),
        EditField::ShellCommand => draft.set_command(value),
    }
    // Restore vim NORMAL on the (now hidden) field so the next Enter
    // doesn't land in stale Insert state.
    app.vim.enter_normal();
}

/// `r` in BLOCKS NAV: ensure the focused pane has the block's file
/// loaded into `pane.document`, park the cursor on that block's
/// segment, then delegate to the existing run pipeline. The pipeline
/// reads `app.document()` → our redirect returns `pane.document` (NAV
/// has no `block_edit`), so the executor / cache / refs machinery
/// works without forking.
pub(crate) fn run_focused_block(app: &mut App) {
    if !matches!(app.view(), AppView::Blocks) {
        return;
    }
    // Sync sub-doc → draft → pane.document in memory WITHOUT closing
    // the EDIT buffer. The user expects `r` mid-edit to run the
    // current text and return them to keep typing, like a REPL.
    sync_edit_to_doc_in_memory(app);
    let Some(pane) = app.active_pane() else {
        return;
    };
    let Some(sel) = pane.block_selected else {
        app.set_status(StatusKind::Error, "no block selected");
        return;
    };
    let Some(ws) = app.blocks_workspace.as_ref() else {
        return;
    };
    let Some(file) = ws.index.files.get(sel.file_idx) else {
        return;
    };
    let Some(block) = file.blocks.get(sel.block_idx) else {
        return;
    };
    let file_path_rel = file.path.clone();
    let target_type = block.block_type.clone();
    let ordinal = sel.block_idx;

    // Load the file into the pane's document only when it holds a
    // different file: reloading the same one would drop unsaved DOC
    // edits and re-hydrate results.
    let vault = app.vault_path.clone();
    let needs_load = app
        .active_pane()
        .and_then(|p| p.document_path.as_deref())
        .map(|p| crate::app::vault_relative(&vault, p) != file_path_rel)
        .unwrap_or(true);
    if needs_load {
        // Load + hydrate via the shared helper so the loaded document
        // carries any persisted `cached_result` for blocks above the
        // focused one — the BLOCKS view Response card paints
        // immediately and `{{alias.body.…}}` resolves on first use.
        let doc = match crate::document_loader::load_and_hydrate(
            &app.vault_path,
            &file_path_rel,
            app.pool_manager.app_pool(),
            &app.environments_store,
        ) {
            Ok(d) => d,
            Err(e) => {
                app.set_status(StatusKind::Error, format!("read failed: {e}"));
                return;
            }
        };
        if let Some(p) = app.active_pane_mut() {
            p.document = Some(doc);
            p.document_path = Some(file_path_rel);
        }
    }

    // Apply any committed-but-unsaved draft onto the (possibly just
    // reloaded) pane document so the run uses the edited values without
    // requiring Ctrl+S first — edit→run→decide-to-save is the flow.
    sync_draft_to_doc_in_memory(app);

    // Map the selected block to a segment_idx in the pane's doc.
    // Bypass the `app.document()` redirect — in EDIT it returns the
    // sub-doc (a prose-only field buffer with zero blocks), so the
    // block lookup would always miss.
    let segment_idx = {
        let Some(pane) = app.active_pane() else {
            return;
        };
        let Some(doc) = pane.document.as_ref() else {
            return;
        };
        match crate::app::block_segment(doc, ordinal, &target_type) {
            Some(s) => s,
            None => {
                app.set_status(StatusKind::Error, "block not found in file");
                return;
            }
        }
    };

    // Park the cursor on the block in the pane's doc (same bypass —
    // we want apply_run_block to see InBlock on the real document,
    // not the sub-doc).
    if let Some(pane) = app.active_pane_mut() {
        if let Some(doc) = pane.document.as_mut() {
            doc.set_cursor(crate::buffer::Cursor::InBlock {
                segment_idx,
                offset: 0,
            });
        }
    }

    // Temporarily detach `block_edit` so the `app.document()` redirect
    // points at the real pane document (which has the block) during
    // the run. The executor reads `doc.segments()` directly to fetch
    // the block — restoring the edit buffer after lets the user keep
    // typing without observing any flicker.
    let detached = app.active_pane_mut().and_then(|p| p.block_edit.take());
    crate::commands::refs::start_run_chain(app, segment_idx);
    if let Some(edit) = detached {
        if let Some(pane) = app.active_pane_mut() {
            pane.block_edit = Some(edit);
        }
    }
}

/// Copy the open sub-doc's text into the draft + into the matching
/// segment of `pane.document`, **without** closing `block_edit`.
/// Used by `r` mid-EDIT so a re-run sees the user's in-flight text
/// while the EDIT buffer stays open (REPL-like).
pub(crate) fn sync_edit_to_doc_in_memory(app: &mut App) {
    let (field, text) = {
        let Some(pane) = app.active_pane() else {
            return;
        };
        let Some(edit) = pane.block_edit.as_ref() else {
            return;
        };
        (edit.field.clone(), edit.current_text())
    };
    // Update the draft so the next `Ctrl+S` writes the right text.
    if let Some(pane) = app.active_pane_mut() {
        if let Some(draft) = pane.block_draft.as_mut() {
            match &field {
                EditField::HttpUrl => draft.set_url(text.clone()),
                EditField::HttpHeaderKey(row) => {
                    draft.set_header(*row, 0, text.clone());
                }
                EditField::HttpHeaderValue(row) => {
                    draft.set_header(*row, 1, text.clone());
                }
                EditField::HttpBody => draft.set_body(text.clone()),
                EditField::DbQuery => draft.set_query(text.clone()),
                EditField::ShellCommand => draft.set_command(text.clone()),
            }
        }
    }
    // Mirror into pane.document so apply_run_block sees the new
    // text — it reads the segment's params.query / params.body
    // directly. The block's `raw` rope stays stale (no re-serialize
    // mid-edit) but the executor reads params first.
    let field_key = match &field {
        EditField::HttpUrl => "url",
        EditField::HttpHeaderKey(_) | EditField::HttpHeaderValue(_) => "headers",
        EditField::HttpBody => "body",
        EditField::DbQuery => "query",
        EditField::ShellCommand => "command",
    };
    let Some((idx, _)) = crate::app::selected_block_segment(app) else {
        return;
    };
    let Some(doc) = app.active_pane_mut().and_then(|p| p.document.as_mut()) else {
        return;
    };
    if let Some(b) = doc.block_at_mut(idx) {
        if let Some(obj) = b.params.as_object_mut() {
            obj.insert(field_key.to_string(), serde_json::Value::String(text));
        }
    }
}

/// Mirror the committed-but-unsaved draft's params onto the matching
/// segment of `pane.document` so a run uses the edited request without
/// a save first (edit → run → decide-to-save). `cached_result` lives
/// on a separate field, so it survives. No-op without a draft.
pub(crate) fn sync_draft_to_doc_in_memory(app: &mut App) {
    let Some(params) = app
        .active_pane()
        .and_then(|p| p.block_draft.as_ref())
        .map(|d| d.block.params.clone())
    else {
        return;
    };
    let Some((idx, _)) = crate::app::selected_block_segment(app) else {
        return;
    };
    let Some(doc) = app.active_pane_mut().and_then(|p| p.document.as_mut()) else {
        return;
    };
    if let Some(b) = doc.block_at_mut(idx) {
        b.params = params;
    }
}

pub(crate) fn cancel_edit(app: &mut App) {
    if let Some(pane) = app.active_pane_mut() {
        pane.block_edit = None;
    }
    app.vim.enter_normal();
}

/// Map `(region, row, col)` for the focused pane to an `EditField`.
/// Response is read-only (no editable field); DB Connection (`[1]`) is
/// picker-driven (Story 9) so it has no inline buffer.
pub(crate) fn field_for_focus(app: &App) -> Option<EditField> {
    let pane = app.active_pane()?;
    let ws = app.blocks_workspace.as_ref()?;
    let target = pane.block_selected?;
    let file = ws.index.files.get(target.file_idx)?;
    let block = file.blocks.get(target.block_idx)?;
    if block.block_type == "http" {
        return match pane.block_region {
            0 => Some(EditField::HttpUrl),
            1 => Some(if pane.block_col == 0 {
                EditField::HttpHeaderKey(pane.block_row)
            } else {
                EditField::HttpHeaderValue(pane.block_row)
            }),
            2 => Some(EditField::HttpBody),
            _ => None,
        };
    }
    if block.block_type.starts_with("db") {
        return match pane.block_region {
            1 => Some(EditField::DbQuery),
            _ => None,
        };
    }
    if block.block_type == "shell" {
        return (pane.block_region == 1).then_some(EditField::ShellCommand);
    }
    None
}

/// Read the current value of `field` from the focused pane's draft.
/// Falls back to the empty string when the draft hasn't been hydrated
/// yet (every caller hydrates first, but the empty default keeps the
/// function total).
pub(crate) fn current_field_value(app: &App, field: &EditField) -> Option<String> {
    let pane = app.active_pane()?;
    let draft = pane.block_draft.as_ref()?;
    let out = match field {
        EditField::HttpUrl => draft.url().to_string(),
        EditField::HttpHeaderKey(row) => draft.header_at(*row, 0).to_string(),
        EditField::HttpHeaderValue(row) => draft.header_at(*row, 1).to_string(),
        EditField::HttpBody => draft.body().to_string(),
        EditField::DbQuery => draft.query().to_string(),
        EditField::ShellCommand => draft.command().to_string(),
    };
    Some(out)
}

/// First-edit lazy: build a `BlockDraft` from the on-disk parse of
/// the focused block. Returns `false` when the block can't be located
/// (file deleted, line offset stale).
pub(crate) fn hydrate_draft(app: &mut App) -> bool {
    let Some(pane) = app.active_pane() else {
        return false;
    };
    let Some(ws) = app.blocks_workspace.as_ref() else {
        return false;
    };
    let Some(target) = pane.block_selected else {
        return false;
    };
    let Some(file) = ws.index.files.get(target.file_idx) else {
        return false;
    };
    let Some(block) = file.blocks.get(target.block_idx) else {
        return false;
    };
    let Ok(text) = httui_core::fs::read_note(
        &app.vault_path.to_string_lossy(),
        &file.path.to_string_lossy(),
    ) else {
        return false;
    };
    let parsed = httui_core::blocks::parse_blocks(&text);
    let Some(found) = parsed
        .into_iter()
        .find(|p| p.line_start == block.line_start && p.block_type == block.block_type)
    else {
        return false;
    };
    let draft = BlockDraft {
        file_path: file.path.clone(),
        block_line_start: block.line_start,
        block: found,
    };
    if let Some(pane) = app.active_pane_mut() {
        pane.block_draft = Some(Box::new(draft));
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{App, AppView, BlockIndex, BlocksWorkspace};
    use crate::config::Config;
    use crate::pane::Pane;
    use crate::vault::ResolvedVault;
    use httui_core::db::init_db;
    use std::path::PathBuf;
    use tempfile::TempDir;

    async fn fixture(body: &str) -> (App, TempDir, TempDir) {
        let data = TempDir::new().unwrap();
        let vault = TempDir::new().unwrap();
        std::fs::write(vault.path().join("note.md"), body).unwrap();
        let pool = init_db(data.path()).await.unwrap();
        let resolved = ResolvedVault {
            vault: vault.path().to_path_buf(),
        };
        let mut app = App::new(Config::default(), resolved, pool);
        let doc = crate::buffer::Document::from_markdown(body).unwrap();
        if let Some(leaf) = app.active_pane_mut() {
            *leaf = Pane::new(doc, PathBuf::from("note.md"));
        }
        app.set_view(AppView::Blocks);
        app.blocks_workspace = Some(BlocksWorkspace::new(BlockIndex::build(&app.vault_path)));
        (app, data, vault)
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn cancel_edit_clears_buffer_and_returns_to_normal() {
        let (mut app, _d, _v) = fixture("```http alias=a\nGET https://x.com\n```\n").await;
        cancel_edit(&mut app);
        assert!(app.active_pane().unwrap().block_edit.is_none());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn field_for_focus_returns_none_without_selection() {
        let (app, _d, _v) = fixture("```http alias=a\nGET https://x.com\n```\n").await;
        assert!(field_for_focus(&app).is_none());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn current_field_value_returns_none_without_draft() {
        let (app, _d, _v) = fixture("```http alias=a\nGET https://x.com\n```\n").await;
        assert!(current_field_value(&app, &EditField::HttpBody).is_none());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn hydrate_draft_returns_false_without_block_selection() {
        let (mut app, _d, _v) = fixture("just prose\n").await;
        assert!(!hydrate_draft(&mut app));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn run_focused_block_skips_in_doc_view() {
        let (mut app, _d, _v) = fixture("hello\n").await;
        app.set_view(AppView::Doc);
        run_focused_block(&mut app);
        // No panic — DOC view bails out before touching the runner.
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn enter_edit_no_op_without_block_selection() {
        let (mut app, _d, _v) = fixture("plain\n").await;
        enter_edit(&mut app, EnterMode::Auto);
        assert!(app.active_pane().unwrap().block_edit.is_none());
    }

    const TWO_DB: &str = "```db-sqlite alias=db1 connection=nope\nSELECT 1\n```\n\n```db-sqlite alias=db1 connection=nope\nSELECT 2\n```\n";

    fn select(app: &mut App, block_idx: usize, region: usize) {
        let pane = app.active_pane_mut().unwrap();
        pane.block_selected = Some(crate::app::BlockRef {
            file_idx: 0,
            block_idx,
        });
        pane.block_region = region;
    }

    fn query_of(app: &App, ordinal: usize) -> String {
        let doc = app.active_pane().unwrap().document.as_ref().unwrap();
        let idx = crate::app::block_segment(doc, ordinal, "db").unwrap();
        doc.block_at(idx).unwrap().params["query"]
            .as_str()
            .unwrap()
            .to_string()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn run_loads_the_file_and_parks_on_the_selected_ordinal() {
        let (mut app, _d, _v) = fixture(TWO_DB).await;
        {
            let pane = app.active_pane_mut().unwrap();
            pane.document = None;
            pane.document_path = None;
        }
        select(&mut app, 1, 0);
        // `connection=nope` fails pre-flight, so nothing is spawned.
        run_focused_block(&mut app);
        let pane = app.active_pane().unwrap();
        assert_eq!(
            pane.document_path.as_deref(),
            Some(std::path::Path::new("note.md")),
            "stored vault-relative, like DOC view"
        );
        let doc = pane.document.as_ref().unwrap();
        let second = crate::app::block_segment(doc, 1, "db").unwrap();
        assert_eq!(
            doc.cursor(),
            crate::buffer::Cursor::InBlock {
                segment_idx: second,
                offset: 0
            },
            "same-alias blocks: the second one, not the first"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn run_reports_a_block_missing_from_the_loaded_document() {
        let (mut app, _d, _v) = fixture(TWO_DB).await;
        app.active_pane_mut().unwrap().document =
            Some(crate::buffer::Document::from_markdown("edited away\n").unwrap());
        select(&mut app, 0, 0);
        run_focused_block(&mut app);
        assert!(format!("{:?}", app.status_message).contains("block not found in file"));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn run_without_selection_reports_it() {
        let (mut app, _d, _v) = fixture(TWO_DB).await;
        run_focused_block(&mut app);
        assert!(format!("{:?}", app.status_message).contains("no block selected"));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn mid_edit_sync_writes_the_typed_query_into_draft_and_document() {
        let (mut app, _d, _v) = fixture(TWO_DB).await;
        select(&mut app, 1, 1);
        enter_edit(&mut app, EnterMode::Insert);
        assert!(app.active_pane().unwrap().block_edit.is_some());
        let sub = app.document_mut().expect("edit sub-doc");
        sub.set_cursor(crate::buffer::Cursor::InProse {
            segment_idx: 0,
            offset: "SELECT 2".len(),
        });
        for c in " + 40".chars() {
            sub.insert_char_at_cursor(c);
        }
        sync_edit_to_doc_in_memory(&mut app);
        let pane = app.active_pane().unwrap();
        assert!(pane.block_edit.is_some(), "edit stays open (REPL-like)");
        assert_eq!(pane.block_draft.as_ref().unwrap().query(), "SELECT 2 + 40");
        assert_eq!(query_of(&app, 1), "SELECT 2 + 40");
        assert_eq!(
            query_of(&app, 0),
            "SELECT 1",
            "the same-alias sibling is untouched"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn field_for_focus_maps_regions_per_block_kind() {
        let body = "```http alias=a\nGET https://x.com\nAccept: */*\n```\n\n```db-sqlite alias=q connection=c\nSELECT 1\n```\n";
        let (mut app, _d, _v) = fixture(body).await;
        let field = |app: &mut App, block_idx, region, col| {
            select(app, block_idx, region);
            app.active_pane_mut().unwrap().block_col = col;
            field_for_focus(app)
        };
        assert!(matches!(field(&mut app, 0, 0, 1), Some(EditField::HttpUrl)));
        assert!(matches!(
            field(&mut app, 0, 1, 0),
            Some(EditField::HttpHeaderKey(0))
        ));
        assert!(matches!(
            field(&mut app, 0, 1, 1),
            Some(EditField::HttpHeaderValue(0))
        ));
        assert!(matches!(
            field(&mut app, 0, 2, 1),
            Some(EditField::HttpBody)
        ));
        assert!(field(&mut app, 0, 3, 1).is_none(), "response is read-only");
        assert!(matches!(field(&mut app, 1, 1, 1), Some(EditField::DbQuery)));
        assert!(
            field(&mut app, 1, 0, 1).is_none(),
            "connection is picker-driven"
        );
    }
}
