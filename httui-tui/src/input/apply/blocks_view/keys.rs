use super::*;

// BLOCKS-view keys that are not registry bindings. The remappable NAV /
// TABLE / EDIT keys live in `crate::input::registry`; these are the
// built-ins the router consults after the BLOCKS layers' bindings
// (`crate::input::registry::runtime`).

/// Single-line HTTP cells (header key/value, URL) forbid newlines, so any
/// chord that would inject `\n` redirects to "advance to next field":
/// - INSERT: `Enter`/`Tab` (form input style).
/// - vim NORMAL: `o`/`O` (vim's "open below/above" — meaningless on a
///   single-line cell, so we treat it as moving to the next row).
///
/// Multi-line fields (HTTP body / DB query) and non-HTTP cells fall through.
pub(crate) fn resolve_single_line_advance(
    app: &App,
    sub_mode: EditSubMode,
    key: KeyEvent,
) -> Option<Action> {
    let edit = app.active_pane().and_then(|p| p.block_edit.as_ref())?;
    if edit.field != EditField::HttpUrl && edit.field.kv_cell().is_none() {
        return None;
    }
    match (sub_mode, key.modifiers, key.code) {
        (EditSubMode::Insert, KeyModifiers::NONE, KeyCode::Enter)
        | (EditSubMode::Insert, KeyModifiers::NONE, KeyCode::Tab) => {
            Some(Action::BlocksFieldAdvanceNext)
        }
        (EditSubMode::Normal, KeyModifiers::NONE, KeyCode::Char('o')) => {
            Some(Action::BlocksFieldOpenBelow)
        }
        (EditSubMode::Normal, KeyModifiers::NONE, KeyCode::Char('O')) => {
            Some(Action::BlocksFieldOpenAbove)
        }
        _ => None,
    }
}

/// `Esc` in an open field. In vim INSERT the engine sees it and drops to
/// NORMAL without committing (`None`); in vim NORMAL or the standard
/// profile it keeps the edit and closes the field.
pub(crate) fn edit_escape(key: KeyEvent, sub_mode: EditSubMode, vim: bool) -> Option<Action> {
    if key.modifiers != KeyModifiers::NONE || key.code != KeyCode::Esc {
        return None;
    }
    match (vim, sub_mode) {
        (true, EditSubMode::Insert) => None,
        _ => Some(Action::BlocksRegionCommitEdit),
    }
}

/// NAV digits `1`–`9` focus that region; the digit is the region number,
/// so it is not a binding.
pub(crate) fn region_digit(key: KeyEvent) -> Option<Action> {
    match (key.modifiers, key.code) {
        (KeyModifiers::NONE, KeyCode::Char(c)) if c.is_ascii_digit() && c != '0' => {
            Some(Action::BlocksPaneJumpRegion((c as u8 - b'0') as usize))
        }
        _ => None,
    }
}

/// Tree-mode chords specific to BLOCKS view. `n`/`N` on a `.md` file
/// appends a new HTTP block; `Ctrl+Shift+↑/↓` (or `Shift+↑/↓` as
/// fallback for terminals that don't deliver the Ctrl bit) on a
/// block reorders it. Returns `None` for everything else so the
/// generic tree handler still processes navigation chords.
pub(crate) fn resolve_tree_key(app: &App, key: KeyEvent) -> Option<Action> {
    let KeyEvent {
        code, modifiers, ..
    } = key;
    let current = app.tree.current()?;
    if current.block.is_some() {
        // Block row focused: reorder chords. Accept Ctrl+Shift+arrow
        // (the documented chord) AND bare Shift+arrow as a fallback —
        // most terminals collapse Ctrl+Shift+arrow into Shift+arrow,
        // and Shift+arrow has no other meaning on a block row.
        let is_reorder = modifiers.contains(KeyModifiers::SHIFT);
        if is_reorder {
            return match code {
                KeyCode::Up => Some(Action::BlocksTreeReorderUp),
                KeyCode::Down => Some(Action::BlocksTreeReorderDown),
                _ => None,
            };
        }
        // `n`/`N` on a block creates a sibling block in the same file.
        if matches!(code, KeyCode::Char('n') | KeyCode::Char('N'))
            && !modifiers.contains(KeyModifiers::CONTROL)
        {
            return Some(Action::BlocksTreeNewBlock);
        }
        // `d`/`D`/`Delete` on a block removes the block (NOT the
        // parent file). Intercepts before the generic tree-delete
        // so we can't accidentally lose the whole `.md`.
        if matches!(
            code,
            KeyCode::Char('d') | KeyCode::Char('D') | KeyCode::Delete
        ) && !modifiers.contains(KeyModifiers::CONTROL)
        {
            return Some(Action::BlocksTreeDeleteBlock);
        }
        // `v` / `s` on a block splits the focused pane and opens the
        // block in the new half — `v` = vertical split (left/right),
        // `s` = horizontal split (top/bottom). The new pane lands
        // focused, so subsequent motions hit it without an Esc dance.
        if matches!(code, KeyCode::Char('v')) && !modifiers.contains(KeyModifiers::CONTROL) {
            return Some(Action::BlocksTreeOpenSplitVertical);
        }
        if matches!(code, KeyCode::Char('s')) && !modifiers.contains(KeyModifiers::CONTROL) {
            return Some(Action::BlocksTreeOpenSplitHorizontal);
        }
        return None;
    }
    // File row focused: `n`/`N` create a new block in the file.
    if matches!(code, KeyCode::Char('n') | KeyCode::Char('N'))
        && !modifiers.contains(KeyModifiers::CONTROL)
    {
        return Some(Action::BlocksTreeNewBlock);
    }
    None
}

/// The key/value table (Params or Headers) the focused pane is on, when
/// it is on one of an HTTP block.
pub(crate) fn focused_http_table(app: &App) -> Option<crate::app::KvList> {
    let pane = app.active_pane()?;
    let list = http_table_for_region(pane.block_region)?;
    let ws = app.blocks_workspace.as_ref()?;
    let sel = pane.block_selected?;
    let block = ws
        .index
        .files
        .get(sel.file_idx)?
        .blocks
        .get(sel.block_idx)?;
    (block.block_type == "http").then_some(list)
}

/// Source of truth for "is the EDIT buffer currently in Normal or
/// Insert?". Vim profile reads `app.vim.mode`; standard is always
/// Insert. Used by both the keystroke resolver and the status bar so
/// the displayed chip can't disagree with the engine's behaviour.
pub fn effective_sub_mode(app: &App) -> EditSubMode {
    if app.config.editor.mode == EditorMode::Standard {
        return EditSubMode::Insert;
    }
    match app.vim.mode {
        Mode::Normal => EditSubMode::Normal,
        _ => EditSubMode::Insert,
    }
}
