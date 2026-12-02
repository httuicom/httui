//! A DB card's regions: the `Query` (editable, grows with its text)
//! and the result (`Result · Messages · Plan · Stats`), each a tab row
//! and a rule over its content. The connection (region 0) is in the
//! header.

use super::*;

pub(super) fn render_db_regions(
    frame: &mut Frame,
    area: Rect,
    b: &BlockCtx<'_>,
    ctx: &mut BlocksRenderCtx<'_>,
) {
    let input_rows = b
        .pane
        .block_edit
        .as_ref()
        .filter(|e| matches!(e.field, EditField::DbQuery))
        .map(|e| e.current_text().split('\n').count())
        .unwrap_or_else(|| b.parsed.body.lines().count())
        .max(1) as u16;
    let (query_area, result_area) =
        super::super::layout::split_regions(frame, area, ctx.layout, input_rows);

    let focused = b.region_focused(1);
    let content = region_chrome(
        frame,
        query_area,
        &[TabCell::plain("Query")],
        0,
        focused,
        Vec::new(),
    );
    if content.width > 0 && content.height > 0 {
        let caret = render_multiline_region(
            frame,
            content,
            EditField::DbQuery,
            &b.parsed.marks,
            &b.parsed.body,
            "(empty query)",
            b.pane,
            b.visual_overlay,
        );
        match caret {
            Some(cell) => *ctx.popup_cursor_cell = Some(cell),
            None => nav_anchor(b.pane, focused, (content.x, content.y), ctx),
        }
    }
    render_db_result_region(frame, result_area, b, ctx);
}

/// The result tabs, then — like the DOC panel — one chip per statement
/// when the block ran several (`g)` / `g(` switch), over the result
/// table, the error banner or the tab's lines.
fn render_db_result_region(
    frame: &mut Frame,
    area: Rect,
    b: &BlockCtx<'_>,
    ctx: &mut BlocksRenderCtx<'_>,
) {
    use crate::app::ResultPanelTab;
    let node = b.node;
    let block_type = node.block_type.as_str();
    let focused = b.region_focused(2);
    let variants = ResultPanelTab::variants_for(block_type);
    let tab = b.result_tab(ctx);
    let active = variants.iter().position(|t| *t == tab).unwrap_or(0);
    let result_count = node.result_count();
    let multi = result_count > 1;
    let ran = node.cached_result.is_some();
    let cells: Vec<TabCell> = variants
        .iter()
        .map(|t| match t {
            ResultPanelTab::Result if multi => TabCell::plain(format!("Results ({result_count})")),
            _ => TabCell::plain(t.label_for(block_type)).dimmed(!ran),
        })
        .collect();
    let mut content = region_chrome(
        frame,
        area,
        &cells,
        active,
        focused,
        running_spans(b.running),
    );
    if multi && content.height > 0 {
        // The chips row brings its own leading space, like the tab row.
        let chips = Rect {
            x: content.x.saturating_sub(1),
            width: content.width + 1,
            height: 1,
            ..content
        };
        crate::ui::blocks::result_tabs::render_result_subtabs(
            frame,
            chips,
            node,
            node.active_result_index(),
        );
        content = Rect {
            y: content.y + 1,
            height: content.height - 1,
            ..content
        };
    }
    if content.width == 0 || content.height == 0 {
        return;
    }
    let lines = match tab {
        ResultPanelTab::Result => {
            let viewport_key = b.key.0 as usize;
            ctx.result_viewport_top.entry(viewport_key).or_insert(0);
            let selected_row = focused.then_some(b.pane.block_row);
            // Fill the region: every row it holds minus the table's
            // own header row.
            let max_rows = content.height.saturating_sub(1).max(1) as usize;
            if let Some((table, viewport_selected)) =
                crate::ui::blocks::db_table::build_result_table(
                    node,
                    selected_row,
                    ctx.result_viewport_top.get_mut(&viewport_key),
                    max_rows,
                )
            {
                let mut state = ratatui::widgets::TableState::default();
                state.select(viewport_selected);
                let table = table.row_highlight_style(
                    Style::default()
                        .bg(crate::ui::palette::selection_bg())
                        .add_modifier(Modifier::BOLD),
                );
                frame.render_stateful_widget(table, content, &mut state);
                return;
            }
            match crate::ui::blocks::result_tabs::build_error_lines(node)
                .or_else(|| crate::ui::blocks::result_tabs::build_mutation_lines(node))
            {
                Some(lines) => lines,
                None => {
                    paint_not_run(frame, content, "result", &ctx.hints.run);
                    return;
                }
            }
        }
        ResultPanelTab::Messages => crate::ui::blocks::result_tabs::build_messages_lines(node),
        ResultPanelTab::Plan => crate::ui::blocks::result_tabs::build_plan_lines(node),
        // DB blocks don't expose Raw — it falls back to Stats.
        ResultPanelTab::Stats | ResultPanelTab::Raw => {
            crate::ui::blocks::result_tabs::build_stats_lines(node)
        }
    };
    frame.render_widget(Paragraph::new(lines), content);
}
