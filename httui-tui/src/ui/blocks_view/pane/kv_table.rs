//! An HTTP card's Params or Headers table: `[x] key  value` rows, the
//! focused cell underlined in the accent color, the cell under edit
//! showing its buffer and caret, disabled rows muted and struck through.

use super::*;
use crate::app::KvList;

/// `[x] ` before each row.
const MARKER_W: u16 = 4;
/// Cells an empty focused or edited value still takes, so its
/// underline shows where the next keystroke goes.
const EMPTY_VALUE_PAD: usize = 16;

#[allow(clippy::too_many_arguments)]
pub(super) fn render_kv_region(
    frame: &mut Frame,
    inner: Rect,
    focused: bool,
    pane_focused: bool,
    list: KvList,
    rows: &[(String, String, bool)],
    marks: &FieldMarks,
    pane: &Pane,
    visual_overlay: Option<crate::ui::VisualOverlay>,
    ctx: &mut BlocksRenderCtx<'_>,
) {
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    let edit_cell = pane
        .block_edit
        .as_ref()
        .and_then(|e| e.field.kv_cell())
        .filter(|(l, _, _)| *l == list)
        .map(|(_, row, col)| (row, col));
    if rows.is_empty() && edit_cell.is_none() {
        let muted = Style::default().fg(crate::ui::palette::muted());
        let empty = match list {
            KvList::Params => "(no query params)",
            KvList::Headers => "(no headers)",
        };
        let mut lines = vec![Line::from(Span::styled(empty, muted))];
        if focused {
            lines.push(add_row_hint(list));
        }
        frame.render_widget(Paragraph::new(lines), inner);
        nav_anchor(pane, pane_focused && focused, (inner.x, inner.y), ctx);
        return;
    }
    let key_w: u16 = rows
        .iter()
        .map(|(k, _, _)| k.chars().count() as u16)
        .max()
        .unwrap_or(8)
        .max(8);
    let cursor = focused.then_some((pane.block_row, pane.block_col));
    let cell_x = |col: usize| {
        if col == 0 {
            inner.x + MARKER_W
        } else {
            inner.x + MARKER_W + key_w + 2
        }
    };
    let cell_width = |col: usize| -> u16 {
        if col == 0 {
            key_w
        } else {
            inner.width.saturating_sub(MARKER_W + key_w + 2)
        }
    };
    // Stateless per-frame pan for the edited cell: keeps the caret
    // visible inside the cell instead of letting a long value wrap to
    // the next visual row (which would desync the caret's row math).
    let edit_pan = pane
        .block_edit
        .as_ref()
        .zip(edit_cell)
        .map(|(e, (_row, col))| {
            let (_dr, dc) = edit_cursor_row_col(e);
            let cursor_x = crate::buffer::viewport2d::display_col(e.current_text().chars(), dc);
            crate::buffer::viewport2d::follow_x(0, cell_width(col), cursor_x)
        })
        .unwrap_or(0);
    let edit_text = pane
        .block_edit
        .as_ref()
        .map(|e| e.current_text())
        .unwrap_or_default();
    let mut lines: Vec<Line<'static>> = Vec::with_capacity(rows.len() + 1);
    for (i, (k, v, enabled)) in rows.iter().enumerate() {
        // `(chars skipped, text shown)` per cell. The edited cell is
        // windowed to its width so the caret pan and the painted text
        // stay in lock-step (Wrap ignores Paragraph::scroll, so the
        // slice happens here).
        let mut key_text = (0, k.as_str());
        let mut value_text = (0, v.as_str());
        if let Some((_, col)) = edit_cell.filter(|(row, _)| *row == i) {
            let shown = windowed(&edit_text, edit_pan, cell_width(col));
            if col == 0 {
                key_text = shown;
            } else {
                value_text = shown;
            }
        }
        let editing = |col: usize| edit_cell == Some((i, col));
        let is_focused = |col: usize| cursor == Some((i, col)) || editing(col);
        // Disabled rows read muted + struck through so they signal "won't be
        // sent" even where the terminal can't draw strikethrough (the muted
        // color carries it); the focus underline still shows through.
        let style = |col: usize| {
            let base = if is_focused(col) {
                focus_style()
            } else {
                Style::default()
            };
            if *enabled {
                base
            } else {
                base.fg(crate::ui::palette::muted())
                    .add_modifier(Modifier::CROSSED_OUT)
            }
        };
        let marker = if *enabled { "[x] " } else { "[ ] " };
        let mut row_spans = vec![Span::styled(
            marker,
            Style::default().fg(crate::ui::palette::muted()),
        )];
        // Enabled cells take the server's marks over their style, the
        // cell under edit included; disabled cells stay plain so the
        // muted/strike reads uniformly.
        let cell = |col: usize, (skip, text): (usize, &str)| {
            let field = crate::app::EditField::kv(list, i, col);
            if *enabled {
                marks.line(&field, 0, skip, text, style(col)).spans
            } else {
                vec![Span::styled(text.to_string(), style(col))]
            }
        };
        let key_chars = key_text.1.chars().count();
        row_spans.extend(cell(0, key_text));
        row_spans.push(Span::styled(
            " ".repeat((key_w as usize).saturating_sub(key_chars)),
            style(0),
        ));
        row_spans.push(Span::raw("  "));
        let padded = value_text.1.is_empty() && (editing(1) || (is_focused(1) && *enabled));
        if padded {
            row_spans.push(Span::styled(" ".repeat(EMPTY_VALUE_PAD), style(1)));
        } else {
            row_spans.extend(cell(1, value_text));
        }
        lines.push(Line::from(row_spans));
    }
    if focused {
        lines.push(add_row_hint(list));
    }
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);
    if let Some((row, col)) = cursor.filter(|(row, _)| *row < rows.len()) {
        let y = inner.y.saturating_add(row as u16);
        nav_anchor(
            pane,
            pane_focused && y < inner.y + inner.height,
            (cell_x(col), y),
            ctx,
        );
    }
    // Place the terminal caret at the edited field's cursor column,
    // past the marker and, for a value, the key column.
    let Some((edit, (row, col))) = pane.block_edit.as_ref().zip(edit_cell) else {
        return;
    };
    let row_y = inner.y.saturating_add(row as u16);
    if row >= rows.len() || row_y >= inner.y + inner.height {
        return;
    }
    let (_doc_row, doc_col) = edit_cursor_row_col(edit);
    let cursor_x = crate::buffer::viewport2d::display_col(edit.current_text().chars(), doc_col);
    if let Some(cx) =
        crate::buffer::viewport2d::project_x(cursor_x, edit_pan, cell_x(col), cell_width(col))
    {
        frame.set_cursor_position((cx, row_y));
        // The completion popup anchors under THIS pane's cell, not the
        // editor area's leftmost column.
        *ctx.popup_cursor_cell = Some((cx, row_y));
    }
    if let Some(overlay) = visual_overlay {
        let cell_area = Rect {
            x: cell_x(col),
            y: row_y,
            width: cell_width(col),
            height: 1,
        };
        crate::ui::overlay_visual_selection(frame, cell_area, &edit.doc, 0, edit_pan, overlay);
    }
}

/// Dim affordance shown under a focused table — surfaces the
/// otherwise-invisible "press `o` to add a row".
fn add_row_hint(list: KvList) -> Line<'static> {
    Line::from(vec![
        Span::styled(
            format!("＋ add {}", list.noun()),
            Style::default().fg(crate::ui::palette::muted()),
        ),
        Span::raw("   "),
        Span::styled(
            "o",
            Style::default()
                .fg(crate::ui::palette::accent())
                .add_modifier(Modifier::BOLD),
        ),
    ])
}
