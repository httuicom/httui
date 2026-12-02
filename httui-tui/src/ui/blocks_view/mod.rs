use std::collections::HashMap;
use std::path::Path;

use ratatui::{layout::Rect, Frame};

use crate::app::{BlocksWorkspace, ResultPanelTab};
use crate::pane::Pane;
use crate::ui::VisualOverlay;

mod field_marks;
mod layout;
mod pane;

pub use layout::RegionLayout;

/// Shared rendering context for BLOCKS view. Carries the borrowed
/// slices of `App` the renderers need without taking `&mut App`
/// directly (which would conflict with the split borrows in
/// `render_root`).
pub struct BlocksRenderCtx<'a> {
    pub vault: &'a Path,
    pub workspace: Option<&'a BlocksWorkspace>,
    pub connection_names: &'a HashMap<String, String>,
    pub result_tabs: &'a HashMap<crate::buffer::block::BlockId, ResultPanelTab>,
    pub result_viewport_top: &'a mut HashMap<usize, u16>,
    pub visual_overlay: Option<VisualOverlay>,
    pub running: Option<String>,
    /// Filled by the pane renderer with the cursor's screen cell
    /// (`(col, row)`) while a query EDIT buffer is open on the
    /// focused pane. Used by the completion popup to anchor below
    /// the typing position (the DOC view's `compute_block_anchor`
    /// doesn't fit BLOCKS-view geometry).
    pub popup_cursor_cell: &'a mut Option<(u16, u16)>,
    /// Filled with where the focused pane sits, so popups about its
    /// block (settings, history, pickers) open there.
    pub focused_pane: &'a mut Option<FocusedPane>,
    pub layout: RegionLayout,
    /// The BLOCKS chords as the user sees them (`r`, or their remap):
    /// the card header's hints and the "press … to run" empty states.
    pub hints: crate::ui::blocks::CardHints,
}

/// Where the focused pane was painted this frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FocusedPane {
    /// A BLOCKS pane: its card's header row.
    Blocks { header: Rect },
    /// A DOC pane: the area its document fills.
    Doc { area: Rect },
}

/// Paint one BLOCKS leaf: its selected block's cards, or the empty
/// state. The visual selection and the running chip belong to the
/// focused leaf only; `lsp` colors the fields.
pub(crate) fn render_leaf(
    frame: &mut Frame,
    area: Rect,
    leaf: &Pane,
    focused: bool,
    ctx: &mut BlocksRenderCtx<'_>,
    lsp: &crate::lsp::LspHost,
) {
    let overlay = if focused { ctx.visual_overlay } else { None };
    let running = if focused { ctx.running.clone() } else { None };
    let paint = pane::Paint {
        focused,
        visual_overlay: overlay,
        running: running.as_deref(),
        lsp,
    };
    pane::render_leaf(frame, area, leaf, paint, ctx);
}

/// Number badge the pane picker paints over leaf `n` (1-based).
pub(crate) fn paint_picker_overlay(frame: &mut Frame, area: Rect, n: usize) {
    pane::paint_picker_overlay(frame, area, n);
}
