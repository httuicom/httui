use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
    Frame,
};

use crate::app::{BlockMeta, EditField, FileBlocks};
use crate::buffer::block::{BlockId, BlockNode};
use crate::pane::Pane;
use crate::ui::blocks::tab_row::TabCell;

use super::field_marks::FieldMarks;
use super::BlocksRenderCtx;

mod view;
use view::{block_node_id, edit_cursor_row_col, load_view, ParsedView};

mod card;
use card::{focus_style, region_chrome, running_spans};
mod db;
mod footer;
mod http;
mod kv_table;
mod request_line;
mod shell;
mod tab_bar;

/// What a leaf paints with besides its pane: whether it has the focus
/// (and so the visual selection and the running chip), and the server
/// state its fields are colored from.
#[derive(Clone, Copy)]
pub(super) struct Paint<'a> {
    pub focused: bool,
    pub visual_overlay: Option<crate::ui::VisualOverlay>,
    pub running: Option<&'a str>,
    pub lsp: &'a crate::lsp::LspHost,
}

/// What a block's region renderers read: the block as parsed (draft
/// first) and as its card paints it, and where the focus is.
struct BlockCtx<'a> {
    pub parsed: &'a ParsedView,
    /// Run state and result live here.
    pub node: &'a BlockNode,
    pub pane: &'a Pane,
    /// The pane has the focus.
    pub focused: bool,
    pub region: usize,
    pub visual_overlay: Option<crate::ui::VisualOverlay>,
    pub running: Option<&'a str>,
    /// Keys the result-tab choice and the result scroll.
    pub key: BlockId,
}

impl BlockCtx<'_> {
    fn region_focused(&self, region: usize) -> bool {
        self.focused && self.region == region
    }

    /// The selected result sub-tab, shared with the DOC view.
    fn result_tab(&self, ctx: &BlocksRenderCtx<'_>) -> crate::app::ResultPanelTab {
        ctx.result_tabs
            .get(&self.key)
            .copied()
            .unwrap_or(crate::app::ResultPanelTab::Result)
    }
}

pub(super) fn render_leaf(
    frame: &mut Frame,
    area: Rect,
    leaf: &Pane,
    paint: Paint<'_>,
    ctx: &mut BlocksRenderCtx<'_>,
) {
    // No pane frame: the block's card is the frame.
    if area.width == 0 || area.height == 0 {
        return;
    }

    let Some(target) = leaf.block_selected else {
        paint_empty_state(frame, area);
        return;
    };
    let Some(ws) = ctx.workspace else {
        paint_empty_state(frame, area);
        return;
    };
    let Some(file) = ws.index.files.get(target.file_idx) else {
        paint_missing(frame, area);
        return;
    };
    let Some(block) = file.blocks.get(target.block_idx) else {
        paint_missing(frame, area);
        return;
    };

    render_block(frame, area, file, block, leaf, paint, ctx);
}

fn paint_empty_state(frame: &mut Frame, area: Rect) {
    paint_centered(
        frame,
        area,
        &[
            "Select a block from the sidebar".into(),
            "Enter on a block opens it here · Tab cycles regions".into(),
        ],
    );
}

/// `lines` centered in `area`, the first one bold, all muted. Empty
/// states of a pane or a region use it.
fn paint_centered(frame: &mut Frame, area: Rect, lines: &[String]) {
    let muted = Style::default().fg(crate::ui::palette::muted());
    let top = area.y + area.height.saturating_sub(lines.len() as u16) / 2;
    for (i, text) in lines.iter().enumerate() {
        let y = top + i as u16;
        if y >= area.y + area.height {
            break;
        }
        let style = if i == 0 {
            muted.add_modifier(Modifier::BOLD)
        } else {
            muted
        };
        let row = Rect {
            x: area.x,
            y,
            width: area.width,
            height: 1,
        };
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(text.clone(), style)))
                .alignment(ratatui::layout::Alignment::Center),
            row,
        );
    }
}

/// "No result yet / press r to run", with the configured run key.
fn paint_not_run(frame: &mut Frame, area: Rect, what: &str, run_key: &str) {
    paint_centered(
        frame,
        area,
        &[format!("No {what} yet"), format!("press {run_key} to run")],
    );
}

