use super::*;

/// Ctrl+S: serialize every dirty pane in the focused tab back into its
/// `.md` via `write_note`, then clear the draft. Saving is per-pane
/// (not per-tab) so two panes editing different files both flush.
pub(crate) fn save_draft(app: &mut App) {
    // Flush an open EDIT buffer first — Ctrl+S while a sub-doc is
    // active needs to push that text into the draft before the
    // disk write, otherwise the user's in-flight edit doesn't make
    // it into the file and `*` stays on the header.
    if app.active_pane().is_some_and(|p| p.block_edit.is_some()) {
        commit_edit(app);
    }
    let dirty = collect_dirty_panes(app);
    if dirty.is_empty() {
        return;
    }
    let vault = app.vault_path.clone();
    let mut saved = 0usize;
    let mut written: Vec<std::path::PathBuf> = Vec::new();
    let mut failed: Vec<String> = Vec::new();
    let mut refs: Vec<String> = Vec::new();
    for (path, line_start) in dirty {
        // Re-borrow per pane to satisfy the borrow checker — each pane
        // mutation is independent and the draft contents are cloned
        // before the write so the file IO doesn't overlap the borrow.
        let Some((draft_block, draft_path)) = take_draft_for(app, &path, line_start) else {
            continue;
        };
        match save_block_to_disk(&vault, &draft_path, line_start, &draft_block, &app.lsp) {
            Ok(renamed) => {
                refs.extend(renamed.and_then(|r| r.summary()));
                saved += 1;
                let rel = crate::app::vault_relative(&vault, &draft_path);
                if !written.contains(&rel) {
                    written.push(rel);
                }
            }
            Err(e) => {
                tracing::warn!(error = %e, "blocks-view save failed");
                failed.push(format!("{}: {e}", draft_path.display()));
                // Re-install the draft so the user doesn't silently
                // lose the unsaved edits on a failed write.
                restore_draft(app, &draft_path, line_start, draft_block);
            }
        }
    }
    if !failed.is_empty() {
        app.set_status(
            StatusKind::Error,
            format!("save failed: {}", failed.join("; ")),
        );
    } else if saved > 0 {
        let saved = if saved == 1 {
            "saved".to_string()
        } else {
            format!("saved {saved} blocks")
        };
        let text = std::iter::once(saved).chain(refs).collect::<Vec<_>>();
        app.set_status(StatusKind::Info, text.join(" · "));
    }
    // DOC panes on the same notes reload; the index (sidebar, cards)
    // follows fresh aliases and positions. Selection is kept by ref.
    for rel in written {
        app.note_written(&rel);
    }
}

/// The selected block's identity in the focused pane: vault-relative
/// file, fence line and type.
pub(crate) fn selected_block_key(app: &App) -> Option<(std::path::PathBuf, usize, String)> {
    let target = app.active_pane()?.block_selected?;
    let file = app
        .blocks_workspace
        .as_ref()?
        .index
        .files
        .get(target.file_idx)?;
    let block = file.blocks.get(target.block_idx)?;
    Some((
        file.path.clone(),
        block.line_start,
        block.block_type.clone(),
    ))
}

/// Make the focused pane's draft the selected block's before an edit
/// lands in it: hydrate it when there is none, refuse when the draft
/// holds another block's unsaved edits — writing would either drop them
/// or apply this block's edit to that one. `Ctrl+S` saves a draft to
/// its own block from anywhere, which clears the way.
pub(crate) fn ensure_selected_draft(app: &mut App) -> bool {
    let Some((path, line_start, block_type)) = selected_block_key(app) else {
        return false;
    };
    let other = match app.active_pane().and_then(|p| p.block_draft.as_deref()) {
        None => None,
        Some(d) if d.is_for(&path, line_start, &block_type) => return true,
        Some(d) => Some(
            d.block
                .alias
                .clone()
                .unwrap_or_else(|| "another block".into()),
        ),
    };
    match other {
        Some(owner) => {
            app.set_status(
                StatusKind::Error,
                format!(
                    "unsaved edits in {owner}: save them first{}",
                    save_key_hint(app)
                ),
            );
            false
        }
        None if hydrate_draft(app) => true,
        None => {
            app.set_status(StatusKind::Error, "block missing on disk");
            false
        }
    }
}

/// ` (Ctrl-S)` with the key that saves a block draft, for messages that
/// ask the user to save first; empty when that action is unbound.
pub(crate) fn save_key_hint(app: &App) -> String {
    let key = crate::input::registry::hints::key(app, "blocks_save_draft");
    if key.is_empty() {
        String::new()
    } else {
        format!(" ({key})")
    }
}

/// Walk every pane in the active tab and collect the `(file_path,
/// line_start)` pair of each one that has a draft. Returns an empty
/// vec when nothing is dirty.
pub(crate) fn collect_dirty_panes(app: &App) -> Vec<(std::path::PathBuf, usize)> {
    let Some(tab) = app.active_tab() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    walk_panes(&tab.root, &mut |pane| {
        if let Some(draft) = pane.block_draft.as_ref() {
            out.push((draft.file_path.clone(), draft.block_line_start));
        }
    });
    out
}

