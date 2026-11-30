use super::*;
use crate::app::KvList;

#[allow(clippy::too_many_arguments)]
pub(super) fn render_http_regions(
    frame: &mut Frame,
    area: Rect,
    region: usize,
    parsed: &ParsedView,
    pane: &Pane,
    pane_focused: bool,
    visual_overlay: Option<crate::ui::VisualOverlay>,
    running: Option<&str>,
    file: &FileBlocks,
    block: &BlockMeta,
    ctx: &mut BlocksRenderCtx<'_>,
) {
    let body_rows = pane
        .block_edit
        .as_ref()
        .filter(|e| matches!(e.field, EditField::HttpBody))
        .map(|e| e.current_text().split('\n').count())
        .unwrap_or_else(|| parsed.body.lines().count());
    let input_rows = parsed
        .headers
        .len()
        .max(parsed.params.len())
        .max(body_rows)
        .max(1) as u16;
    let (req_area, resp_area) =
        super::super::layout::split_regions(frame, area, ctx.layout, input_rows);
    let chunks = [req_area, resp_area];

    // Request region: Params │ Headers │ Body, one region each (4, 1,
    // 2). Params are the URL's query, so focus on the URL line (0)
    // shows them when there are any; otherwise the card keeps the last
    // tab the user visited.
    let req_focused = pane_focused && crate::pane::req_tab_for_region(region).is_some();
    let active_cell = match region {
        0 if !parsed.params.is_empty() => 0,
        crate::app::HTTP_PARAMS_REGION => 0,
        1 => 1,
        2 => 2,
        _ => match pane.block_req_tab {
            1 => 2,
            2 => 0,
            _ => 1,
        },
    };
    let inner = region_frame(frame, chunks[0], req_focused);
    if inner.width > 0 && inner.height > 0 {
        let parts = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Length(1), Constraint::Min(0)])
            .split(inner);
        render_region_tabs(
            frame,
            parts[0],
            "Request",
            &[
                TabCell::counted("Params", parsed.params.len()),
                TabCell::counted("Headers", parsed.headers.len()),
                TabCell {
                    label: "Body".into(),
                    detail: body_hint(parsed),
                    empty: parsed.body.trim().is_empty(),
                },
            ],
            active_cell,
            req_focused,
            Vec::new(),
        );
        if parts[1].height > 0 {
            if active_cell == 0 {
                render_kv_region(
                    frame,
                    parts[1],
                    region == crate::app::HTTP_PARAMS_REGION,
                    pane_focused,
                    KvList::Params,
                    &parsed.params,
                    &parsed.marks,
                    pane,
                    visual_overlay,
                    ctx,
                );
            } else if active_cell == 2 {
                let body_caret = render_multiline_region(
                    frame,
                    parts[1],
                    EditField::HttpBody,
                    &parsed.marks,
                    &parsed.body,
                    "(no body)",
                    pane,
                    visual_overlay,
                );
                match body_caret {
                    Some(cell) => *ctx.popup_cursor_cell = Some(cell),
                    None => nav_anchor(pane, req_focused, (parts[1].x, parts[1].y), ctx),
                }
            } else {
                render_kv_region(
                    frame,
                    parts[1],
                    region == 1,
                    pane_focused,
                    KvList::Headers,
                    &parsed.headers,
                    &parsed.marks,
                    pane,
                    visual_overlay,
                    ctx,
                );
            }
        }
    }

    render_http_response_region(
        frame,
        chunks[1],
        parsed,
        pane_focused && region == 3,
        file,
        block,
        pane,
        ctx,
        running,
    );
}

/// `json` / `xml` / `form` / `text` for a non-empty body: from an
/// enabled `Content-Type` header, else from the body's first char.
pub(super) fn body_hint(parsed: &ParsedView) -> Option<String> {
    let body = parsed.body.trim();
    if body.is_empty() {
        return None;
    }
    let content_type = parsed
        .headers
        .iter()
        .find(|(k, _, enabled)| *enabled && k.eq_ignore_ascii_case("content-type"))
        .map(|(_, v, _)| v.to_ascii_lowercase())
        .unwrap_or_default();
    let hint = if content_type.contains("json") {
        "json"
    } else if content_type.contains("xml") {
        "xml"
    } else if content_type.contains("x-www-form-urlencoded") {
        "form"
    } else if body.starts_with(['{', '[']) {
        "json"
    } else {
        "text"
    };
    Some(hint.to_string())
}