fn paint_missing(frame: &mut Frame, area: Rect) {
    if area.height < 1 {
        return;
    }
    let muted = Style::default().fg(crate::ui::palette::muted());
    let line = Line::from(Span::styled(
        "(block missing — vault changed?)".to_string(),
        muted,
    ));
    frame.render_widget(Paragraph::new(line), area);
}

fn render_block(
    frame: &mut Frame,
    area: Rect,
    file: &FileBlocks,
    block: &BlockMeta,
    pane: &Pane,
    paint: Paint<'_>,
    ctx: &mut BlocksRenderCtx<'_>,
) {
    let dirty = pane
        .block_draft
        .as_deref()
        .is_some_and(|d| d.is_for(&file.path, block.line_start, &block.block_type));
    let mut parsed = load_view(ctx.vault, file, block, pane);
    let source = crate::lsp::blocks::pane_doc(ctx.vault, file, block, pane);
    if let Some((uri, doc)) = &source {
        parsed.marks = FieldMarks::of(doc, uri, paint.lsp);
    }
    let usage = footer::compute_footer_lines(source.as_ref(), paint.lsp, &parsed);

    let mut card_area = area;
    if pane.tab_count() > 1 && area.height > 1 {
        let strip = Rect { height: 1, ..area };
        tab_bar::render_tab_bar(frame, strip, pane, paint.focused, ctx);
        card_area = Rect {
            y: area.y + 1,
            height: area.height - 1,
            ..area
        };
    }
    let node = view::card_node(ctx.vault, file, block, pane);
    let inner = crate::ui::blocks::card_frame(frame, card_area, &node.state, paint.focused);
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    let is_http = block.block_type == "http";
    let rows = card::card_rows(inner, is_http, usage.len() as u16);
    if paint.focused {
        *ctx.focused_pane = Some(crate::ui::blocks_view::FocusedPane::Blocks {
            header: rows.header,
        });
    }
    let region = pane.block_region;
    // The request line shows an HTTP block's focused first region; the
    // others name it in the header.
    let header = crate::ui::blocks::HeaderState {
        target_focused: paint.focused && region == 0 && !is_http,
        dirty,
    };
    crate::ui::blocks::render_header_bar(
        frame,
        rows.header,
        &node,
        ctx.connection_names,
        &ctx.hints,
        header,
    );
    if let Some(footer) = rows.footer {
        crate::ui::blocks::render_footer_bar(
            frame,
            footer,
            &node,
            ctx.connection_names,
            &ctx.hints,
        );
    }
    let b = BlockCtx {
        parsed: &parsed,
        node: &node,
        pane,
        focused: paint.focused,
        region,
        visual_overlay: paint.visual_overlay,
        running: paint.running,
        key: block_node_id(file, block),
    };
    if let Some(line) = rows.line {
        request_line::render_request_line(frame, line, &b, ctx);
    }
    if block.block_type == "http" {
        http::render_http_regions(frame, rows.body, &b, ctx);
    } else if block.block_type == "shell" {
        shell::render_shell_regions(frame, rows.body, &b, ctx);
    } else if block.block_type.starts_with("db") {
        db::render_db_regions(frame, rows.body, &b, ctx);
    } else {
        render_fallback(frame, card::inset(rows.body, 0), &parsed.raw);
    }
    footer::render_block_usage_footer(frame, card::inset(rows.usage, 0), &usage);
}

/// Publish `cell` (the focused field's first cell) for popups about that
/// field — the hover — while nothing is being edited, so they open under
/// the field instead of over it. An open edit publishes its caret instead,
/// and only the focused pane publishes: the slot is shared by every pane.
pub(super) fn nav_anchor(
    pane: &Pane,
    focused: bool,
    cell: (u16, u16),
    ctx: &mut BlocksRenderCtx<'_>,
) {
    if focused && pane.block_edit.is_none() {
        *ctx.popup_cursor_cell = Some(cell);
    }
}

