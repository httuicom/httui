//! Hover markdown as terminal lines: paragraphs re-flowed to a width,
//! `-` / `*` / `+` items as bullets, `#` headings, fenced code kept
//! verbatim (chopped, never re-flowed), and inline `**bold**`,
//! `_italic_` / `*italic*` and `` `code` `` as styles. Anything else
//! stays literal text.

use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::ui::palette;

const BULLET: &str = "• ";
const CODE_INDENT: &str = "  ";

/// `md` as lines no wider than `width` cells (at least one).
pub(crate) fn render(md: &str, width: u16) -> Vec<Line<'static>> {
    let mut r = Renderer {
        width: usize::from(width.max(1)),
        out: Vec::new(),
        gap: false,
    };
    let mut para: Vec<&str> = Vec::new();
    let mut code: Option<Vec<&str>> = None;
    for line in md.lines() {
        let trimmed = line.trim_start();
        let fence = trimmed.starts_with("```");
        if let Some(lines) = code.as_mut() {
            if fence {
                r.code(&std::mem::take(lines));
                code = None;
            } else {
                lines.push(line);
            }
            continue;
        }
        if fence {
            r.paragraph(&mut para);
            code = Some(Vec::new());
        } else if trimmed.is_empty() {
            r.paragraph(&mut para);
            r.gap = true;
        } else if let Some(text) = heading(trimmed) {
            r.paragraph(&mut para);
            let style = Style::default()
                .fg(palette::accent())
                .add_modifier(Modifier::BOLD);
            r.flow(inline(text, style), "", "");
        } else if let Some((marker, text)) = list_item(trimmed) {
            r.paragraph(&mut para);
            r.flow(inline(text, text_style()), marker, "  ");
        } else {
            para.push(trimmed);
        }
    }
    r.paragraph(&mut para);
    if let Some(lines) = code {
        r.code(&lines);
    }
    r.out
}

struct Renderer {
    width: usize,
    out: Vec<Line<'static>>,
    /// A blank source line separates the next block from the last one.
    gap: bool,
}

impl Renderer {
    fn start_block(&mut self) {
        if std::mem::take(&mut self.gap) && !self.out.is_empty() {
            self.out.push(Line::default());
        }
    }

    /// Soft-wrapped lines join into one paragraph.
    fn paragraph(&mut self, para: &mut Vec<&str>) {
        if para.is_empty() {
            return;
        }
        let text = para.join(" ");
        para.clear();
        self.flow(inline(&text, text_style()), "", "");
    }

    fn code(&mut self, lines: &[&str]) {
        self.start_block();
        let style = Style::default().fg(palette::accent());
        let room = self.width.saturating_sub(CODE_INDENT.len()).max(1);
        for line in lines {
            let mut chunks = chop(&line.replace('\t', "    "), room);
            if chunks.is_empty() {
                chunks.push(String::new());
            }
            for chunk in chunks {
                self.out.push(Line::from(vec![
                    Span::raw(CODE_INDENT),
                    Span::styled(chunk, style),
                ]));
            }
        }
    }

    /// Greedy word wrap of `pieces`; the first line starts with
    /// `marker`, the rest with `indent`. Code spans never break unless
    /// a single one is wider than a line.
    fn flow(&mut self, pieces: Vec<Piece>, marker: &str, indent: &str) {
        self.start_block();
        let mut line = Wrapped::new(marker, self.width);
        let mut space = false;
        for atom in atoms(pieces) {
            let Some((text, style)) = atom else {
                space = !line.is_empty();
                continue;
            };
            let w = text.width();
            let sep = usize::from(space);
            if !line.is_empty() && line.used + sep + w > self.width {
                self.out.push(line.finish());
                line = Wrapped::new(indent, self.width);
            } else if space {
                line.push(" ".to_string(), Style::default());
            }
            space = false;
            if line.used + w <= self.width {
                line.push(text, style);
                continue;
            }
            // Wider than a line: hard-break it across lines.
            let mut chunk = String::new();
            let mut chunk_w = 0;
            for ch in text.chars() {
                let cw = ch.width().unwrap_or(0);
                if line.used + chunk_w + cw > self.width && !(line.is_empty() && chunk.is_empty()) {
                    line.push(std::mem::take(&mut chunk), style);
                    chunk_w = 0;
                    self.out.push(line.finish());
                    line = Wrapped::new(indent, self.width);
                }
                chunk.push(ch);
                chunk_w += cw;
            }
            line.push(chunk, style);
        }
        if !line.is_empty() {
            self.out.push(line.finish());
        }
    }
}

/// One output line being filled.
struct Wrapped {
    spans: Vec<Span<'static>>,
    /// Cells taken, prefix included.
    used: usize,
    prefix: usize,
}

impl Wrapped {
    fn new(prefix: &str, width: usize) -> Self {
        let prefix: String = prefix.chars().take(width.saturating_sub(1)).collect();
        let mut line = Self {
            spans: Vec::new(),
            used: 0,
            prefix: 0,
        };
        line.push(prefix, Style::default().fg(palette::muted()));
        line.prefix = line.used;
        line
    }

    fn is_empty(&self) -> bool {
        self.used == self.prefix
    }

