//! "Used by" footer of a BLOCKS card: where the focused block's alias
//! is referenced, from `textDocument/references` at that alias in the
//! pane's document (see [`crate::lsp::blocks`]). A block can only
//! reference blocks above it in the same note, so the consumers are
//! lines of that note. Shape per line:
//!
//! ```text
//! ↓ {path} = {short_value} used by L{line} · L{line} · +N more
//! ```
//!
//! One line per ref path, capped. Without consumers (or before the
//! server answered) there are no lines and the caller drops the slot.

use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
    Frame,
};
use std::collections::BTreeMap;

use super::view::ParsedView;
use crate::lsp::blocks_doc::BlocksDoc;
use crate::lsp::LspHost;
use crate::ui::blocks::source::Remap;

pub(super) struct UsageLine {
    /// Sub-path on the captured value (e.g. `body.id`). Empty when
    /// consumers use the plain `{{alias}}` form (no dot).
    pub path: String,
    /// Short scalar from the cached result; `None` if the block hasn't
    /// run yet or the path can't be resolved.
    pub value: Option<String>,
    /// 1-based note lines of the consumers, ascending.
    pub consumers: Vec<usize>,
}

const MAX_PATHS: usize = 3;
const MAX_CONSUMERS: usize = 3;
const VALUE_MAX_CHARS: usize = 32;

/// The footer for the pane document `source` (URI and document), from
/// the references the server last sent for it.
pub(super) fn compute_footer_lines(
    source: Option<&(String, BlocksDoc)>,
    lsp: &LspHost,
    parsed: &ParsedView,
) -> Vec<UsageLine> {
    let Some((uri, doc)) = source else {
        return Vec::new();
    };
    let Some(stamped) = lsp.references_for(uri) else {
        return Vec::new();
    };
    let Some(old) = lsp.text_at(uri, stamped.version) else {
        return Vec::new();
    };
    let map = Remap::new(old, &doc.text);
    let mut grouped: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for range in &stamped.value {
        let Some((start, end)) = map.range(range.start, range.end) else {
            continue;
        };
        let (line, path) = consumer(&doc.text, start, end);
        grouped
            .entry(path)
            .or_default()
            .push(doc.disk_line(line) + 1);
    }
    let mut out: Vec<UsageLine> = grouped
        .into_iter()
        .map(|(path, mut consumers)| {
            consumers.sort_unstable();
            consumers.dedup();
            UsageLine {
                value: resolve_value(parsed.cached_json.as_ref(), &path),
                path,
                consumers,
            }
        })
        .collect();
    out.truncate(MAX_PATHS);
    out
}

/// Line of the reference whose alias token spans chars `start..end` of
/// `text`, and the path written after the alias (`response.body.id` in
/// `{{alias.response.body.id}}`, empty for `{{alias}}`).
fn consumer(text: &str, start: usize, end: usize) -> (usize, String) {
    let byte = |n: usize| text.char_indices().nth(n).map_or(text.len(), |(i, _)| i);
    let line = text[..byte(start)].matches('\n').count();
    let rest = &text[byte(end)..];
    let path = match rest.strip_prefix('.') {
        Some(tail) => {
            let stop = tail
                .find(|c: char| c == '}' || c == '\n' || c.is_whitespace())
                .unwrap_or(tail.len());
            tail[..stop].to_string()
        }
        None => String::new(),
    };
    (line, path)
}

pub(super) fn render_block_usage_footer(frame: &mut Frame, area: Rect, lines: &[UsageLine]) {
    if lines.is_empty() || area.height == 0 || area.width == 0 {
        return;
    }
    let constraints: Vec<Constraint> = (0..lines.len()).map(|_| Constraint::Length(1)).collect();
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints(constraints)
        .split(area);
    for (i, ul) in lines.iter().enumerate().take(chunks.len()) {
        let row = chunks[i];
        if row.height == 0 {
            continue;
        }
        let mut spans: Vec<Span<'static>> = Vec::with_capacity(8);
        spans.push(Span::styled(
            "↓ ".to_string(),
            Style::default().fg(crate::ui::palette::accent()),
        ));
        if !ul.path.is_empty() {
            spans.push(Span::styled(
                ul.path.clone(),
                Style::default()
                    .fg(crate::ui::palette::foreground())
                    .add_modifier(Modifier::BOLD),
            ));
        }
        if let Some(v) = &ul.value {
            spans.push(Span::raw(" = ".to_string()));
            spans.push(Span::styled(
                v.clone(),
                Style::default().fg(crate::ui::palette::muted()),
            ));
        }
        let shown: Vec<String> = ul
            .consumers
            .iter()
            .take(MAX_CONSUMERS)
            .map(|line| format!("L{line}"))
            .collect();
        let mut joined = shown.join(" · ");
        if ul.consumers.len() > MAX_CONSUMERS {
            joined.push_str(&format!(" · +{} more", ul.consumers.len() - MAX_CONSUMERS));
        }
        spans.push(Span::raw(" used by ".to_string()));
        spans.push(Span::styled(
            joined,
            Style::default().fg(crate::ui::palette::muted()),
        ));
        frame.render_widget(Paragraph::new(Line::from(spans)), row);
    }
}

/// The value at `path` in the cached result. A leading `response`
/// segment names the result itself, as refs write it.
fn resolve_value(json: Option<&serde_json::Value>, path: &str) -> Option<String> {
    let mut cur = json?;
    let path = path
        .strip_prefix("response")
        .filter(|rest| rest.is_empty() || rest.starts_with('.'))
        .map_or(path, |rest| rest.trim_start_matches('.'));
    if !path.is_empty() {
        for seg in path.split('.') {
            cur = cur.get(seg)?;
        }
    }
    Some(short_value(cur))
}

fn short_value(v: &serde_json::Value) -> String {
    let raw = match v {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Null => "null".to_string(),
        _ => v.to_string(),
    };
    if raw.chars().count() > VALUE_MAX_CHARS {
        let s: String = raw.chars().take(VALUE_MAX_CHARS).collect();
        format!("{s}…")
    } else {
        raw
    }
}

#[cfg(test)]
#[path = "footer_tests.rs"]
mod tests;
