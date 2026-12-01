//! Block settings modal: the alias of every block, plus method +
//! timeout for HTTP, limit + timeout for DB, and cwd + timeout + output
//! for shell. In BLOCKS view it targets the selected block and saves
//! into the pane's draft like every BLOCKS edit; in DOC view it
//! rewrites the fence in the note.

use crate::app::form_input;
use crate::app::{App, EditSubMode, SettingsField, StatusKind};
use crate::buffer::Cursor;

const HTTP_METHODS: &[&str] = &["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"];
/// Shell `output=`: `auto` writes no token, so the format is detected.
const SHELL_OUTPUTS: &[&str] = &["auto", "json", "text"];
/// `display=`: `auto` writes no token (input until a run, then split).
const DISPLAY_MODES: &[&str] = &["auto", "input", "split", "output"];

fn text_field(label: &'static str, key: &'static str, value: String) -> SettingsField {
    SettingsField {
        label,
        key,
        input: crate::vim::lineedit::LineEdit::from_str(value),
        choices: Vec::new(),
    }
}

/// A selector over `choices`, on `value` — or on the first choice when
/// `value` is blank.
fn choice_field(
    label: &'static str,
    key: &'static str,
    value: String,
    choices: Vec<String>,
) -> SettingsField {
    let value = if value.is_empty() {
        choices.first().cloned().unwrap_or_default()
    } else {
        value
    };
    SettingsField {
        label,
        key,
        input: crate::vim::lineedit::LineEdit::from_str(value),
        choices,
    }
}

fn owned(choices: &[&str]) -> Vec<String> {
    choices.iter().map(|c| c.to_string()).collect()
}

/// The vault's connection names, with the block's current one first
/// when it is no longer among them, so saving keeps it.
fn connection_choices(app: &App, current: &str) -> Vec<String> {
    let store = app.connections_store.clone();
    let listed = tokio::task::block_in_place(|| {
        tokio::runtime::Handle::current().block_on(store.list_public())
    });
    let mut names: Vec<String> = listed
        .map(|list| list.into_iter().map(|c| c.name).collect())
        .unwrap_or_default();
    if !current.is_empty() && !names.iter().any(|n| n == current) {
        names.insert(0, current.to_string());
    }
    names
}

/// `gs` / `Alt+,` on a block — open the settings modal prefilled with
/// the current values. Tab cycles fields, Enter saves all, Esc cancels.
pub fn open_db_settings_modal(app: &mut App) -> Result<(), String> {
    let segment_idx = settings_target(app).ok_or("place the cursor on a block first")?;
    let block = match app
        .document()
        .and_then(|d| d.segments().get(segment_idx).cloned())
    {
        Some(crate::buffer::Segment::Block(b)) => b,
        _ => return Err("place the cursor on a block first".into()),
    };
    if !block.is_db() && !block.is_http() && !block.is_shell() {
        return Err(format!(
            "`{}` blocks have no settings yet",
            block.block_type
        ));
    }
    let str_param = |key: &str| {
        block
            .params
            .get(key)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string()
    };
    let u64_param = |key: &str| {
        block
            .params
            .get(key)
            .and_then(|v| v.as_u64())
            .map(|n| n.to_string())
            .unwrap_or_default()
    };

    // Tab order is the order pushed here.
    let mut fields = vec![text_field(
        "Alias (blank = none)",
        "alias",
        block.alias.clone().unwrap_or_default(),
    )];
    if block.is_db() {
        let current = if str_param("connection").is_empty() {
            str_param("connection_id")
        } else {
            str_param("connection")
        };
        let choices = connection_choices(app, &current);
        if !choices.is_empty() {
            fields.push(choice_field("Connection", "connection", current, choices));
        }
    }
    if block.is_http() {
        fields.push(choice_field(
            "Method",
            "method",
            str_param("method").to_ascii_uppercase(),
            owned(HTTP_METHODS),
        ));
    }
    if block.is_db() {
        fields.push(text_field(
            "Limit (rows, blank = no cap)",
            "limit",
            u64_param("limit"),
        ));
    }
    if block.is_shell() {
        fields.push(text_field(
            "Cwd (~, absolute, or from the vault root)",
            "cwd",
            str_param("cwd"),
        ));
    }
    fields.push(text_field(
        "Timeout (ms, blank = default)",
        "timeout_ms",
        u64_param("timeout_ms"),
    ));
    if block.is_shell() {
        fields.push(choice_field(
            "Output",
            "output",
            str_param("output"),
            owned(SHELL_OUTPUTS),
        ));
    }
    fields.push(choice_field(
        "Display",
        "display",
        block.display_mode.clone().unwrap_or_default(),
        owned(DISPLAY_MODES),
    ));

    let mut state = crate::app::DbSettingsState {
        segment_idx,
        fields,
        focus: 0,
        input: None,
    };
    form_input::open(&mut state, EditSubMode::Insert);
    app.modal = Some(crate::modal::Modal::DbSettings(state));
    app.sync_form_vim_mode();
    Ok(())
}