/// Response sub-tabs. With a result, Headers / Cookies carry their
/// count and dim when empty; before a run every tab is dimmed.
pub(super) fn response_tab_cells(
    variants: &[crate::app::ResultPanelTab],
    result: Option<&serde_json::Value>,
) -> Vec<TabCell> {
    use crate::app::ResultPanelTab;
    let count = |key: &str| {
        result.and_then(|r| r.get(key)).map_or(0, |v| match v {
            serde_json::Value::Array(a) => a.len(),
            serde_json::Value::Object(o) => o.len(),
            _ => 0,
        })
    };
    variants
        .iter()
        .map(|t| {
            let label = t.label_for("http");
            match (t, result) {
                (_, None) => TabCell::plain(label).dimmed(true),
                (ResultPanelTab::Messages, Some(_)) => TabCell::counted(label, count("headers")),
                (ResultPanelTab::Plan, Some(_)) => TabCell::counted(label, count("cookies")),
                _ => TabCell::plain(label),
            }
        })
        .collect()
}

/// `[3] RESPONSE` — tab strip (Body / Headers / Cookies / Timing / Raw)
/// over the shared `ResultPanelTab`; content is delegated to the DOC
/// view's `render_http_response_panel` so highlighting is identical.
#[allow(clippy::too_many_arguments)]
fn render_http_response_region(
    frame: &mut Frame,
    area: Rect,
    parsed: &ParsedView,
    focused: bool,
    file: &FileBlocks,
    block: &BlockMeta,
    pane: &Pane,
    ctx: &mut BlocksRenderCtx<'_>,
    running: Option<&str>,
) {
    let inner = region_frame(frame, area, focused);
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    // Shared, BlockId-keyed selection — same map the DOC view cycles, so
    // a sub-tab choice carries across views/panes for the same block.
    let tab = ctx
        .result_tabs
        .get(&block_node_id(file, block))
        .copied()
        .unwrap_or(crate::app::ResultPanelTab::Result);
    let variants = crate::app::ResultPanelTab::variants_for("http");
    let labels = response_tab_cells(variants, parsed.cached_json.as_ref());
    let active_cell = variants.iter().position(|t| *t == tab).unwrap_or(0);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Min(0)])
        .split(inner);
    let status = if running.is_some() {
        Vec::new()
    } else {
        run_status::run_status_spans(parsed, true)
    };
    render_region_tabs(
        frame,
        chunks[0],
        "Response",
        &labels,
        active_cell,
        focused,
        status,
    );
    if chunks[1].height == 0 {
        return;
    }
    if let Some(label) = running {
        frame.render_widget(Paragraph::new(label.to_string()), chunks[1]);
        return;
    }
    // Results live only in the in-memory pane Document; disk has none.
    match block_node_from_pane(ctx.vault, pane, file, block)
        .or_else(|| load_block_node(ctx.vault, file, block))
    {
        Some(b) if b.cached_result.is_some() => {
            crate::ui::blocks::http_panel::response::render_http_response_panel(
                frame, chunks[1], &b, tab,
            );
        }
        _ => {
            paint_not_run(frame, chunks[1], "response", &ctx.run_key);
        }
    }
}

