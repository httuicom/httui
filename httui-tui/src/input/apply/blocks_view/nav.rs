use super::*;
use crate::app::{KvList, HTTP_PARAMS_REGION};

/// HTTP Request-band regions in sub-tab order: Params, Headers, Body.
const REQUEST_TABS: [usize; 3] = [HTTP_PARAMS_REGION, 1, 2];

/// Vertical band neighbour for `dir` (-1 up / +1 down). HTTP bands:
/// URL(0) → Request(Params 4 / Headers 1 / Body 2) → Response(3). DB:
/// Connection(0) → Query(1) → Result(2). `None` at the top/bottom edge.
pub(crate) fn band_neighbor(block_type: &str, region: usize, dir: isize) -> Option<usize> {
    if block_type == "http" {
        match (region, dir.signum()) {
            (0, 1) => Some(1),
            (1 | 2 | HTTP_PARAMS_REGION, -1) => Some(0),
            (1 | 2 | HTTP_PARAMS_REGION, 1) => Some(3),
            (3, -1) => Some(1),
            _ => None,
        }
    } else {
        match (region, dir.signum()) {
            (0, 1) => Some(1),
            (1, -1) => Some(0),
            (1, 1) => Some(2),
            (2, -1) => Some(1),
            _ => None,
        }
    }
}

/// Region to land on when navigation enters the HTTP Request band
/// without naming a sub-tab: the remembered one (`Headers → 1`,
/// `Body → 2`, `Params → 4`). Without this, every band entry would land
/// on Headers and overwrite the memory right away.
fn request_band_entry(app: &App) -> usize {
    match app.active_pane().map(|p| p.block_req_tab) {
        Some(1) => 2,
        Some(2) => HTTP_PARAMS_REGION,
        _ => 1,
    }
}

/// Move to the band above/below, landing on its bottom row going up and
/// its top row going down (vim split-edge feel).
pub(crate) fn move_band(app: &mut App, dir: isize) {
    let Some(bt) = active_block_type(app) else {
        return;
    };
    let region = app.active_pane().map(|p| p.block_region).unwrap_or(0);
    let Some(mut target) = band_neighbor(&bt, region, dir) else {
        return;
    };
    if bt == "http" && target == 1 {
        target = request_band_entry(app);
    }
    if let Some(pane) = app.active_pane_mut() {
        pane.block_region = target;
        pane.block_col = 1;
        pane.note_req_tab();
    }
    let count = active_region_row_count(app);
    if let Some(pane) = app.active_pane_mut() {
        pane.block_row = if dir < 0 { count.saturating_sub(1) } else { 0 };
    }
}