pub fn close_db_settings_modal(app: &mut App) {
    if matches!(app.modal, Some(crate::modal::Modal::DbSettings(_))) {
        app.modal = None;
    }
    app.vim.enter_normal();
}

/// The block the modal edits: the one selected in a BLOCKS pane, else
/// the one under the DOC cursor.
pub(crate) fn settings_target(app: &App) -> Option<usize> {
    if matches!(app.view(), crate::app::AppView::Blocks) {
        return crate::app::selected_block_segment(app).map(|(idx, _)| idx);
    }
    match app.document()?.cursor() {
        Cursor::InBlock { segment_idx, .. } | Cursor::InBlockResult { segment_idx, .. } => {
            Some(segment_idx)
        }
        _ => None,
    }
}

/// Step the focused selector field through its choices, wrapping.
pub fn db_settings_cycle_choice(app: &mut App, delta: i32) {
    let Some(state) = app.db_settings_mut() else {
        return;
    };
    let Some(field) = state.fields.get_mut(state.focus) else {
        return;
    };
    if field.choices.is_empty() {
        return;
    }
    let n = field.choices.len() as i32;
    let at = field
        .choices
        .iter()
        .position(|c| c == field.input.as_str())
        .map_or(0, |i| (i as i32 + delta).rem_euclid(n));
    field.input = crate::vim::lineedit::LineEdit::from_str(field.choices[at as usize].clone());
}

pub fn db_settings_focus_step(app: &mut App, delta: i32) {
    let sub_mode = app.form_field_sub_mode();
    let Some(state) = app.db_settings_mut() else {
        return;
    };
    // A single field has nowhere to go; keep its editor (and undo).
    if state.fields.len() <= 1 {
        return;
    }
    form_input::refocus(state, sub_mode, |s| {
        if delta >= 0 {
            s.focus_next();
        } else {
            s.focus_prev();
        }
    });
    app.sync_form_vim_mode();
}

