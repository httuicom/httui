//! Language-server section of the status bar: a chip while the server
//! isn't ready, and the message of the diagnostic under the cursor.

use ratatui::{
    style::{Color, Modifier, Style},
    text::Span,
};

use crate::app::App;
use crate::lsp::{LspStatus, Severity};

/// Longest diagnostic message shown before it is cut with `…`.
const MESSAGE_MAX_CHARS: usize = 80;

pub(crate) fn lsp_spans(app: &App) -> Vec<Span<'static>> {
    let mut spans = Vec::new();
    if let Some(label) = status_label(app.lsp.status()) {
        spans.push(Span::raw(" "));
        spans.push(Span::styled(
            format!(" lsp: {label} "),
            Style::default()
                .fg(crate::ui::palette::popup_bg())
                .bg(crate::ui::palette::muted())
                .add_modifier(Modifier::BOLD),
        ));
    }
    if let Some(diagnostic) = crate::lsp::cursor_diagnostic(app) {
        spans.push(Span::styled(
            format!(" ● {}", truncate(&diagnostic.message, MESSAGE_MAX_CHARS)),
            Style::default().fg(severity_color(diagnostic.severity)),
        ));
    }
    spans
}

/// `None` while the server is ready, or was never launched.
fn status_label(status: &LspStatus) -> Option<&'static str> {
    match status {
        LspStatus::Off | LspStatus::Ready => None,
        LspStatus::Starting => Some("starting"),
        LspStatus::Restarting => Some("restarting"),
        LspStatus::NotFound => Some("not found"),
        LspStatus::Failed(_) => Some("failed"),
    }
}

fn severity_color(severity: Severity) -> Color {
    match severity {
        Severity::Error => crate::ui::palette::error(),
        Severity::Warning => crate::ui::palette::amber(),
        Severity::Information | Severity::Hint => crate::ui::palette::accent(),
    }
}

/// First line of `text`, at most `max` chars.
fn truncate(text: &str, max: usize) -> String {
    let line = text.lines().next().unwrap_or("");
    if line.chars().count() <= max && !text.contains('\n') {
        return line.to_string();
    }
    let cut: String = line.chars().take(max.saturating_sub(1)).collect();
    format!("{cut}…")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chip_only_while_not_ready() {
        assert_eq!(status_label(&LspStatus::Off), None);
        assert_eq!(status_label(&LspStatus::Ready), None);
        assert_eq!(status_label(&LspStatus::Starting), Some("starting"));
        assert_eq!(status_label(&LspStatus::Restarting), Some("restarting"));
        assert_eq!(status_label(&LspStatus::NotFound), Some("not found"));
        assert_eq!(status_label(&LspStatus::Failed("x".into())), Some("failed"));
    }

    #[test]
    fn messages_keep_their_first_line_within_the_budget() {
        assert_eq!(truncate("short", 10), "short");
        assert_eq!(truncate("abcdefghij", 5), "abcd…");
        assert_eq!(truncate("first\nsecond", 20), "first…");
        assert_eq!(truncate("", 5), "");
    }

    #[test]
    fn severities_map_to_palette_colors() {
        assert_eq!(severity_color(Severity::Error), crate::ui::palette::error());
        assert_eq!(
            severity_color(Severity::Warning),
            crate::ui::palette::amber()
        );
        assert_eq!(severity_color(Severity::Hint), crate::ui::palette::accent());
    }
}