/// `Tab` cycles the sub-tabs of the focused band only: HTTP Request
/// steps Params → Headers → Body (wrapping, `delta` < 0 goes back),
/// Response cycles its result sub-tabs; the URL band has none. DB
/// cycles only the Result sub-tabs.
pub(crate) fn cycle_band_subtab(app: &mut App, delta: isize) {
    let Some(bt) = active_block_type(app) else {
        return;
    };
    let region = app.active_pane().map(|p| p.block_region).unwrap_or(0);
    if bt == "http" {
        match region {
            1 | 2 | HTTP_PARAMS_REGION => {
                let at = REQUEST_TABS.iter().position(|r| *r == region).unwrap_or(1) as isize;
                let len = REQUEST_TABS.len() as isize;
                let next = REQUEST_TABS[(at + delta.signum()).rem_euclid(len) as usize];
                if let Some(pane) = app.active_pane_mut() {
                    pane.block_region = next;
                    pane.block_row = 0;
                    pane.block_col = 1;
                    pane.note_req_tab();
                }
            }
            3 => {
                shift_response_subtab(app, delta);
            }
            _ => {}
        }
    } else if region == 2 {
        shift_response_subtab(app, delta);
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum EnterMode {
    /// Profile picks: standard lands in INSERT, vim in NORMAL. Used by
    /// the `Enter` chord from NAV.
    Auto,
    /// Force INSERT (used by vim `i`/`a`/`o`).
    Insert,
}

pub(crate) fn shift_row(app: &mut App, delta: isize) {
    let count = active_region_row_count(app);
    let row = app.active_pane().map(|p| p.block_row).unwrap_or(0);
    // At a region's top/bottom edge, vertical motion crosses into the
    // neighbouring band instead of clamping in place — except at the
    // last loaded row of a result with more pages, which waits there
    // for the next page instead.
    if delta < 0 && row == 0 {
        move_band(app, -1);
        return;
    }
    if delta > 0 && (count <= 1 || row + 1 >= count) {
        if !prefetch_result_page(app) {
            move_band(app, 1);
        }
        return;
    }
    let Some(pane) = app.active_pane_mut() else {
        return;
    };
    let last = (count - 1) as isize;
    pane.block_row = (pane.block_row as isize + delta).clamp(0, last) as usize;
    prefetch_result_page(app);
}

/// The DOC view's near-bottom prefetch for the focused DB result:
/// fetch its next page when the row cursor nears the loaded end.
/// `true` while that result still has pages to come (fetching or
/// already in flight).
fn prefetch_result_page(app: &mut App) -> bool {
    let Some((idx, row)) = focused_db_result_row(app) else {
        return false;
    };
    let wants = app
        .active_pane()
        .and_then(|p| p.document.as_ref())
        .and_then(|d| d.block_at(idx))
        .is_some_and(|b| crate::input::apply::navigation::wants_next_page(b, row));
    if !wants {
        return false;
    }
    if app.running_query.is_some() {
        return true;
    }
    match with_note_document(app, |app| crate::commands::db::load_more_db_block(app, idx)) {
        Ok(()) => true,
        Err(msg) => {
            app.set_status(StatusKind::Error, format!("load more: {msg}"));
            false
        }
    }
}

pub(crate) fn shift_col(app: &mut App, delta: isize) {
    let cols = active_region_col_count(app);
    let Some(pane) = app.active_pane_mut() else {
        return;
    };
    if cols == 0 {
        pane.block_col = 0;
        return;
    }
    let last = (cols - 1) as isize;
    pane.block_col = (pane.block_col as isize + delta).clamp(0, last) as usize;
}

/// Row count of the focused region in the focused pane. Single-line
/// regions return `1` so vertical motion is a no-op clamp rather than a
/// division-by-zero / panic.
pub(crate) fn active_region_row_count(app: &App) -> usize {
    let Some(pane) = app.active_pane() else {
        return 0;
    };
    let Some(ws) = app.blocks_workspace.as_ref() else {
        return 0;
    };
    let Some(target) = pane.block_selected else {
        return 0;
    };
    let Some(file) = ws.index.files.get(target.file_idx) else {
        return 0;
    };
    let Some(block) = file.blocks.get(target.block_idx) else {
        return 0;
    };
    if block.block_type.starts_with("db") && pane.block_region == 2 {
        return db_result_row_count(app).max(1);
    }
    if block.block_type != "http" {
        return 1;
    }
    // Table row counts come from the draft if any, otherwise the
    // on-disk parse — the renderer reads the same source so the cursor
    // never points past a non-existent row.
    let Some(list) = http_table_for_region(pane.block_region) else {
        return 1;
    };
    let draft = pane
        .block_draft
        .as_deref()
        .filter(|d| d.is_for(&file.path, block.line_start, &block.block_type));
    match draft {
        Some(draft) => draft.kv_count(list).max(1),
        None => read_kv_count(&app.vault_path, &file.path, block.line_start, list).max(1),
    }
}

/// `Some((segment_idx, row))` when the focused pane is on `[3]
/// Result` of a DB block whose run is cached. Used to park the
/// cursor before delegating to the DOC view's row-detail handler.
pub(crate) fn focused_db_result_row(app: &App) -> Option<(usize, usize)> {
    let pane = app.active_pane()?;
    if pane.block_region != 2 {
        return None;
    }
    let (idx, block_type) = crate::app::selected_block_segment(app)?;
    if !block_type.starts_with("db") {
        return None;
    }
    let total = pane.document.as_ref()?.block_at(idx)?.active_rows().len();
    if total == 0 {
        return None;
    }
    Some((idx, pane.block_row.min(total - 1)))
}

/// `Some(segment_idx)` when the focused pane is on `[3] Response` of an
/// HTTP block whose run is cached in the pane document. Mirrors
/// `focused_db_result_row` for the Enter→detail-modal path.
pub(crate) fn focused_http_response_segment(app: &App) -> Option<usize> {
    let pane = app.active_pane()?;
    if pane.block_region != 3 {
        return None;
    }
    let (idx, block_type) = crate::app::selected_block_segment(app)?;
    if block_type != "http" {
        return None;
    }
    pane.document
        .as_ref()?
        .block_at(idx)?
        .cached_result
        .as_ref()?;
    Some(idx)
}

/// Rows of the selected block's active result set. `0` when the block
/// hasn't been run yet so up/down stays pinned.
pub(crate) fn db_result_row_count(app: &App) -> usize {
    let Some((idx, _)) = crate::app::selected_block_segment(app) else {
        return 0;
    };
    app.active_pane()
        .and_then(|p| p.document.as_ref())
        .and_then(|d| d.block_at(idx))
        .map(|b| b.active_rows().len())
        .unwrap_or(0)
}

/// Column count of the focused region. Params and Headers have `2`
/// (key + value). Every other region is single-column.
pub(crate) fn active_region_col_count(app: &App) -> usize {
    let Some(pane) = app.active_pane() else {
        return 0;
    };
    let Some(ws) = app.blocks_workspace.as_ref() else {
        return 0;
    };
    let Some(target) = pane.block_selected else {
        return 0;
    };
    let Some(file) = ws.index.files.get(target.file_idx) else {
        return 0;
    };
    let Some(block) = file.blocks.get(target.block_idx) else {
        return 0;
    };
    if block.block_type == "http" && http_table_for_region(pane.block_region).is_some() {
        2
    } else {
        1
    }
}

/// The key/value table an HTTP region edits, if any.
pub(crate) fn http_table_for_region(region: usize) -> Option<KvList> {
    match region {
        1 => Some(KvList::Headers),
        HTTP_PARAMS_REGION => Some(KvList::Params),
        _ => None,
    }
}

pub(crate) fn read_kv_count(
    vault: &std::path::Path,
    file: &std::path::Path,
    line_start: usize,
    list: KvList,
) -> usize {
    let Ok(text) = httui_core::fs::read_note(&vault.to_string_lossy(), &file.to_string_lossy())
    else {
        return 0;
    };
    let parsed = httui_core::blocks::parse_blocks(&text);
    let Some(p) = parsed.iter().find(|p| p.line_start == line_start) else {
        return 0;
    };
    p.params
        .get(list.key())
        .and_then(|v| v.as_array())
        .map(|a| a.len())
        .unwrap_or(0)
}

/// `]b`/`[b` motion — flatten every block in the workspace into a
/// single list and step `delta` positions, wrapping at both ends.
pub(crate) fn shift_block(app: &mut App, delta: isize) {
    let Some(ws) = app.blocks_workspace.as_ref() else {
        return;
    };
    let flat: Vec<crate::app::BlockRef> = ws
        .index
        .files
        .iter()
        .enumerate()
        .flat_map(|(fi, f)| {
            (0..f.blocks.len()).map(move |bi| crate::app::BlockRef {
                file_idx: fi,
                block_idx: bi,
            })
        })
        .collect();
    if flat.is_empty() {
        return;
    }
    let current = app
        .active_pane()
        .and_then(|p| p.block_selected)
        .or(ws.selected);
    let pos = current
        .and_then(|sel| flat.iter().position(|r| *r == sel))
        .unwrap_or(0) as isize;
    let len = flat.len() as isize;
    let next = ((pos + delta) % len + len) % len;
    let target = flat[next as usize];
    if let Some(ws) = app.blocks_workspace.as_mut() {
        ws.select(target);
        if !ws.expanded.contains(&target.file_idx) {
            ws.expanded.insert(target.file_idx);
        }
        if let Some(row) = ws
            .rows()
            .iter()
            .position(|r| r.file_idx == target.file_idx && r.block_idx == Some(target.block_idx))
        {
            ws.cursor = row;
        }
    }
    if let Some(pane) = app.active_pane_mut() {
        pane.block_selected = Some(target);
        pane.block_region = 0;
        pane.block_row = 0;
        pane.block_col = 1;
    }
}

pub(crate) fn set_region(app: &mut App, index: usize) {
    let count = active_block_region_count(app);
    // The digit chord names the BAND, not the sub-tab — entering the
    // HTTP Request band resolves to the remembered sub-tab's region.
    let index = if index == 1 && active_block_type(app).as_deref() == Some("http") {
        request_band_entry(app)
    } else {
        index
    };
    let Some(pane) = app.active_pane_mut() else {
        return;
    };
    if count == 0 {
        pane.block_region = 0;
        return;
    }
    pane.block_region = index.min(count - 1);
    pane.block_row = 0;
    pane.block_col = 1;
    pane.note_req_tab();
}

pub(crate) fn active_block_region_count(app: &App) -> usize {
    let Some(pane) = app.active_pane() else {
        return 0;
    };
    let Some(ws) = app.blocks_workspace.as_ref() else {
        return 0;
    };
    let Some(target) = pane.block_selected else {
        return 0;
    };
    ws.index
        .files
        .get(target.file_idx)
        .and_then(|f| f.blocks.get(target.block_idx))
        .map(|b| crate::app::region_count_for(&b.block_type))
        .unwrap_or(0)
}

pub(crate) fn active_block_type(app: &App) -> Option<String> {
    let pane = app.active_pane()?;
    let target = pane.block_selected?;
    let ws = app.blocks_workspace.as_ref()?;
    ws.index
        .files
        .get(target.file_idx)
        .and_then(|f| f.blocks.get(target.block_idx))
        .map(|b| b.block_type.clone())
}

/// Numeric jump targets the entry region of each band. HTTP has three
/// bands — `1`→URL, `2`→Request (Params/Headers/Body), `3`→Response;
/// DB — `1`→Connection, `2`→Query, `3`→Result.
pub(crate) fn jump_target_region(block_type: &str, n: usize) -> usize {
    let bands: &[usize] = if block_type == "http" {
        &[0, 1, 3]
    } else {
        &[0, 1, 2]
    };
    let idx = n.saturating_sub(1).min(bands.len() - 1);
    bands[idx]
}

#[cfg(test)]
#[path = "req_tab_tests.rs"]
mod req_tab_tests;

#[cfg(test)]
#[path = "result_paging_tests.rs"]
mod result_paging_tests;
