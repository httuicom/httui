//! What each output tab of a shell block shows: `Output` (formatted JSON
//! when stdout is JSON, else the text with its colors, falling back to
//! stderr when stdout is empty), `Stderr` and `Raw` (both streams as
//! they arrived). Shared by the DOC card and the BLOCKS pane.

use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use crate::app::ResultPanelTab;
use crate::buffer::shell_result::ShellView;
use crate::ui::palette;

pub(crate) fn tab_lines(view: &ShellView<'_>, tab: ResultPanelTab) -> Vec<Line<'static>> {
    let mut lines = match tab {
        ResultPanelTab::Messages => stream_lines(view.stderr, stderr_style(), view),
        ResultPanelTab::Raw => stream_lines(view.raw, Style::default(), view),
        _ => output_lines(view),
    };
    if view.truncated {
        lines.push(Line::from(Span::styled(
            " … output cut at 1 MiB per stream",
            Style::default().fg(palette::amber()),
        )));
    }
    lines
}

/// `Stderr 2` — the tab label with its line count, dimmed when empty.
pub(crate) fn stderr_line_count(view: &ShellView<'_>) -> usize {
    view.stderr.lines().count()
}

fn output_lines(view: &ShellView<'_>) -> Vec<Line<'static>> {
    if view.format == "json" {
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(view.stdout.trim()) {
            let pretty = serde_json::to_string_pretty(&value).unwrap_or_default();
            return pretty
                .lines()
                .map(|l| {
                    let mut spans = vec![Span::raw(" ")];
                    spans.extend(crate::ui::blocks::http_panel::highlight_json_line(l));
                    Line::from(spans)
                })
                .collect();
        }
    }
    if view.stdout.is_empty() && !view.stderr.is_empty() {
        return stream_lines(view.stderr, stderr_style(), view);
    }
    stream_lines(view.stdout, Style::default(), view)
}

fn stream_lines(text: &str, base: Style, view: &ShellView<'_>) -> Vec<Line<'static>> {
    if text.is_empty() {
        let note = if view.running {
            " running…"
        } else {
            " (no output)"
        };
        return vec![Line::from(Span::styled(
            note,
            Style::default()
                .fg(palette::muted())
                .add_modifier(Modifier::ITALIC),
        ))];
    }
    let mut lines = crate::ui::ansi::lines(text.strip_suffix('\n').unwrap_or(text), base);
    for line in &mut lines {
        line.spans.insert(0, Span::raw(" "));
    }
    lines
}

fn stderr_style() -> Style {
    Style::default().fg(palette::error())
}

/// First row to show in a `height`-row viewport: the head of a finished
/// run, the tail of one still streaming so new lines stay in view.
pub(crate) fn scroll_top(view: &ShellView<'_>, total: usize, height: u16) -> u16 {
    if view.running {
        total.saturating_sub(height as usize) as u16
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn text(lines: &[Line<'_>]) -> Vec<String> {
        lines
            .iter()
            .map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect())
            .collect()
    }

    #[test]
    fn json_output_is_pretty_printed() {
        let r = json!({"stdout": "{\"a\":1}", "format": "json"});
        let out = text(&tab_lines(&ShellView::of(&r), ResultPanelTab::Result));
        assert_eq!(out, vec![" {", "   \"a\": 1", " }"]);
    }

    #[test]
    fn text_output_keeps_lines_and_falls_back_to_stderr() {
        let r = json!({"stdout": "one\ntwo\n", "stderr": "warn\n"});
        let v = ShellView::of(&r);
        assert_eq!(
            text(&tab_lines(&v, ResultPanelTab::Result)),
            vec![" one", " two"]
        );
        let stderr = tab_lines(&v, ResultPanelTab::Messages);
        assert_eq!(text(&stderr), vec![" warn"]);
        assert_eq!(stderr[0].spans[1].style.fg, Some(palette::error()));
        assert_eq!(stderr_line_count(&v), 1);
        let only_err = json!({"stdout": "", "stderr": "boom"});
        let lines = tab_lines(&ShellView::of(&only_err), ResultPanelTab::Result);
        assert_eq!(text(&lines), vec![" boom"]);
    }

    #[test]
    fn empty_streams_say_running_or_no_output_and_truncation_is_flagged() {
        let running = json!({"running": true});
        assert_eq!(
            text(&tab_lines(&ShellView::of(&running), ResultPanelTab::Raw)),
            vec![" running…"]
        );
        let done = json!({"stdout": "", "truncated": true});
        let out = text(&tab_lines(&ShellView::of(&done), ResultPanelTab::Result));
        assert_eq!(out[0], " (no output)");
        assert!(out[1].contains("1 MiB"));
    }

    #[test]
    fn a_streaming_run_shows_its_tail() {
        let running = json!({"running": true});
        let done = json!({});
        assert_eq!(scroll_top(&ShellView::of(&running), 20, 8), 12);
        assert_eq!(scroll_top(&ShellView::of(&done), 20, 8), 0);
        assert_eq!(scroll_top(&ShellView::of(&running), 3, 8), 0);
    }
}