    fn push(&mut self, text: String, style: Style) {
        if text.is_empty() {
            return;
        }
        self.used += text.width();
        self.spans.push(Span::styled(text, style));
    }

    fn finish(self) -> Line<'static> {
        Line::from(self.spans)
    }
}

/// A run of text with one style; `breakable` runs wrap at whitespace.
struct Piece {
    text: String,
    style: Style,
    breakable: bool,
}

/// Words of breakable pieces and whole code spans; `None` marks
/// whitespace between them.
fn atoms(pieces: Vec<Piece>) -> Vec<Option<(String, Style)>> {
    let mut out = Vec::new();
    for p in pieces {
        if !p.breakable {
            out.push(Some((p.text, p.style)));
            continue;
        }
        let mut word = String::new();
        for ch in p.text.chars() {
            if ch.is_whitespace() {
                if !word.is_empty() {
                    out.push(Some((std::mem::take(&mut word), p.style)));
                }
                out.push(None);
            } else {
                word.push(ch);
            }
        }
        if !word.is_empty() {
            out.push(Some((word, p.style)));
        }
    }
    out
}

/// `text` cut into chunks of at most `width` cells (a wide char wider
/// than `width` still gets its own chunk).
fn chop(text: &str, width: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut used = 0;
    for ch in text.chars() {
        let w = ch.width().unwrap_or(0);
        if used + w > width && !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
            used = 0;
        }
        cur.push(ch);
        used += w;
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn text_style() -> Style {
    Style::default().fg(palette::foreground())
}

fn heading(line: &str) -> Option<&str> {
    let hashes = line.chars().take_while(|c| *c == '#').count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    line[hashes..].strip_prefix(' ').map(str::trim)
}

fn list_item(line: &str) -> Option<(&'static str, &str)> {
    ["- ", "* ", "+ "]
        .iter()
        .find_map(|m| line.strip_prefix(m))
        .map(|rest| (BULLET, rest.trim_start()))
}

/// Inline spans of one paragraph.
fn inline(text: &str, base: Style) -> Vec<Piece> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut buf = String::new();
    let (mut bold, mut italic) = (false, false);
    let style = |bold: bool, italic: bool| {
        let mut s = base;
        if bold {
            s = s.add_modifier(Modifier::BOLD);
        }
        if italic {
            s = s.fg(palette::muted()).add_modifier(Modifier::ITALIC);
        }
        s
    };
    let flush = |buf: &mut String, out: &mut Vec<Piece>, s: Style| {
        if !buf.is_empty() {
            out.push(Piece {
                text: std::mem::take(buf),
                style: s,
                breakable: true,
            });
        }
    };
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let prev = i.checked_sub(1).map(|p| chars[p]);
        let next = chars.get(i + 1).copied();
        match c {
            '\\' if next.is_some_and(|n| n.is_ascii_punctuation()) => {
                buf.extend(next);
                i += 2;
            }
            '`' => {
                let run = chars[i..].iter().take_while(|c| **c == '`').count();
                match closing_backticks(&chars, i + run, run) {
                    Some(end) => {
                        flush(&mut buf, &mut out, style(bold, italic));
                        out.push(Piece {
                            text: code_content(&chars[i + run..end]),
                            style: Style::default().fg(palette::accent()),
                            breakable: false,
                        });
                        i = end + run;
                    }
                    None => {
                        buf.extend(&chars[i..i + run]);
                        i += run;
                    }
                }
            }
            '*' | '_' if next == Some(c) => {
                flush(&mut buf, &mut out, style(bold, italic));
                bold = !bold;
                i += 2;
            }
            '*' | '_' if emphasis_toggles(italic, prev, next) => {
                flush(&mut buf, &mut out, style(bold, italic));
                italic = !italic;
                i += 1;
            }
            _ => {
                buf.push(c);
                i += 1;
            }
        }
    }
    flush(&mut buf, &mut out, style(bold, italic));
    out
}

/// A single `*` / `_` opens emphasis before a word start and closes it
/// after a word end, so `snake_case` stays literal.
fn emphasis_toggles(open: bool, prev: Option<char>, next: Option<char>) -> bool {
    if open {
        prev.is_some_and(|p| !p.is_whitespace()) && !next.is_some_and(char::is_alphanumeric)
    } else {
        next.is_some_and(|n| !n.is_whitespace()) && !prev.is_some_and(char::is_alphanumeric)
    }
}

/// Start of the next run of exactly `run` backticks at or after `from`.
fn closing_backticks(chars: &[char], from: usize, run: usize) -> Option<usize> {
    let mut i = from;
    while i < chars.len() {
        if chars[i] != '`' {
            i += 1;
            continue;
        }
        let len = chars[i..].iter().take_while(|c| **c == '`').count();
        if len == run {
            return Some(i);
        }
        i += len;
    }
    None
}

/// Code span content: one space padding both ends is stripped, so
/// `` ` ```http ` `` shows the fence.
fn code_content(chars: &[char]) -> String {
    let s: String = chars.iter().collect();
    let padded = s.len() >= 2 && s.starts_with(' ') && s.ends_with(' ');
    if padded && !s.trim().is_empty() {
        s[1..s.len() - 1].to_string()
    } else {
        s
    }
}

#[cfg(test)]
#[path = "hover_markdown_tests.rs"]
mod tests;