pub(crate) fn walk_panes(node: &crate::pane::PaneNode, f: &mut impl FnMut(&crate::pane::Pane)) {
    match node {
        crate::pane::PaneNode::Leaf(p) => f(p),
        crate::pane::PaneNode::Split { first, second, .. } => {
            walk_panes(first, f);
            walk_panes(second, f);
        }
    }
}

pub(crate) fn walk_panes_mut(
    node: &mut crate::pane::PaneNode,
    f: &mut impl FnMut(&mut crate::pane::Pane),
) {
    match node {
        crate::pane::PaneNode::Leaf(p) => f(p),
        crate::pane::PaneNode::Split { first, second, .. } => {
            walk_panes_mut(first, f);
            walk_panes_mut(second, f);
        }
    }
}

pub(crate) fn take_draft_for(
    app: &mut App,
    file_path: &std::path::Path,
    line_start: usize,
) -> Option<(httui_core::blocks::parser::ParsedBlock, std::path::PathBuf)> {
    let tab = app.active_tab_mut()?;
    let mut out = None;
    walk_panes_mut(&mut tab.root, &mut |pane| {
        if out.is_some() {
            return;
        }
        if let Some(draft) = pane.block_draft.as_ref() {
            if draft.file_path == file_path && draft.block_line_start == line_start {
                let taken = pane.block_draft.take().expect("just matched");
                out = Some((taken.block, taken.file_path));
            }
        }
    });
    out
}

pub(crate) fn restore_draft(
    app: &mut App,
    file_path: &std::path::Path,
    line_start: usize,
    block: httui_core::blocks::parser::ParsedBlock,
) {
    let Some(tab) = app.active_tab_mut() else {
        return;
    };
    let mut installed = false;
    walk_panes_mut(&mut tab.root, &mut |pane| {
        if installed {
            return;
        }
        let matches = pane
            .block_selected
            .map(|sel| {
                pane.block_draft.is_none() && pane.document_path.as_ref().map(|_| sel).is_some()
            })
            .unwrap_or(false);
        if matches {
            pane.block_draft = Some(Box::new(BlockDraft {
                file_path: file_path.to_path_buf(),
                block_line_start: line_start,
                block: block.clone(),
            }));
            installed = true;
        }
    });
}

/// Serialize `draft` and replace the original block region in the file
/// on disk. The serializer is the same one the desktop uses, so the
/// resulting fence parses byte-identical to the in-memory ParsedBlock.
/// A draft that renamed the alias renames the refs to it in the same
/// write, through the language server (see `rename_refs_on_disk`).
pub(crate) fn save_block_to_disk(
    vault: &std::path::Path,
    file_path: &std::path::Path,
    line_start: usize,
    draft: &httui_core::blocks::parser::ParsedBlock,
    lsp: &crate::lsp::LspHost,
) -> std::io::Result<Option<crate::commands::db::RefsRenamed>> {
    let vault_str = vault.to_string_lossy().to_string();
    let file_str = file_path.to_string_lossy().to_string();
    let on_disk = httui_core::fs::read_note(&vault_str, &file_str)
        .map_err(|e| std::io::Error::other(e.to_string()))?;
    // Find the block in the current text using the parser — the
    // user might have edited the file between hydrate and save, so we
    // can't trust the original `line_end` blindly.
    let parsed = httui_core::blocks::parse_blocks(&on_disk);
    let Some(target) = parsed
        .iter()
        .find(|p| p.line_start == line_start && p.block_type == draft.block_type)
    else {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "block no longer present at the recorded offset",
        ));
    };
    // Ref edits never span lines, so the block keeps its line range.
    let uri = crate::lsp::uri::file_uri(&vault.join(file_path));
    let (current, renamed) = crate::commands::db::rename_refs_on_disk(
        lsp,
        &uri,
        &on_disk,
        target,
        draft.alias.as_deref(),
    );
    let lines: Vec<&str> = current.lines().collect();
    let start = target.line_start;
    let end = target.line_end.min(lines.len().saturating_sub(1));
    let serialized = httui_core::blocks::serialize_block(draft);
    let trailing_newline = current.ends_with('\n');
    let mut out = String::new();
    for line in &lines[..start] {
        out.push_str(line);
        out.push('\n');
    }
    out.push_str(&serialized);
    if end + 1 < lines.len() {
        out.push('\n');
        for line in &lines[end + 1..] {
            out.push_str(line);
            out.push('\n');
        }
    } else if trailing_newline {
        out.push('\n');
    }
    httui_core::fs::write_note(&vault_str, &file_str, &out)
        .map_err(|e| std::io::Error::other(e.to_string()))?;
    Ok(renamed)
}
