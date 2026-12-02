//! An HTTP card's regions: the request (`Params · Headers · Body`) and
//! the response (`Body · Headers · Cookies · Timing · Raw`), each a tab
//! row and a rule over its content.

use super::*;
use crate::app::KvList;

pub(super) fn render_http_regions(
    frame: &mut Frame,
    area: Rect,
    b: &BlockCtx<'_>,
    ctx: &mut BlocksRenderCtx<'_>,
) {
    let parsed = b.parsed;
    let body_rows = b
        .pane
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
    render_request_region(frame, req_area, b, ctx);
    render_response_region(frame, resp_area, b, ctx);
}

/// Params │ Headers │ Body, one region each (4, 1, 2). Params are the
/// URL's query, so focus on the request line (0) shows them when there
/// are any; otherwise the region keeps the last tab the user visited.
fn render_request_region(
    frame: &mut Frame,
    area: Rect,
    b: &BlockCtx<'_>,
    ctx: &mut BlocksRenderCtx<'_>,
) {
    let parsed = b.parsed;
    let focused = b.focused && crate::pane::req_tab_for_region(b.region).is_some();
    let active = match b.region {
        0 if !parsed.params.is_empty() => 0,
        crate::app::HTTP_PARAMS_REGION => 0,
        1 => 1,
        2 => 2,
        _ => match b.pane.block_req_tab {
            1 => 2,
            2 => 0,
            _ => 1,
        },
    };
    let cells = [
        TabCell::counted("Params", parsed.params.len()),
        TabCell::counted("Headers", parsed.headers.len()),
        TabCell {
            label: "Body".into(),
            detail: body_hint(parsed),
            empty: parsed.body.trim().is_empty(),
        },
    ];
    let content = region_chrome(frame, area, &cells, active, focused, Vec::new());
    if content.width == 0 || content.height == 0 {
        return;
    }
    let (list, rows, region) = match active {
        0 => (
            KvList::Params,
            &parsed.params,
            crate::app::HTTP_PARAMS_REGION,
        ),
        1 => (KvList::Headers, &parsed.headers, 1),
        _ => {
            let caret = render_multiline_region(
                frame,
                content,
                EditField::HttpBody,
                &parsed.marks,
                &parsed.body,
                "(no body)",
                b.pane,
                b.visual_overlay,
            );
            match caret {
                Some(cell) => *ctx.popup_cursor_cell = Some(cell),
                None => nav_anchor(b.pane, focused, (content.x, content.y), ctx),
            }
            return;
        }
    };
    kv_table::render_kv_region(
        frame,
        content,
        b.region_focused(region),
        b.focused,
        list,
        rows,
        &parsed.marks,
        b.pane,
        b.visual_overlay,
        ctx,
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

/// The response tabs over the shared `ResultPanelTab`; the content is
/// the DOC view's `render_http_response_panel`, so it highlights the
/// same.
fn render_response_region(
    frame: &mut Frame,
    area: Rect,
    b: &BlockCtx<'_>,
    ctx: &mut BlocksRenderCtx<'_>,
) {
    let tab = b.result_tab(ctx);
    let variants = crate::app::ResultPanelTab::variants_for("http");
    let cells = response_tab_cells(variants, b.parsed.cached_json.as_ref());
    let active = variants.iter().position(|t| *t == tab).unwrap_or(0);
    let content = region_chrome(
        frame,
        area,
        &cells,
        active,
        b.region_focused(3),
        running_spans(b.running),
    );
    if content.width == 0 || content.height == 0 {
        return;
    }
    if let Some(label) = b.running {
        frame.render_widget(Paragraph::new(label.to_string()), content);
    } else if b.node.cached_result.is_some() {
        crate::ui::blocks::http_panel::response::render_http_response_panel(
            frame, content, b.node, tab,
        );
    } else {
        paint_not_run(frame, content, "response", &ctx.hints.run);
    }
}
