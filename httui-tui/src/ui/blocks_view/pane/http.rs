use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn render_http_regions(
    frame: &mut Frame,
    area: Rect,
    region: usize,
    parsed: &ParsedView,
    block_type: &str,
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

    // Request region: Params │ Headers │ Body. Headers and Body follow
    // their regions (1, 2). Params are the URL's query, so focus on the
    // URL line (0) shows them when there are any; otherwise the card
    // keeps the last tab the user visited.
    let req_focused = pane_focused && (region == 1 || region == 2);
    let active_cell = match region {
        0 if !parsed.params.is_empty() => 0,
        1 => 1,
        2 => 2,
        _ => 1 + pane.block_req_tab.min(1),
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
                render_params_rows(frame, parts[1], &parsed.params);
            } else if active_cell == 2 {
                let body_caret = render_multiline_region(
                    frame,
                    parts[1],
                    block_type,
                    region == 2,
                    &parsed.body,
                    "(no body)",
                    pane,
                    pane_focused,
                    |f| matches!(f, EditField::HttpBody),
                    visual_overlay,
                );
                if let Some(cell) = body_caret {
                    *ctx.popup_cursor_cell = Some(cell);
                }
            } else {
                render_headers_region(
                    frame,
                    parts[1],
                    region == 1,
                    parsed,
                    pane,
                    pane_focused,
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

/// Query parameters, read-only: `[x] key  value` rows aligned like
/// Headers. They are edited on the URL (`?k=v`) or in DOC view.
pub(super) fn render_params_rows(
    frame: &mut Frame,
    inner: Rect,
    params: &[(String, String, bool)],
) {
    let muted = Style::default().fg(crate::ui::palette::muted());
    if params.is_empty() {
        let line = Line::from(Span::styled("  (no query params)", muted));
        frame.render_widget(Paragraph::new(line), inner);
        return;
    }
    let key_w = params
        .iter()
        .map(|(k, _, _)| k.chars().count())
        .max()
        .unwrap_or(0)
        .max(8);
    let lines: Vec<Line<'static>> = params
        .iter()
        .map(|(k, v, enabled)| {
            let marker = if *enabled { "[x] " } else { "[ ] " };
            let mut spans = vec![
                Span::styled(marker, muted),
                Span::styled(
                    format!("{k:<key_w$}"),
                    if *enabled {
                        Style::default()
                    } else {
                        muted.add_modifier(Modifier::CROSSED_OUT)
                    },
                ),
                Span::raw("  "),
            ];
            if *enabled {
                spans.extend(refs_spans(v, false));
            } else {
                spans.push(Span::styled(
                    v.clone(),
                    muted.add_modifier(Modifier::CROSSED_OUT),
                ));
            }
            Line::from(spans)
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), inner);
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
            frame.render_widget(Paragraph::new("(no response — press r to run)"), chunks[1]);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_headers_region(
    frame: &mut Frame,
    inner: Rect,
    focused: bool,
    parsed: &ParsedView,
    pane: &Pane,
    pane_focused: bool,
    visual_overlay: Option<crate::ui::VisualOverlay>,
    ctx: &mut BlocksRenderCtx<'_>,
) {
    let _ = pane_focused;
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    if parsed.headers.is_empty() && pane.block_edit.is_none() {
        let muted = Style::default().fg(crate::ui::palette::muted());
        let mut lines = vec![Line::from(Span::styled("  (no headers)", muted))];
        if focused {
            lines.push(add_header_hint());
        }
        frame.render_widget(Paragraph::new(lines), inner);
        return;
    }
    let key_w: u16 = parsed
        .headers
        .iter()
        .map(|(k, _, _)| k.chars().count() as u16)
        .max()
        .unwrap_or(8)
        .max(8);
    let cursor_row = if focused { pane.block_row } else { usize::MAX };
    let cursor_col = if focused { pane.block_col } else { usize::MAX };
    let edit_row_col = pane.block_edit.as_ref().and_then(|e| match e.field {
        EditField::HttpHeaderKey(r) => Some((r, 0usize)),
        EditField::HttpHeaderValue(r) => Some((r, 1usize)),
        _ => None,
    });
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
    let mut lines: Vec<Line<'static>> = Vec::with_capacity(parsed.headers.len());
    for (i, (k, v, enabled)) in parsed.headers.iter().enumerate() {
        let mut key_text = k.clone();
        let mut value_text = v.clone();
        if let Some((row, col)) = edit_row_col {
            if row == i {
                let buf = pane
                    .block_edit
                    .as_ref()
                    .map(|e| e.current_text())
                    .unwrap_or_default();
                // Window the edited cell to its width so the caret pan
                // and the painted text stay in lock-step (Wrap ignores
                // Paragraph::scroll, so the slice happens here).
                let buf = crate::buffer::viewport2d::window_slice(&buf, edit_pan, cell_width(col))
                    .to_string();
                if col == 0 {
                    key_text = buf;
                } else {
                    value_text = buf;
                }
            }
        }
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
        let padded_key = format!("{key_text:<width$}", width = key_w as usize);
        let mut row_spans = vec![
            Span::styled(marker, Style::default().fg(crate::ui::palette::muted())),
            Span::styled(padded_key, key_style),
            Span::raw("  "),
        ];
        // The cell under edit shows the raw buffer (caret tracked below);
        // enabled idle cells chip `{{ref}}` like the DOC view; disabled cells
        // stay plain so the muted/strike reads uniformly. An empty focused
        // value cell pads to a visible width so the lifted bg actually shows.
        const EMPTY_VALUE_PAD: usize = 16;
        if edit_row_col == Some((i, 1)) {
            let display = if value_text.is_empty() {
                " ".repeat(EMPTY_VALUE_PAD)
            } else {
                value_text
            };
            row_spans.push(Span::styled(display, value_style));
        } else if *enabled {
            if value_focused && value_text.is_empty() {
                row_spans.push(Span::styled(" ".repeat(EMPTY_VALUE_PAD), value_style));
            } else {
                let mut spans = refs_spans(&value_text, value_focused);
                if value_focused {
                    for s in &mut spans {
                        s.style = s.style.bg(active_bg);
                    }
                }
                row_spans.extend(spans);
            }
        } else {
            row_spans.push(Span::styled(value_text, value_style));
        }
        lines.push(Line::from(row_spans));
    }
    if focused {
        lines.push(add_header_hint());
    }
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);
    // Place the terminal caret at the edited field's cursor column,
    // accounting for the leading padding and the key column width.
    if let Some(edit) = pane.block_edit.as_ref() {
        let (row, col) = match edit.field {
            EditField::HttpHeaderKey(r) => (r, 0usize),
            EditField::HttpHeaderValue(r) => (r, 1usize),
            _ => return,
        };
        if row >= parsed.headers.len() {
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

/// Dim affordance shown under the headers when the Request region is
/// focused — surfaces the otherwise-invisible "press `o` to add a row".
fn add_header_hint() -> Line<'static> {
    Line::from(vec![
        Span::raw("  "),
        Span::styled(
            "＋ add header",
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