/// `<CR>` in the modal — validate every field's input and write
/// back to `block.params`. Empty input clears the matching key;
/// non-numeric / out-of-range input keeps the modal open and
/// surfaces a per-field status error so the user can fix without
/// losing the other inputs. The fields are walked in vector order
/// — Tab order — and validation short-circuits on the first
/// failure (label included in the error so the user knows which
/// field needs attention).
pub fn confirm_db_settings_modal(app: &mut App) {
    if let Some(state) = app.db_settings_mut() {
        form_input::sync(state);
    }
    let Some(state) = app.db_settings() else {
        app.vim.enter_normal();
        return;
    };
    let segment_idx = state.segment_idx;

    // Validate every field. Each field is `(key, parsed_value)` —
    // the writeback step inserts when `Some`, removes when `None`.
    let mut writes: Vec<(&'static str, Option<serde_json::Value>)> =
        Vec::with_capacity(state.fields.len());
    for field in &state.fields {
        match parse_field(app, segment_idx, field) {
            Ok(v) => writes.push((field.key, v)),
            Err(e) => {
                // The label's first word names the field, so errors
                // are unambiguous in multi-field modals.
                let label_short = field
                    .label
                    .split_whitespace()
                    .next()
                    .unwrap_or(field.key)
                    .to_lowercase();
                app.set_status(StatusKind::Error, format!("{label_short}: {e}"));
                return;
            }
        }
    }

    // All inputs validated — close the modal and persist.
    if matches!(app.modal, Some(crate::modal::Modal::DbSettings(_))) {
        app.modal = None;
    }
    app.vim.enter_normal();

    let mut refs = None;
    let changed = if matches!(app.view(), crate::app::AppView::Blocks) {
        // The draft's refs are renamed when it's saved, in the same write.
        save_to_draft(app, &writes)
    } else {
        let planned = alias_change(app, segment_idx, &writes)
            .map(|(old, new)| super::alias_rename::doc_ref_edits(app, segment_idx, &old, &new));
        let changed = save_to_note(app, segment_idx, &writes);
        refs = match planned {
            Some(Ok(edits)) => app
                .tabs
                .active_document_mut()
                .map(|doc| super::alias_rename::apply_doc_ref_edits(doc, edits)),
            Some(Err(not_updated)) => Some(not_updated),
            None => None,
        };
        changed
    };
    if let Some((_, Some(serde_json::Value::String(conn)))) =
        writes.iter().find(|(k, _)| *k == "connection")
    {
        app.ensure_schema_loaded(conn);
    }

    // Status summary — one chunk per field the save changed.
    let chunks: Vec<String> = writes
        .iter()
        .filter(|(key, _)| changed.contains(key))
        .map(|(key, value)| match value {
            Some(serde_json::Value::String(s)) => format!("{key} {s}"),
            Some(v) => format!("{key} {v}"),
            None => format!("{key} cleared"),
        })
        .chain(refs.and_then(|r| r.summary()))
        .collect();
    let summary = if chunks.is_empty() {
        "settings unchanged".to_string()
    } else {
        format!("settings saved · {}", chunks.join(" · "))
    };
    app.set_status(StatusKind::Info, summary);
}

/// `(old, new)` when the save renames the block's alias, both set.
fn alias_change(
    app: &App,
    segment_idx: usize,
    writes: &[(&'static str, Option<serde_json::Value>)],
) -> Option<(String, String)> {
    let (_, new) = writes.iter().find(|(key, _)| *key == "alias")?;
    let new = new.as_ref()?.as_str()?.to_string();
    let doc = app.active_pane()?.document.as_ref()?;
    let old = doc.block_at(segment_idx)?.alias.clone()?;
    (old != new).then_some((old, new))
}

/// The value a field saves: `None` clears the key. Choices save as
/// picked (`auto` clears); the alias must be unique in the note and
/// usable in `{{alias.response.path}}`; cwd is required; the rest are
/// non-negative integers.
fn parse_field(
    app: &App,
    segment_idx: usize,
    field: &SettingsField,
) -> Result<Option<serde_json::Value>, String> {
    let raw = field.input.as_str().trim();
    let text = |s: &str| Some(serde_json::Value::String(s.to_string()));
    if !field.choices.is_empty() {
        return Ok((raw != "auto").then(|| text(raw)).flatten());
    }
    match field.key {
        "alias" => {
            if raw.is_empty() {
                return Ok(None);
            }
            validate_alias(app, segment_idx, raw)?;
            Ok(text(raw))
        }
        "cwd" if raw.is_empty() => Err("required".to_string()),
        "cwd" => Ok(text(raw)),
        _ => Ok(parse_optional_u64(raw)?.map(|n| serde_json::Value::Number(n.into()))),
    }
}

/// An alias goes in the info string and in `{{alias.response.path}}`, so it is
/// letters, digits, `_` and `-`; and it is unique in the note, since a
/// duplicate would shadow the other block's results.
fn validate_alias(app: &App, segment_idx: usize, alias: &str) -> Result<(), String> {
    // The pane's note itself: `app.document()` is the field editor's
    // buffer while the modal is open.
    let Some(doc) = app.active_pane().and_then(|p| p.document.as_ref()) else {
        return Ok(());
    };
    let current = match doc.segments().get(segment_idx) {
        Some(crate::buffer::Segment::Block(b)) => b.alias.as_deref(),
        _ => None,
    };
    if current == Some(alias) {
        return Ok(());
    }
    if !alias
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err(format!("`{alias}` — use letters, digits, `_` or `-`"));
    }
    let taken = doc.segments().iter().enumerate().any(|(idx, seg)| {
        idx != segment_idx
            && matches!(seg, crate::buffer::Segment::Block(b) if b.alias.as_deref() == Some(alias))
    });
    if taken {
        return Err(format!("`{alias}` is already used by another block"));
    }
    Ok(())
}

/// Write the validated values: `alias` into the block's alias (mirrored
/// in params, which other code reads), the rest into params. Returns
/// the keys whose value differs from what the block held, which is what
/// the modal opened with: every untouched field saves its value back.
fn apply_writes(
    alias: &mut Option<String>,
    display_mode: &mut Option<String>,
    params: &mut serde_json::Value,
    writes: &[(&'static str, Option<serde_json::Value>)],
) -> Vec<&'static str> {
    let text =
        |v: &Option<serde_json::Value>| v.as_ref().and_then(|v| v.as_str()).map(str::to_string);
    let Some(obj) = params.as_object_mut() else {
        return Vec::new();
    };
    let mut changed = Vec::new();
    for (key, value) in writes {
        let before = match *key {
            "alias" => alias.clone().map(serde_json::Value::String),
            "display" => display_mode.clone().map(serde_json::Value::String),
            // The modal opens on the legacy `connection_id` when that is
            // the only one set.
            "connection" => obj
                .get("connection")
                .or_else(|| obj.get("connection_id"))
                .cloned(),
            _ => obj.get(*key).cloned(),
        };
        if before != *value {
            changed.push(*key);
        }
        match *key {
            "alias" => *alias = text(value),
            // Lives beside params, not in them.
            "display" => {
                *display_mode = text(value);
                continue;
            }
            "connection" => {
                obj.remove("connection_id");
            }
            _ => {}
        }
        match value {
            Some(v) => {
                obj.insert((*key).to_string(), v.clone());
            }
            None => {
                obj.remove(*key);
            }
        }
    }
    changed
}

/// BLOCKS view: into the selected block's draft (`Ctrl-S` saves it), and
/// mirrored onto the pane document so a run uses it right away.
fn save_to_draft(
    app: &mut App,
    writes: &[(&'static str, Option<serde_json::Value>)],
) -> Vec<&'static str> {
    use crate::input::apply::blocks_view::{ensure_selected_draft, sync_draft_to_doc_in_memory};
    if !ensure_selected_draft(app) {
        return Vec::new();
    }
    let changed = app
        .active_pane_mut()
        .and_then(|p| p.block_draft.as_mut())
        .map(|draft| {
            let b = &mut draft.block;
            apply_writes(&mut b.alias, &mut b.display_mode, &mut b.params, writes)
        })
        .unwrap_or_default();
    sync_draft_to_doc_in_memory(app);
    changed
}

/// DOC view: rewrite the fence from the new params so the text under
/// the cursor matches, and mark the note for saving.
fn save_to_note(
    app: &mut App,
    segment_idx: usize,
    writes: &[(&'static str, Option<serde_json::Value>)],
) -> Vec<&'static str> {
    let Some(doc) = app.tabs.active_document_mut() else {
        return Vec::new();
    };
    doc.snapshot();
    let Some(block) = doc.block_at_mut(segment_idx) else {
        return Vec::new();
    };
    let changed = apply_writes(
        &mut block.alias,
        &mut block.display_mode,
        &mut block.params,
        writes,
    );
    block.raw = ropey::Rope::from_str(&block.to_fence_markdown());
    let raw_len = block.raw.len_chars();
    if let Cursor::InBlock {
        segment_idx: s,
        offset,
    } = doc.cursor()
    {
        if s == segment_idx && offset > raw_len {
            doc.set_cursor(Cursor::InBlock {
                segment_idx: s,
                offset: raw_len,
            });
        }
    }
    doc.mark_dirty();
    changed
}

/// Empty input ⇒ `Ok(None)` so the caller can clear the field;
/// otherwise a valid `u64` (no negatives, no decimals).
pub(crate) fn parse_optional_u64(s: &str) -> Result<Option<u64>, String> {
    if s.is_empty() {
        return Ok(None);
    }
    s.parse::<u64>()
        .map(Some)
        .map_err(|_| format!("`{s}` is not a non-negative integer"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{App, DbSettingsState, SettingsField};
    use crate::buffer::Document;
    use crate::config::Config;
    use crate::modal::Modal;
    use crate::pane::{Pane, TabState};
    use crate::vault::ResolvedVault;
    use httui_core::db::init_db;
    use tempfile::TempDir;

    async fn app_with_doc(md: &str) -> (App, TempDir, TempDir) {
        let data = TempDir::new().unwrap();
        let vault = TempDir::new().unwrap();
        let note = vault.path().join("note.md");
        std::fs::write(&note, md).unwrap();
        let pool = init_db(data.path()).await.unwrap();
        let resolved = ResolvedVault {
            vault: vault.path().to_path_buf(),
        };
        let mut app = App::new(Config::default(), resolved, pool);
        let doc = Document::from_markdown(md).unwrap();
        let pane = Pane::new(doc, note);
        app.tabs.tabs.clear();
        app.tabs.tabs.push(TabState::new(pane));
        app.tabs.active = 0;
        (app, data, vault)
    }

    /// Replace the focused field's open editor text.
    fn set_focused(app: &mut App, text: &str) {
        let input = app
            .db_settings_mut()
            .and_then(|s| s.input.as_mut())
            .expect("open field");
        *input = crate::app::TextInput::new(text, crate::app::EditSubMode::Insert);
    }

    fn place_cursor_in_first_block(app: &mut App) {
        let idx = app
            .document()
            .unwrap()
            .segments()
            .iter()
            .position(|s| matches!(s, crate::buffer::Segment::Block(_)))
            .expect("block");
        app.document_mut().unwrap().set_cursor(Cursor::InBlock {
            segment_idx: idx,
            offset: 0,
        });
    }

    #[test]
    fn parse_optional_u64_handles_empty_valid_and_invalid() {
        assert_eq!(parse_optional_u64("").unwrap(), None);
        assert_eq!(parse_optional_u64("42").unwrap(), Some(42));
        assert!(parse_optional_u64("-1").is_err());
        assert!(parse_optional_u64("abc").is_err());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn open_no_block_returns_err() {
        let (mut app, _d, _v) = app_with_doc("prose\n").await;
        let err = open_db_settings_modal(&mut app).unwrap_err();
        assert!(err.contains("cursor"), "got {err:?}");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn open_unsupported_block_returns_err() {
        let md = "```http alias=a\nGET /x\n```\n";
        let (mut app, _d, _v) = app_with_doc(md).await;
        place_cursor_in_first_block(&mut app);
        // Mutate block_type to a non-db, non-http kind to hit the err path.
        let idx = app
            .document()
            .unwrap()
            .segments()
            .iter()
            .position(|s| matches!(s, crate::buffer::Segment::Block(_)))
            .unwrap();
        if let Some(b) = app.document_mut().unwrap().block_at_mut(idx) {
            b.block_type = "mystery".into();
        }
        let err = open_db_settings_modal(&mut app).unwrap_err();
        assert!(err.contains("no settings"), "got {err:?}");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn open_db_block_seeds_limit_and_timeout_fields() {
        let md = "```db-sqlite alias=q limit=50 timeout=5000\nSELECT 1;\n```\n";
        let (mut app, _d, _v) = app_with_doc(md).await;
        place_cursor_in_first_block(&mut app);
        open_db_settings_modal(&mut app).unwrap();
        let Some(Modal::DbSettings(state)) = app.modal.as_ref() else {
            panic!("expected DbSettings modal");
        };
        let keys: Vec<_> = state.fields.iter().map(|f| f.key).collect();
        assert_eq!(keys, vec!["alias", "limit", "timeout_ms", "display"]);
        assert_eq!(state.fields[0].input.as_str(), "q");
        assert_eq!(state.fields[1].input.as_str(), "50");
        assert_eq!(state.fields[2].input.as_str(), "5000");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_http_block_gets_a_method_selector_then_the_timeout() {
        let md = "```http alias=a timeout=3000\nGET /x\n```\n";
        let (mut app, _d, _v) = app_with_doc(md).await;
        place_cursor_in_first_block(&mut app);
        open_db_settings_modal(&mut app).unwrap();
        db_settings_focus_step(&mut app, 1);
        let Some(Modal::DbSettings(state)) = app.modal.as_ref() else {
            panic!()
        };
        let keys: Vec<_> = state.fields.iter().map(|f| f.key).collect();
        assert_eq!(keys, vec!["alias", "method", "timeout_ms", "display"]);
        assert_eq!(state.fields[1].input.as_str(), "GET");
        assert!(state.focused_is_choice());
        assert!(state.input.is_none(), "no text editor on a selector");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn stepping_the_method_and_saving_rewrites_the_fence_in_doc() {
        let md = "```http alias=a timeout=3000\nGET /x\n```\n";
        let (mut app, _d, _v) = app_with_doc(md).await;
        place_cursor_in_first_block(&mut app);
        open_db_settings_modal(&mut app).unwrap();
        db_settings_focus_step(&mut app, 1);
        db_settings_cycle_choice(&mut app, -1);
        db_settings_cycle_choice(&mut app, 2);
        confirm_db_settings_modal(&mut app);
        assert!(app.modal.is_none());
        let doc = app.document().unwrap();
        assert!(doc.is_dirty(), "the note is saved by autosave");
        let b = doc
            .segments()
            .iter()
            .find_map(|s| match s {
                crate::buffer::Segment::Block(b) => Some(b),
                _ => None,
            })
            .unwrap();
        assert_eq!(b.params["method"], "POST");
        assert!(b.raw.to_string().contains("\nPOST /x"), "{}", b.raw);
        assert!(app
            .status_message
            .as_ref()
            .unwrap()
            .text
            .contains("method POST"));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn cycling_ignores_text_fields_and_a_closed_modal() {
        let md = "```db-sqlite alias=q limit=5\nSELECT 1;\n```\n";
        let (mut app, _d, _v) = app_with_doc(md).await;
        db_settings_cycle_choice(&mut app, 1);
        place_cursor_in_first_block(&mut app);
        open_db_settings_modal(&mut app).unwrap();
        db_settings_cycle_choice(&mut app, 1);
        let Some(Modal::DbSettings(state)) = app.modal.as_ref() else {
            panic!()
        };
        assert_eq!(state.fields[0].input.as_str(), "q");
        assert_eq!(state.fields[1].input.as_str(), "5");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn close_db_settings_clears_modal_and_returns_to_normal() {
        let (mut app, _d, _v) = app_with_doc("prose\n").await;
        app.modal = Some(Modal::DbSettings(DbSettingsState {
            segment_idx: 0,
            fields: Vec::new(),
            focus: 0,
            input: None,
        }));
        app.vim.mode = crate::vim::mode::Mode::Insert;
        close_db_settings_modal(&mut app);
        assert!(app.modal.is_none());
        assert!(matches!(app.vim.mode, crate::vim::mode::Mode::Normal));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn close_db_settings_noop_when_other_modal() {
        let (mut app, _d, _v) = app_with_doc("prose\n").await;
        app.modal = Some(Modal::Help(Default::default()));
        close_db_settings_modal(&mut app);
        assert!(matches!(app.modal, Some(Modal::Help(_))));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn db_settings_focus_step_no_modal_is_noop() {
        let (mut app, _d, _v) = app_with_doc("prose\n").await;
        db_settings_focus_step(&mut app, 1); // no panic
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn db_settings_focus_step_cycles_forward_and_backward() {
        let (mut app, _d, _v) = app_with_doc("prose\n").await;
        app.modal = Some(Modal::DbSettings(DbSettingsState {
            segment_idx: 0,
            fields: vec![
                SettingsField {
                    label: "Limit",
                    key: "limit",
                    input: crate::vim::lineedit::LineEdit::new(),
                    choices: Vec::new(),
                },
                SettingsField {
                    label: "Timeout",
                    key: "timeout_ms",
                    input: crate::vim::lineedit::LineEdit::new(),
                    choices: Vec::new(),
                },
            ],
            focus: 0,
            input: None,
        }));
        db_settings_focus_step(&mut app, 1);
        let Some(Modal::DbSettings(s)) = app.modal.as_ref() else {
            panic!()
        };
        assert_eq!(s.focus, 1);
        db_settings_focus_step(&mut app, -1);
        let Some(Modal::DbSettings(s)) = app.modal.as_ref() else {
            panic!()
        };
        assert_eq!(s.focus, 0);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn confirm_db_settings_no_modal_just_returns_to_normal() {
        let (mut app, _d, _v) = app_with_doc("prose\n").await;
        confirm_db_settings_modal(&mut app);
        assert!(matches!(app.vim.mode, crate::vim::mode::Mode::Normal));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn confirm_db_settings_invalid_input_surfaces_error_keeps_modal() {
        let md = "```db-sqlite alias=q\nSELECT 1;\n```\n";
        let (mut app, _d, _v) = app_with_doc(md).await;
        place_cursor_in_first_block(&mut app);
        open_db_settings_modal(&mut app).unwrap();
        db_settings_focus_step(&mut app, 1);
        set_focused(&mut app, "not-a-number");
        confirm_db_settings_modal(&mut app);
        assert!(
            app.status_message
                .as_ref()
                .map(|s| s.text.contains("limit"))
                .unwrap_or(false),
            "expected error status: {:?}",
            app.status_message.as_ref().map(|s| &s.text)
        );
        assert!(app.modal.is_some(), "modal must stay open on error");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn confirm_db_settings_valid_writes_back_and_closes() {
        let md = "```db-sqlite alias=q\nSELECT 1;\n```\n";
        let (mut app, _d, _v) = app_with_doc(md).await;
        place_cursor_in_first_block(&mut app);
        open_db_settings_modal(&mut app).unwrap();
        db_settings_focus_step(&mut app, 1);
        set_focused(&mut app, "100");
        if let Some(Modal::DbSettings(state)) = app.modal.as_mut() {
            state.fields[2].input = crate::vim::lineedit::LineEdit::from_str("3000");
        }
        confirm_db_settings_modal(&mut app);
        assert!(app.modal.is_none(), "modal closed after success");
        let block = app
            .document()
            .unwrap()
            .segments()
            .iter()
            .find_map(|s| match s {
                crate::buffer::Segment::Block(b) => Some(b.clone()),
                _ => None,
            })
            .unwrap();
        assert_eq!(
            block.params.get("limit").and_then(|v| v.as_u64()),
            Some(100)
        );
        assert_eq!(
            block.params.get("timeout_ms").and_then(|v| v.as_u64()),
            Some(3000)
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn confirm_db_settings_empty_clears_fields() {
        let md = "```db-sqlite alias=q limit=42\nSELECT 1;\n```\n";
        let (mut app, _d, _v) = app_with_doc(md).await;
        place_cursor_in_first_block(&mut app);
        open_db_settings_modal(&mut app).unwrap();
        db_settings_focus_step(&mut app, 1);
        set_focused(&mut app, ""); // clear
        confirm_db_settings_modal(&mut app);
        let block = app
            .document()
            .unwrap()
            .segments()
            .iter()
            .find_map(|s| match s {
                crate::buffer::Segment::Block(b) => Some(b.clone()),
                _ => None,
            })
            .unwrap();
        assert!(
            block.params.get("limit").is_none(),
            "limit should be cleared"
        );
    }

    fn first_block(app: &App) -> crate::buffer::block::BlockNode {
        app.document()
            .unwrap()
            .segments()
            .iter()
            .find_map(|s| match s {
                crate::buffer::Segment::Block(b) => Some(b.clone()),
                _ => None,
            })
            .unwrap()
    }

    fn status(app: &App) -> String {
        app.status_message
            .as_ref()
            .map(|s| s.text.clone())
            .unwrap_or_default()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_alias_is_renamed_cleared_and_validated() {
        let md = "```http alias=a\nGET /x\n```\n\n```http alias=b\nGET /y\n```\n";
        let (mut app, _d, _v) = app_with_doc(md).await;
        place_cursor_in_first_block(&mut app);
        for (bad, why) in [
            ("b", "already used"),
            ("my req", "letters"),
            ("x.y", "letters"),
        ] {
            open_db_settings_modal(&mut app).unwrap();
            set_focused(&mut app, bad);
            confirm_db_settings_modal(&mut app);
            assert!(status(&app).contains(why), "{bad}: {}", status(&app));
            assert!(app.modal.is_some(), "{bad} keeps the modal open");
            close_db_settings_modal(&mut app);
        }
        open_db_settings_modal(&mut app).unwrap();
        set_focused(&mut app, "login_2");
        confirm_db_settings_modal(&mut app);
        let b = first_block(&app);
        assert_eq!(b.alias.as_deref(), Some("login_2"));
        assert!(
            b.raw.to_string().starts_with("```http alias=login_2"),
            "{}",
            b.raw
        );
        open_db_settings_modal(&mut app).unwrap();
        set_focused(&mut app, "");
        confirm_db_settings_modal(&mut app);
        let b = first_block(&app);
        assert_eq!(b.alias, None);
        assert!(b.raw.to_string().starts_with("```http\n"), "{}", b.raw);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_shell_block_sets_cwd_timeout_and_output() {
        let md = "```shell alias=pods cwd=~/infra output=json\nkubectl get pods\n```\n";
        let (mut app, _d, _v) = app_with_doc(md).await;
        place_cursor_in_first_block(&mut app);
        open_db_settings_modal(&mut app).unwrap();
        let Some(Modal::DbSettings(state)) = app.modal.as_ref() else {
            panic!()
        };
        let keys: Vec<_> = state.fields.iter().map(|f| f.key).collect();
        assert_eq!(
            keys,
            vec!["alias", "cwd", "timeout_ms", "output", "display"]
        );
        assert_eq!(state.fields[1].input.as_str(), "~/infra");
        assert_eq!(state.fields[3].input.as_str(), "json");
        // A blank cwd is refused.
        db_settings_focus_step(&mut app, 1);
        set_focused(&mut app, "  ");
        confirm_db_settings_modal(&mut app);
        assert!(status(&app).contains("cwd: required"), "{}", status(&app));
        set_focused(&mut app, "/srv");
        db_settings_focus_step(&mut app, 1);
        set_focused(&mut app, "8000");
        db_settings_focus_step(&mut app, 1);
        db_settings_cycle_choice(&mut app, 1);
        confirm_db_settings_modal(&mut app);
        let b = first_block(&app);
        assert_eq!(b.params["cwd"], "/srv");
        assert_eq!(b.params["timeout_ms"], 8000);
        assert_eq!(b.params["output"], "text");
        // `auto` drops the token so the format is detected again.
        open_db_settings_modal(&mut app).unwrap();
        for _ in 0..3 {
            db_settings_focus_step(&mut app, 1);
        }
        db_settings_cycle_choice(&mut app, 1);
        confirm_db_settings_modal(&mut app);
        let b = first_block(&app);
        assert!(b.params.get("output").is_none());
        assert!(
            b.raw
                .to_string()
                .starts_with("```shell alias=pods cwd=/srv timeout=8000\n"),
            "{}",
            b.raw
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_summary_names_only_the_fields_that_changed() {
        let md = "```shell alias=hi2 cwd=.\necho hi\n```\n";
        let (mut app, _d, _v) = app_with_doc(md).await;
        place_cursor_in_first_block(&mut app);
        open_db_settings_modal(&mut app).unwrap();
        confirm_db_settings_modal(&mut app);
        assert_eq!(status(&app), "settings unchanged");
        assert_eq!(first_block(&app).params["cwd"], ".");

        open_db_settings_modal(&mut app).unwrap();
        for _ in 0..3 {
            db_settings_focus_step(&mut app, 1);
        }
        db_settings_cycle_choice(&mut app, 1);
        confirm_db_settings_modal(&mut app);
        assert_eq!(status(&app), "settings saved · output json");

        open_db_settings_modal(&mut app).unwrap();
        db_settings_focus_step(&mut app, 1);
        db_settings_focus_step(&mut app, 1);
        set_focused(&mut app, "500");
        confirm_db_settings_modal(&mut app);
        assert_eq!(status(&app), "settings saved · timeout_ms 500");

        open_db_settings_modal(&mut app).unwrap();
        db_settings_focus_step(&mut app, 1);
        db_settings_focus_step(&mut app, 1);
        set_focused(&mut app, "");
        confirm_db_settings_modal(&mut app);
        assert_eq!(status(&app), "settings saved · timeout_ms cleared");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_connection_is_picked_from_the_vault_list() {
        let md = "```db-sqlite alias=q connection=gone\nSELECT 1;\n```\n";
        let (mut app, _d, v) = app_with_doc(md).await;
        for name in ["local", "prod"] {
            app.connections_store
                .create(httui_core::vault_config::CreateConnectionInput {
                    name: name.into(),
                    driver: "sqlite".into(),
                    host: None,
                    port: None,
                    database_name: Some(v.path().join(format!("{name}.db")).display().to_string()),
                    username: None,
                    password: None,
                    ssl_mode: None,
                    is_readonly: None,
                    description: None,
                })
                .await
                .unwrap();
        }
        place_cursor_in_first_block(&mut app);
        open_db_settings_modal(&mut app).unwrap();
        db_settings_focus_step(&mut app, 1);
        let Some(Modal::DbSettings(state)) = app.modal.as_ref() else {
            panic!()
        };
        let conn = &state.fields[1];
        assert_eq!(conn.key, "connection");
        assert_eq!(conn.input.as_str(), "gone", "a missing connection is kept");
        assert_eq!(conn.choices.len(), 3);
        assert!(conn.choices.iter().any(|c| c == "local"));
        db_settings_cycle_choice(&mut app, 1);
        let picked = match app.modal.as_ref() {
            Some(Modal::DbSettings(s)) => s.fields[1].input.as_str().to_string(),
            _ => panic!(),
        };
        assert_ne!(picked, "gone");
        confirm_db_settings_modal(&mut app);
        let b = first_block(&app);
        assert_eq!(b.params["connection"], picked.as_str());
        assert!(b.params.get("connection_id").is_none());
        assert!(
            b.raw.to_string().contains(&format!("connection={picked}")),
            "{}",
            b.raw
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_display_mode_is_set_and_reset_to_auto() {
        let md = "```db-sqlite alias=q\nSELECT 1;\n```\n";
        let (mut app, _d, _v) = app_with_doc(md).await;
        place_cursor_in_first_block(&mut app);
        let to_display = |app: &mut App| {
            open_db_settings_modal(app).unwrap();
            for _ in 0..3 {
                db_settings_focus_step(app, 1);
            }
        };
        to_display(&mut app);
        let Some(Modal::DbSettings(state)) = app.modal.as_ref() else {
            panic!()
        };
        assert_eq!(state.fields[3].input.as_str(), "auto");
        db_settings_cycle_choice(&mut app, 2);
        confirm_db_settings_modal(&mut app);
        let b = first_block(&app);
        assert_eq!(b.display_mode.as_deref(), Some("split"));
        assert!(b.params.get("display").is_none(), "not a param");
        assert!(b.raw.to_string().contains("display=split"), "{}", b.raw);
        to_display(&mut app);
        db_settings_cycle_choice(&mut app, -2);
        confirm_db_settings_modal(&mut app);
        let b = first_block(&app);
        assert_eq!(b.display_mode, None);
        assert!(!b.raw.to_string().contains("display="), "{}", b.raw);
    }
}
