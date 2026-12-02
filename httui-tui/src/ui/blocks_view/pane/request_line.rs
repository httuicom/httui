//! An HTTP card's request line, under the header: ` GET https://…`,
//! the method in its color and the URL editable in place. It is region
//! 0; with the focus the URL is underlined in the accent color.

use super::*;

/// Cells an empty focused URL still underlines, so the focus shows.
const EMPTY_URL_PAD: usize = 16;

pub(super) fn render_request_line(
    frame: &mut Frame,
    area: Rect,
    b: &BlockCtx<'_>,
    ctx: &mut BlocksRenderCtx<'_>,
) {
    let line = card::inset(area, 0);
    if line.width == 0 || line.height == 0 {
        return;
    }
    let focused = b.region_focused(0);
    let method = b.parsed.method.as_deref().unwrap_or("GET");
    let url_edit = b
        .pane
        .block_edit
        .as_ref()
        .filter(|e| b.focused && matches!(e.field, EditField::HttpUrl));
    let mut spans = vec![
        Span::styled(
            method.to_string(),
            Style::default()
                .fg(crate::ui::blocks::http_panel::method_color(method))
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" "),
    ];
    let url_x = line.x + method.chars().count() as u16 + 1;
    let url_w = (line.x + line.width).saturating_sub(url_x);
    if let Some(edit) = url_edit {
        // Windowed to the field so a long URL pans with the caret
        // instead of truncating at the right edge; marks only style
        // chars, so the caret still maps 1:1.
        let pan = url_edit_pan(edit, url_w);
        let text = edit.current_text();
        let (skip, shown) = windowed(&text, pan, url_w);
        let marked = b
            .parsed
            .marks
            .line(&EditField::HttpUrl, 0, skip, shown, focus_style());
        spans.extend(marked.spans);
    } else {
        let url = b.parsed.url.clone().unwrap_or_default();
        let base = if focused {
            focus_style()
        } else {
            Style::default()
        };
        if url.is_empty() && focused {
            spans.push(Span::styled(" ".repeat(EMPTY_URL_PAD), base));
        } else {
            let marked = b.parsed.marks.line(&EditField::HttpUrl, 0, 0, &url, base);
            spans.extend(marked.spans);
        }
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), line);

    nav_anchor(b.pane, focused, (url_x, line.y), ctx);
    let Some(edit) = url_edit else {
        return;
    };
    let (_row, col) = edit_cursor_row_col(edit);
    let pan = url_edit_pan(edit, url_w);
    let cursor_x = crate::buffer::viewport2d::display_col(edit.current_text().chars(), col);
    if let Some(cx) = crate::buffer::viewport2d::project_x(cursor_x, pan, url_x, url_w) {
        frame.set_cursor_position((cx, line.y));
        // The completion popup anchors under this pane's URL field, not
        // the editor area's left edge.
        *ctx.popup_cursor_cell = Some((cx, line.y));
    }
    if let Some(overlay) = b.visual_overlay {
        let text_area = Rect {
            x: url_x,
            y: line.y,
            width: url_w,
            height: 1,
        };
        crate::ui::overlay_visual_selection(frame, text_area, &edit.doc, 0, pan, overlay);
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
