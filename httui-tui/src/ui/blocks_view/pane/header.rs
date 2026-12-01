use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn render_header(
    frame: &mut Frame,
    area: Rect,
    block: &BlockMeta,
    parsed: &ParsedView,
    dirty: bool,
    running: Option<&str>,
    ctx: &mut BlocksRenderCtx<'_>,
    pane: &Pane,
    pane_focused: bool,
    region: usize,
    visual_overlay: Option<crate::ui::VisualOverlay>,
) {
    if area.width == 0 {
        return;
    }
    let focused = pane_focused && region == 0;
    let inner = region_frame(frame, area, focused);
    if inner.width == 0 {
        return;
    }
    let is_http = block.block_type == "http";
    let is_shell = block.block_type == "shell";
    let method = parsed.method.as_deref().unwrap_or("GET");
    let url_edit = pane
        .block_edit
        .as_ref()
        .filter(|e| pane_focused && matches!(e.field, EditField::HttpUrl));

    // Identity reads alias → method → target, all as text (no chips).
    let mut left: Vec<Span<'static>> = Vec::new();
    let alias = parsed.alias.as_deref().or(block.alias.as_deref());
    if let Some(alias) = alias.filter(|a| !a.is_empty()) {
        left.push(Span::styled(
            alias.to_string(),
            Style::default()
                .fg(crate::ui::palette::foreground())
                .add_modifier(Modifier::BOLD),
        ));
        left.push(Span::raw("  "));
    }
    let (method_label, method_color) = if is_http {
        (method.to_string(), method_chip_color(method))
    } else if is_shell {
        (
            crate::ui::blocks::shell_panel::KIND_LABEL.to_string(),
            crate::ui::blocks::shell_panel::kind_color(),
        )
    } else {
        ("SQL".to_string(), crate::ui::palette::popup_border_accent())
    };
    left.push(Span::styled(
        method_label,
        Style::default()
            .fg(method_color)
            .add_modifier(Modifier::BOLD),
    ));
    left.push(Span::raw("  "));
    let url_start_x = inner.x
        + left
            .iter()
            .map(|s| s.content.chars().count())
            .sum::<usize>() as u16;
    let url_field_w = inner
        .x
        .saturating_add(inner.width)
        .saturating_sub(url_start_x);
    if is_http {
        if let Some(edit) = url_edit {
            // Windowed to the field so a long URL pans with the caret
            // instead of truncating at the right edge; marks only style
            // chars, so the caret still maps 1:1.
            let pan = url_edit_pan(edit, url_field_w);
            let text = edit.current_text();
            let (skip, shown) = windowed(&text, pan, url_field_w);
            let base = Style::default()
                .fg(crate::ui::palette::foreground())
                .add_modifier(Modifier::UNDERLINED);
            let line = parsed.marks.line(&EditField::HttpUrl, 0, skip, shown, base);
            left.extend(line.spans);
        } else {
            let url = parsed.url.clone().unwrap_or_default();
            let line = parsed
                .marks
                .line(&EditField::HttpUrl, 0, 0, &url, Style::default());
            left.extend(line.spans);
        }
    } else if is_shell {
        left.push(match parsed.cwd.as_deref() {
            Some(cwd) => Span::styled(
                cwd.to_string(),
                Style::default().fg(crate::ui::palette::muted()),
            ),
            None => Span::styled(
                "cwd= required",
                Style::default().fg(crate::ui::palette::amber()),
            ),
        });
    } else {
        let conn = parsed
            .connection
            .as_deref()
            .map(|raw| {
                ctx.connection_names
                    .get(raw)
                    .cloned()
                    .unwrap_or_else(|| raw.to_string())
            })
            .unwrap_or_else(|| "(no connection)".to_string());
        left.push(Span::styled(
            conn,
            Style::default().fg(crate::ui::palette::muted()),
        ));
    }
    if dirty {
        left.push(Span::styled(
            "  •",
            Style::default()
                .fg(crate::ui::palette::amber())
                .add_modifier(Modifier::BOLD),
        ));
    }

    let mut right: Vec<Span<'static>> = Vec::new();
    if let Some(label) = running {
        right.push(Span::styled(
            label.to_string(),
            Style::default()
                .fg(crate::ui::palette::amber())
                .add_modifier(Modifier::BOLD),
        ));
        right.push(Span::raw("  "));
    }
    right.push(Span::styled(
        "▶ Run",
        Style::default()
            .fg(crate::ui::palette::accent())
            .add_modifier(Modifier::BOLD),
    ));
    right.push(Span::raw(" "));

    let left_w: usize = left.iter().map(|s| s.content.chars().count()).sum();
    let right_w: usize = right.iter().map(|s| s.content.chars().count()).sum();
    let total = inner.width as usize;
    let mut spans = left;
    if total > left_w + right_w {
        spans.push(Span::raw(" ".repeat(total - left_w - right_w)));
        spans.extend(right);
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), inner);

    if is_http {
        nav_anchor(pane, focused, (url_start_x, inner.y), ctx);
    }
    if let Some(edit) = url_edit {
        let (_row, col) = edit_cursor_row_col(edit);
        let pan = url_edit_pan(edit, url_field_w);
        let cursor_x = crate::buffer::viewport2d::display_col(edit.current_text().chars(), col);
        if let Some(cx) =
            crate::buffer::viewport2d::project_x(cursor_x, pan, url_start_x, url_field_w)
        {
            frame.set_cursor_position((cx, inner.y));
            // Publish the caret cell so the completion popup anchors under
            // this pane's URL field (not the editor area's left edge in
            // multi-pane layouts).
            *ctx.popup_cursor_cell = Some((cx, inner.y));
        }
        if let Some(overlay) = visual_overlay {
            let text_area = Rect {
                x: url_start_x,
                y: inner.y,
                width: url_field_w,
                height: 1,
            };
            crate::ui::overlay_visual_selection(frame, text_area, &edit.doc, 0, pan, overlay);
        }
    }
}

/// Stateless per-frame pan for the URL field: with `left = 0` the
/// follow math degenerates to keep-the-caret-visible-with-a-right-
/// margin, so no scroll state needs to live anywhere.
fn url_edit_pan(edit: &crate::app::RegionEdit, field_w: u16) -> u16 {
    let (_row, col) = edit_cursor_row_col(edit);
    let cursor_x = crate::buffer::viewport2d::display_col(edit.current_text().chars(), col);
    crate::buffer::viewport2d::follow_x(0, field_w, cursor_x)
}

fn method_chip_color(method: &str) -> ratatui::style::Color {
    crate::ui::blocks::http_panel::method_color(method)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn method_chip_color_matches_doc_view() {
        assert_eq!(
            method_chip_color("POST"),
            crate::ui::blocks::http_panel::method_color("POST")
        );
    }
}
