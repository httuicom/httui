//! A shell block in BLOCKS view: the `Command` region (editable, grows
//! like the DB query) and the `Output` region with its `Output / Stderr /
//! Raw` tabs and the last run's summary. The header names it `SH` with
//! its cwd.

use super::*;
use crate::buffer::shell_result::ShellView;

#[allow(clippy::too_many_arguments)]
pub(super) fn render_shell_regions(
    frame: &mut Frame,
    area: Rect,
    region: usize,
    parsed: &ParsedView,
    pane: &Pane,
    pane_focused: bool,
    visual_overlay: Option<crate::ui::VisualOverlay>,
    file: &FileBlocks,
    block: &BlockMeta,
    ctx: &mut BlocksRenderCtx<'_>,
) {
    let input_rows = pane
        .block_edit
        .as_ref()
        .filter(|e| matches!(e.field, EditField::ShellCommand))
        .map(|e| e.current_text().split('\n').count())
        .unwrap_or_else(|| parsed.body.lines().count())
        .max(1) as u16;
    let (command_area, output_area) =
        super::super::layout::split_regions(frame, area, ctx.layout, input_rows);

    let command_focused = pane_focused && region == 1;
    let inner = region_frame(frame, command_area, command_focused);
    if inner.width > 0 && inner.height > 0 {
        let parts = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Length(1), Constraint::Min(0)])
            .split(inner);
        render_region_tabs(
            frame,
            parts[0],
            "Command",
            &[],
            0,
            command_focused,
            Vec::new(),
        );
        if parts[1].height > 0 {
            let caret = render_multiline_region(
                frame,
                parts[1],
                EditField::ShellCommand,
                &parsed.marks,
                &parsed.body,
                "(empty command)",
                pane,
                visual_overlay,
            );
            match caret {
                Some(cell) => *ctx.popup_cursor_cell = Some(cell),
                None => nav_anchor(pane, command_focused, (parts[1].x, parts[1].y), ctx),
            }
        }
    }

    render_output_region(
        frame,
        output_area,
        pane_focused && region == 2,
        file,
        block,
        pane,
        ctx,
    );
}

fn render_output_region(
    frame: &mut Frame,
    area: Rect,
    focused: bool,
    file: &FileBlocks,
    block: &BlockMeta,
    pane: &Pane,
    ctx: &mut BlocksRenderCtx<'_>,
) {
    let inner = region_frame(frame, area, focused);
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    let tab = ctx
        .result_tabs
        .get(&block_node_id(file, block))
        .copied()
        .unwrap_or(crate::app::ResultPanelTab::Result);
    let variants = crate::app::ResultPanelTab::variants_for("shell");
    let active = variants.iter().position(|t| *t == tab).unwrap_or(0);
    let node = block_node_from_pane(ctx.vault, pane, file, block)
        .or_else(|| load_block_node(ctx.vault, file, block));
    let result = node.as_ref().and_then(|b| b.cached_result.as_ref());
    let view = result.map(ShellView::of);
    let cells = output_cells(view.as_ref());
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Min(0)])
        .split(inner);
    let status = view.as_ref().map(status_spans).unwrap_or_default();
    render_region_tabs(frame, chunks[0], "Output", &cells, active, focused, status);
    if chunks[1].height == 0 {
        return;
    }
    let Some(view) = view else {
        paint_not_run(frame, chunks[1], "output", &ctx.run_key);
        return;
    };
    let lines = crate::ui::blocks::shell_panel::output::tab_lines(&view, tab);
    let top =
        crate::ui::blocks::shell_panel::output::scroll_top(&view, lines.len(), chunks[1].height);
    frame.render_widget(Paragraph::new(lines).scroll((top, 0)), chunks[1]);
}

/// `Output  Stderr 2  Raw`, all dimmed before the first run.
fn output_cells(view: Option<&ShellView<'_>>) -> Vec<TabCell> {
    let ran = view.is_some();
    let stderr_lines = view.map_or(0, crate::ui::blocks::shell_panel::output::stderr_line_count);
    vec![
        TabCell::plain("Output").dimmed(!ran),
        TabCell::counted("Stderr", stderr_lines).dimmed(!ran || stderr_lines == 0),
        TabCell::plain("Raw").dimmed(!ran),
    ]
}

/// `● exit 0 · 1400ms` in green, red when it failed, `● running` while
/// streaming.
fn status_spans(view: &ShellView<'_>) -> Vec<Span<'static>> {
    let (text, color) = if view.running {
        ("running".to_string(), crate::ui::palette::amber())
    } else {
        let color = if view.succeeded() {
            crate::ui::palette::success()
        } else {
            crate::ui::palette::error()
        };
        (crate::commands::shell::summary(view), color)
    };
    vec![
        Span::styled("● ", Style::default().fg(color)),
        Span::styled(
            text,
            Style::default().fg(color).add_modifier(Modifier::BOLD),
        ),
        Span::raw(" "),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn cells_count_stderr_lines_and_dim_before_a_run() {
        let none = output_cells(None);
        assert!(none.iter().all(|c| c.empty));
        let r = json!({"stdout": "ok", "stderr": "a\nb\n"});
        let view = ShellView::of(&r);
        let cells = output_cells(Some(&view));
        assert!(!cells[0].empty);
        assert_eq!(cells[1].detail.as_deref(), Some("2"));
        assert!(!cells[1].empty);
        let clean = json!({"stdout": "ok"});
        let cells = output_cells(Some(&ShellView::of(&clean)));
        assert!(cells[1].empty, "no stderr → dimmed");
    }

    #[test]
    fn status_reads_running_success_and_failure() {
        let text = |r: serde_json::Value| -> String {
            status_spans(&ShellView::of(&r))
                .iter()
                .map(|s| s.content.to_string())
                .collect()
        };
        assert_eq!(text(json!({"running": true})), "● running ");
        assert_eq!(
            text(json!({"exit_code": 0, "duration_ms": 12})),
            "● exit 0 · 12ms "
        );
        let failed = status_spans(&ShellView::of(&json!({"exit_code": 2})));
        assert_eq!(failed[1].style.fg, Some(crate::ui::palette::error()));
    }
}