/// Render a multi-line value (HTTP body, DB query, shell command)
/// borderless into `inner`, colored by the server's marks for `field`.
/// In EDIT it paints the buffer and places the caret.
#[allow(clippy::too_many_arguments)]
fn render_multiline_region(
    frame: &mut Frame,
    inner: Rect,
    field: EditField,
    marks: &FieldMarks,
    fallback: &str,
    placeholder: &str,
    pane: &Pane,
    visual_overlay: Option<crate::ui::VisualOverlay>,
) -> Option<(u16, u16)> {
    if inner.width == 0 || inner.height == 0 {
        return None;
    }
    let active_edit = pane.block_edit.as_ref().filter(|e| e.field == field);
    let mut pan: u16 = 0;
    let mut top: u16 = 0;
    let mut styled = true;
    let (text, caret): (String, Option<(u16, u16)>) = if let Some(edit) = active_edit {
        let text = edit.current_text();
        let (row, col) = edit_cursor_row_col(edit);
        // Stateless pan derived from the caret each frame, on both
        // axes — `follow_x` is axis-agnostic, so it also keeps the
        // caret's ROW inside a region shorter than the body.
        let line = text.split('\n').nth(row).unwrap_or("");
        let cursor_x = crate::buffer::viewport2d::display_col(line.chars(), col);
        pan = crate::buffer::viewport2d::follow_x(0, inner.width, cursor_x);
        top = crate::buffer::viewport2d::follow_x(0, inner.height, row as u16);
        let cy = inner.y.saturating_add((row as u16).saturating_sub(top));
        let caret = crate::buffer::viewport2d::project_x(cursor_x, pan, inner.x, inner.width)
            .map(|cx| (cx, cy));
        (text, caret)
    } else if fallback.is_empty() {
        styled = false;
        (placeholder.to_string(), None)
    } else {
        (fallback.to_string(), None)
    };
    // Marks style chars without adding any, so the caret column and the
    // visual-selection overlay still map 1:1 onto the text.
    let rendered: Vec<Line<'static>> = text
        .split('\n')
        .enumerate()
        .map(|(i, l)| {
            if styled {
                marks.line(&field, i, 0, l, Style::default())
            } else {
                Line::from(Span::raw(l.to_string()))
            }
        })
        .collect();
    frame.render_widget(Paragraph::new(rendered).scroll((top, pan)), inner);
    if let Some((cx, cy)) = caret {
        if cx < inner.x + inner.width && cy < inner.y + inner.height {
            frame.set_cursor_position((cx, cy));
        }
    }
    // Visual-mode selection overlay over the multi-line text. Only
    // paints while EDIT is active and the engine is in Visual /
    // VisualLine on the sub-doc.
    if let (Some(edit), Some(overlay)) = (active_edit, visual_overlay) {
        crate::ui::overlay_visual_selection(frame, inner, &edit.doc, top, pan, overlay);
    }
    caret
}

/// `text` windowed to `width` columns from column `left`, with the
/// number of chars the window starts past.
fn windowed(text: &str, left: u16, width: u16) -> (usize, &str) {
    let shown = crate::buffer::viewport2d::window_slice(text, left, width);
    if shown.is_empty() {
        return (0, shown);
    }
    // `window_slice` returns a subslice of `text`.
    let start = shown.as_ptr() as usize - text.as_ptr() as usize;
    (text[..start].chars().count(), shown)
}

fn render_fallback(frame: &mut Frame, area: Rect, raw: &str) {
    let lines: Vec<Line<'static>> = raw
        .lines()
        .map(|l| Line::from(Span::raw(l.to_string())))
        .collect();
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), area);
}

pub(super) fn paint_picker_overlay(frame: &mut Frame, area: Rect, n: usize) {
    if area.width < 1 || area.height < 1 {
        return;
    }
    let letter = if (1..=26).contains(&n) {
        (b'A' + (n - 1) as u8) as char
    } else {
        '?'
    };
    // Single full-width band centered vertically — minimal chrome,
    // unmistakable: solid accent bg across the whole pane width with
    // the bold letter at the horizontal centre.
    let band_y = area.y + area.height / 2;
    let fill_style = Style::default()
        .bg(crate::ui::palette::accent())
        .fg(crate::ui::palette::popup_bg());
    let buf = frame.buffer_mut();
    for x in area.x..area.x + area.width {
        if let Some(cell) = buf.cell_mut((x, band_y)) {
            cell.set_symbol(" ");
            cell.set_style(fill_style);
        }
    }
    let letter_x = area.x + area.width / 2;
    if let Some(cell) = buf.cell_mut((letter_x, band_y)) {
        cell.set_symbol(&letter.to_string());
        cell.set_style(fill_style.add_modifier(Modifier::BOLD));
    }
}

#[cfg(test)]
#[path = "region_tests.rs"]
mod tests;
