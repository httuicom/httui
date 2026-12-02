//! A shell card's regions: the `Command` (editable, grows like the DB
//! query) and the output (`Output · Stderr · Raw`), each a tab row and
//! a rule over its content. The header names it `SH` with its cwd
//! (region 0); the last run's summary is in the footer.

use super::*;
use crate::buffer::shell_result::ShellView;

pub(super) fn render_shell_regions(
    frame: &mut Frame,
    area: Rect,
    b: &BlockCtx<'_>,
    ctx: &mut BlocksRenderCtx<'_>,
) {
    let input_rows = b
        .pane
        .block_edit
        .as_ref()
        .filter(|e| matches!(e.field, EditField::ShellCommand))
        .map(|e| e.current_text().split('\n').count())
        .unwrap_or_else(|| b.parsed.body.lines().count())
        .max(1) as u16;
    let (command_area, output_area) =
        super::super::layout::split_regions(frame, area, ctx.layout, input_rows);

    let focused = b.region_focused(1);
    let content = region_chrome(
        frame,
        command_area,
        &[TabCell::plain("Command")],
        0,
        focused,
        Vec::new(),
    );
    if content.width > 0 && content.height > 0 {
        let caret = render_multiline_region(
            frame,
            content,
            EditField::ShellCommand,
            &b.parsed.marks,
            &b.parsed.body,
            "(empty command)",
            b.pane,
            b.visual_overlay,
        );
        match caret {
            Some(cell) => *ctx.popup_cursor_cell = Some(cell),
            None => nav_anchor(b.pane, focused, (content.x, content.y), ctx),
        }
    }
    render_output_region(frame, output_area, b, ctx);
}

fn render_output_region(
    frame: &mut Frame,
    area: Rect,
    b: &BlockCtx<'_>,
    ctx: &mut BlocksRenderCtx<'_>,
) {
    let tab = b.result_tab(ctx);
    let variants = crate::app::ResultPanelTab::variants_for("shell");
    let active = variants.iter().position(|t| *t == tab).unwrap_or(0);
    let view = b.node.cached_result.as_ref().map(ShellView::of);
    let content = region_chrome(
        frame,
        area,
        &output_cells(view.as_ref()),
        active,
        b.region_focused(2),
        running_spans(b.running),
    );
    if content.width == 0 || content.height == 0 {
        return;
    }
    let Some(view) = view else {
        paint_not_run(frame, content, "output", &ctx.hints.run);
        return;
    };
    let lines = crate::ui::blocks::shell_panel::output::tab_lines(&view, tab);
    let top =
        crate::ui::blocks::shell_panel::output::scroll_top(&view, lines.len(), content.height);
    frame.render_widget(Paragraph::new(lines).scroll((top, 0)), content);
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
}