/// A Params or Headers table: `[x] key  value` rows, the focused cell
/// lifted, the cell under edit showing its buffer and caret, disabled
/// rows muted and struck through.
#[allow(clippy::too_many_arguments)]
fn render_kv_region(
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
            KvList::Params => "  (no query params)",
            KvList::Headers => "  (no headers)",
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
    let cursor_row = if focused { pane.block_row } else { usize::MAX };
    let cursor_col = if focused { pane.block_col } else { usize::MAX };
    let edit_row_col = edit_cell;
    // Stateless per-frame pan for the edited cell: keeps the caret
    // visible inside the cell instead of letting a long value wrap to
    // the next visual row (which would desync the caret's row math).
    let leading = 4u16; // `[x] ` marker
    let cell_width = |col: usize| -> u16 {
        if col == 0 {
            key_w
        } else {
            inner.width.saturating_sub(leading + key_w + 2)
        }
    };
    let edit_pan = pane
        .block_edit
        .as_ref()
        .zip(edit_row_col)
        .map(|(e, (_row, col))| {
            let (_dr, dc) = edit_cursor_row_col(e);
            let cursor_x = crate::buffer::viewport2d::display_col(e.current_text().chars(), dc);
            crate::buffer::viewport2d::follow_x(0, cell_width(col), cursor_x)
        })
        .unwrap_or(0);
    let mut lines: Vec<Line<'static>> = Vec::with_capacity(rows.len());
    let edit_text = pane
        .block_edit
        .as_ref()
        .map(|e| e.current_text())
        .unwrap_or_default();
    for (i, (k, v, enabled)) in rows.iter().enumerate() {
        // `(chars skipped, text shown)` per cell. The edited cell is
        // windowed to its width so the caret pan and the painted text
        // stay in lock-step (Wrap ignores Paragraph::scroll, so the
        // slice happens here).
        let mut key_text = (0, k.as_str());
        let mut value_text = (0, v.as_str());
        if let Some((_, col)) = edit_row_col.filter(|(row, _)| *row == i) {
            let shown = windowed(&edit_text, edit_pan, cell_width(col));
            if col == 0 {
                key_text = shown;
            } else {
                value_text = shown;
            }
        }
        let key_field = crate::app::EditField::kv(list, i, 0);
        let value_field = crate::app::EditField::kv(list, i, 1);
        let key_focused = cursor_row == i && cursor_col == 0;
        let value_focused = cursor_row == i && cursor_col == 1;
        // Disabled rows read muted + struck through so they signal "won't be
        // sent" even where the terminal can't draw strikethrough (the muted
        // color carries it); the focus underline still shows through.
        let dim = |base: Style| {
            if *enabled {
                base
            } else {
                base.fg(crate::ui::palette::muted())
                    .add_modifier(Modifier::CROSSED_OUT)
            }
        };
        // Focused cell lifts to `block_active_bg` so the user always knows
        // which field will receive their next keystroke — without the bg the
        // caret on an empty cell is invisible.
        let active_bg = crate::ui::palette::block_active_bg();
        let lift = |base: Style, focused: bool| {
            if focused {
                base.bg(active_bg)
            } else {
                base
            }
        };
        let key_style = lift(dim(field_style(key_focused)), key_focused);
        let value_style = lift(dim(field_style(value_focused)), value_focused);
        let marker = if *enabled { "[x] " } else { "[ ] " };
        let mut row_spans = vec![Span::styled(
            marker,
            Style::default().fg(crate::ui::palette::muted()),
        )];
        // Enabled cells take the server's marks over their style, the
        // cell under edit included; disabled cells stay plain so the
        // muted/strike reads uniformly.
        let cell = |field: &crate::app::EditField, (skip, text): (usize, &str), style| {
            if *enabled {
                marks.line(field, 0, skip, text, style).spans
            } else {
                vec![Span::styled(text.to_string(), style)]
            }
        };
        let key_chars = key_text.1.chars().count();
        row_spans.extend(cell(&key_field, key_text, key_style));
        row_spans.push(Span::styled(
            " ".repeat((key_w as usize).saturating_sub(key_chars)),
            key_style,
        ));
        row_spans.push(Span::raw("  "));
        // An empty focused or edited value cell pads to a visible width
        // so the lifted bg actually shows.
        const EMPTY_VALUE_PAD: usize = 16;
        let padded = value_text.1.is_empty()
            && (edit_row_col == Some((i, 1)) || (value_focused && *enabled));
        if padded {
            row_spans.push(Span::styled(" ".repeat(EMPTY_VALUE_PAD), value_style));
        } else {
            row_spans.extend(cell(&value_field, value_text, value_style));
        }
        lines.push(Line::from(row_spans));
    }
    if focused {
        lines.push(add_row_hint(list));
    }
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);
    if cursor_row < rows.len() {
        let x = if cursor_col == 0 {
            inner.x + leading
        } else {
            inner.x + leading + key_w + 2
        };
        let y = inner.y.saturating_add(cursor_row as u16);
        nav_anchor(
            pane,
            pane_focused && y < inner.y + inner.height,
            (x, y),
            ctx,
        );
    }
    // Place the terminal caret at the edited field's cursor column,
    // accounting for the leading padding and the key column width.
    if let Some((edit, (row, col))) = pane.block_edit.as_ref().zip(edit_cell) {
        if row >= rows.len() {
            return;
        }
        let row_y = inner.y.saturating_add(row as u16);
        if row_y >= inner.y + inner.height {
            return;
        }
        // Marker (`[x] `) + key column precede the value cell.
        let (_doc_row, doc_col) = edit_cursor_row_col(edit);
        let cursor_x = crate::buffer::viewport2d::display_col(edit.current_text().chars(), doc_col);
        let base_x = if col == 0 {
            inner.x + leading
        } else {
            inner.x + leading + key_w + 2
        };
        if let Some(cx) =
            crate::buffer::viewport2d::project_x(cursor_x, edit_pan, base_x, cell_width(col))
        {
            frame.set_cursor_position((cx, row_y));
            // Publish the cell so the completion popup anchors under THIS
            // pane's header value (not the editor area's leftmost column).
            *ctx.popup_cursor_cell = Some((cx, row_y));
        }
        // Visual selection overlay over the edited field's cell.
        if let Some(overlay) = visual_overlay {
            let cell_area = ratatui::layout::Rect {
                x: base_x,
                y: row_y,
                width: cell_width(col),
                height: 1,
            };
            crate::ui::overlay_visual_selection(frame, cell_area, &edit.doc, 0, edit_pan, overlay);
        }
    }
}

/// Dim affordance shown under a focused table — surfaces the
/// otherwise-invisible "press `o` to add a row".
fn add_row_hint(list: KvList) -> Line<'static> {
    Line::from(vec![
        Span::raw("  "),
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
