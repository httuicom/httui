//! Last-run summary for a block (`● 201 Created · 318ms · 2.1kb`,
//! `● 3 rows · 12ms`), painted at the right end of the response /
//! result tab row so it sits next to the result it describes.

use ratatui::style::{Modifier, Style};
use ratatui::text::Span;

use super::view::ParsedView;

/// `● badge · detail ` spans colored by outcome; empty before the
/// block has run.
pub(super) fn run_status_spans(parsed: &ParsedView, is_http: bool) -> Vec<Span<'static>> {
    let Some((badge, color, detail)) = run_summary(parsed, is_http) else {
        return Vec::new();
    };
    let muted = Style::default().fg(crate::ui::palette::muted());
    let mut spans = vec![
        Span::styled("● ", Style::default().fg(color)),
        Span::styled(
            badge,
            Style::default().fg(color).add_modifier(Modifier::BOLD),
        ),
    ];
    if let Some(detail) = detail {
        spans.push(Span::styled(" · ", muted));
        spans.push(Span::styled(detail, muted));
    }
    spans.push(Span::raw(" "));
    spans
}

pub(super) fn run_summary(
    parsed: &ParsedView,
    is_http: bool,
) -> Option<(String, ratatui::style::Color, Option<String>)> {
    let json = parsed.cached_json.as_ref()?;
    if is_http {
        let status = json.get("status").and_then(|s| s.as_i64())?;
        let color = match status {
            200..=299 => crate::ui::palette::success(),
            300..=399 => crate::ui::palette::accent(),
            400..=499 => crate::ui::palette::amber(),
            _ => crate::ui::palette::error(),
        };
        let badge = match json.get("status_text").and_then(|t| t.as_str()) {
            Some(text) if !text.is_empty() => format!("{status} {text}"),
            _ => status.to_string(),
        };
        let elapsed = json
            .pointer("/timing/total_ms")
            .or_else(|| json.get("elapsed_ms"))
            .and_then(|v| v.as_u64())
            .map(|ms| format!("{ms}ms"));
        let size = json
            .get("size_bytes")
            .and_then(|v| v.as_u64())
            .map(super::view::format_bytes);
        let detail = match (elapsed, size) {
            (Some(e), Some(s)) => Some(format!("{e} · {s}")),
            (e, s) => e.or(s),
        };
        return Some((badge, color, detail));
    }
    use crate::buffer::db_result;
    let count = db_result::results_of(json).len();
    let active = db_result::result_at(json, parsed.result_idx)?;
    let (label, color) = match db_result::kind_of(active) {
        "select" => {
            let n = db_result::rows_of(active).len();
            let more = if active.get("has_more").and_then(|v| v.as_bool()) == Some(true) {
                "+"
            } else {
                ""
            };
            let noun = if n == 1 && more.is_empty() {
                "row"
            } else {
                "rows"
            };
            (
                format!("{n}{more} {noun}"),
                crate::ui::palette::popup_border_accent(),
            )
        }
        "mutation" => {
            let n = active
                .get("rows_affected")
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            (format!("{n} affected"), crate::ui::palette::success())
        }
        "error" => ("error".to_string(), crate::ui::palette::error()),
        _ => return None,
    };
    let label = if count > 1 {
        format!(
            "{label} · {}/{count}",
            db_result::clamp_index(json, parsed.result_idx) + 1
        )
    } else {
        label
    };
    let elapsed = json
        .pointer("/stats/elapsed_ms")
        .and_then(|v| v.as_u64())
        .map(|ms| format!("{ms}ms"));
    Some((label, color, elapsed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::palette;

    #[test]
    fn run_summary_colors_status_by_class() {
        let mut pv = ParsedView::empty();
        pv.cached_json = Some(serde_json::json!({
            "status": 201,
            "status_text": "Created",
            "size_bytes": 2150,
            "timing": {"total_ms": 318}
        }));
        let (badge, color, latency) = run_summary(&pv, true).expect("http summary");
        assert_eq!(badge, "201 Created");
        assert_eq!(color, palette::success());
        assert_eq!(latency.as_deref(), Some("318ms · 2.1kb"));

        pv.cached_json = Some(serde_json::json!({"status": 404}));
        let (_, color, _) = run_summary(&pv, true).expect("http summary");
        assert_eq!(color, palette::amber());

        pv.cached_json = Some(serde_json::json!({"status": 500}));
        let (_, color, _) = run_summary(&pv, true).expect("http summary");
        assert_eq!(color, palette::error());
    }

    #[test]
    fn run_summary_counts_db_rows() {
        let mut pv = ParsedView::empty();
        pv.cached_json = Some(serde_json::json!({
            "results": [{"kind": "select", "rows": [{"id": 1}, {"id": 2}, {"id": 3}]}],
            "stats": {"elapsed_ms": 12}
        }));
        let (badge, _, elapsed) = run_summary(&pv, false).expect("db summary");
        assert_eq!(badge, "3 rows");
        assert_eq!(elapsed.as_deref(), Some("12ms"));
    }

    #[test]
    fn run_summary_follows_the_active_statement() {
        let mut pv = ParsedView::empty();
        pv.cached_json = Some(serde_json::json!({
            "results": [
                {"kind": "select", "rows": [{"id": 1}], "has_more": true},
                {"kind": "mutation", "rows_affected": 4},
                {"kind": "error", "message": "boom"}
            ]
        }));
        assert_eq!(run_summary(&pv, false).unwrap().0, "1+ rows · 1/3");
        pv.result_idx = 1;
        assert_eq!(run_summary(&pv, false).unwrap().0, "4 affected · 2/3");
        pv.result_idx = 2;
        let (badge, color, _) = run_summary(&pv, false).unwrap();
        assert_eq!(badge, "error · 3/3");
        assert_eq!(color, palette::error());
    }

    #[test]
    fn run_summary_none_before_run() {
        let pv = ParsedView::empty();
        assert!(run_summary(&pv, true).is_none());
    }

    #[test]
    fn status_spans_lead_with_a_colored_dot_and_stay_empty_before_a_run() {
        let mut pv = ParsedView::empty();
        assert!(run_status_spans(&pv, true).is_empty());
        pv.cached_json = Some(serde_json::json!({"status": 200, "status_text": "OK"}));
        let spans = run_status_spans(&pv, true);
        let text: String = spans.iter().map(|s| s.content.as_ref()).collect();
        assert_eq!(text, "● 200 OK ");
        assert_eq!(spans[0].style.fg, Some(palette::success()));
    }
}
