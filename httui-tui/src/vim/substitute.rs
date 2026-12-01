//! `:[range]s/pattern/replacement/[flags]`.
//!
//! Ranges: none (the cursor's line), `%`, `N`, `N,M`, `.`, `$` and
//! their pairs (`.,$`). Any punctuation works as the delimiter
//! (`:s#a#b#`). Flags: `g` (every match on a line), `i` / `I` (ignore /
//! match case); others are not supported.
//!
//! Patterns are Vim "magic" regexes translated to the `regex` crate:
//! `.` `*` `[…]` `^` `$` as usual, `\(…\)` groups, `\|` alternation,
//! `\+` `\=` `\?` `\{n,m}` quantifiers, `\<` `\>` word boundaries,
//! `\s` `\S` `\d` `\D` `\w` `\W`; a bare `( ) + ? | { }` is literal.
//! In the replacement `&` / `\0` is the match, `\1`…`\9` a group, `\r`
//! / `\n` a line break, `\t` a tab, and `\&` `\\` `\/` literal.
//!
//! The substitution runs over the document's source text as one undo
//! step and leaves the cursor on the last changed line's first
//! non-blank, like vim.

use regex::{Captures, Regex, RegexBuilder};

use crate::app::App;
use crate::vim::ex::ExResult;
use crate::vim::source_pos::{self, cursor_at, cursor_pos};

/// One end of an ex range.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Addr {
    /// 1-based line number.
    Line(usize),
    /// `.` — the cursor's line.
    Current,
    /// `$` — the last line.
    Last,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExRange {
    All,
    Span(Addr, Addr),
}

impl ExRange {
    pub const CURRENT: ExRange = ExRange::Span(Addr::Current, Addr::Current);

    /// The 0-based lines `[first, last]` of a buffer with `len` lines,
    /// the cursor on line `cur`.
    pub fn lines(self, cur: usize, len: usize) -> (usize, usize) {
        let at = |a: Addr| match a {
            Addr::Line(n) => n.saturating_sub(1).min(len - 1),
            Addr::Current => cur.min(len - 1),
            Addr::Last => len - 1,
        };
        match self {
            ExRange::All => (0, len - 1),
            ExRange::Span(a, b) => {
                let (a, b) = (at(a), at(b));
                (a.min(b), a.max(b))
            }
        }
    }
}

fn parse_addr(s: &str) -> Option<(Addr, &str)> {
    if let Some(rest) = s.strip_prefix('.') {
        return Some((Addr::Current, rest));
    }
    if let Some(rest) = s.strip_prefix('$') {
        return Some((Addr::Last, rest));
    }
    let digits = s.chars().take_while(char::is_ascii_digit).count();
    let n = s[..digits].parse().ok()?;
    Some((Addr::Line(n), &s[digits..]))
}

/// Split a leading range off an ex command line.
pub fn split_range(s: &str) -> (Option<ExRange>, &str) {
    if let Some(rest) = s.strip_prefix('%') {
        return (Some(ExRange::All), rest);
    }
    let Some((a, rest)) = parse_addr(s) else {
        return (None, s);
    };
    match rest.strip_prefix(',').and_then(parse_addr) {
        Some((b, rest)) => (Some(ExRange::Span(a, b)), rest),
        None => (Some(ExRange::Span(a, a)), rest),
    }
}

/// A parsed substitution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sub {
    pub range: ExRange,
    pub pattern: String,
    pub replacement: String,
    pub global: bool,
    pub ignore_case: bool,
}

/// `body` follows the `s` of the command; its first char is the
/// delimiter. `None` when `body` does not start a substitution.
pub fn parse(range: ExRange, body: &str) -> Option<Result<Sub, String>> {
    let delim = body.chars().next()?;
    if delim.is_alphanumeric() || delim.is_whitespace() || matches!(delim, '\\' | '"' | '|') {
        return None;
    }
    let mut parts = split_unescaped(&body[delim.len_utf8()..], delim);
    let pattern = parts.next().unwrap_or_default();
    let Some(replacement) = parts.next() else {
        return Some(Err("substitute: missing /replacement".into()));
    };
    let flags = parts.next().unwrap_or_default();
    if pattern.is_empty() {
        return Some(Err("substitute: empty pattern".into()));
    }
    let mut sub = Sub {
        range,
        pattern,
        replacement,
        global: false,
        ignore_case: false,
    };
    for f in flags.trim().chars() {
        match f {
            'g' => sub.global = true,
            'i' => sub.ignore_case = true,
            'I' => sub.ignore_case = false,
            other => return Some(Err(format!("substitute: flag {other} is not supported"))),
        }
    }
    Some(Ok(sub))
}

/// Split on `delim`, dropping the backslash of `\{delim}`; at most three
/// parts (pattern, replacement, flags).
fn split_unescaped(s: &str, delim: char) -> impl Iterator<Item = String> {
    let mut parts = vec![String::new()];
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        let room = parts.len() < 3;
        let cur = parts.last_mut().expect("never empty");
        if c == '\\' {
            match chars.next() {
                Some(n) if n == delim => cur.push(n),
                Some(n) => {
                    cur.push('\\');
                    cur.push(n);
                }
                None => cur.push('\\'),
            }
        } else if c == delim && room {
            parts.push(String::new());
        } else {
            cur.push(c);
        }
    }
    parts.into_iter()
}

/// Vim magic pattern → `regex` syntax.
pub fn translate_pattern(pat: &str) -> String {
    let mut out = String::new();
    let mut chars = pat.chars();
    // Inside `\{n,m}` a bare `}` closes the count.
    let mut in_count = false;
    while let Some(c) = chars.next() {
        match c {
            '}' if in_count => {
                in_count = false;
                out.push('}');
            }
            '\\' => match chars.next() {
                Some('<' | '>') => out.push_str(r"\b"),
                Some('{') => {
                    in_count = true;
                    out.push('{');
                }
                Some('}') => {
                    in_count = false;
                    out.push('}');
                }
                Some(c @ ('(' | ')' | '|' | '+')) => out.push(c),
                Some('=' | '?') => out.push('?'),
                Some(
                    c @ ('s' | 'S' | 'd' | 'D' | 'w' | 'W' | 'n' | 't' | '.' | '*' | '[' | ']'
                    | '^' | '$' | '\\'),
                ) => {
                    out.push('\\');
                    out.push(c);
                }
                Some(c) => out.push_str(&regex::escape(&c.to_string())),
                None => out.push_str(r"\\"),
            },
            '(' | ')' | '+' | '?' | '|' | '{' | '}' => {
                out.push('\\');
                out.push(c);
            }
            c => out.push(c),
        }
    }
    out
}

/// The replacement text for one match.
fn expand(rep: &str, caps: &Captures) -> String {
    let group = |i: usize| caps.get(i).map_or("", |m| m.as_str()).to_string();
    let mut out = String::new();
    let mut chars = rep.chars();
    while let Some(c) = chars.next() {
        match c {
            '&' => out.push_str(&group(0)),
            '\\' => match chars.next() {
                Some(d @ '0'..='9') => out.push_str(&group(d as usize - '0' as usize)),
                Some('r' | 'n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(c) => out.push(c),
                None => out.push('\\'),
            },
            c => out.push(c),
        }
    }
    out
}

fn compile(sub: &Sub) -> Result<Regex, String> {
    RegexBuilder::new(&translate_pattern(&sub.pattern))
        .case_insensitive(sub.ignore_case)
        .build()
        .map_err(|e| format!("E486: invalid pattern: {e}"))
}

/// What a substitution did: the new lines, how many matches it
/// replaced and the first / last line it changed.
pub struct Outcome {
    pub lines: Vec<String>,
    pub count: usize,
    pub hits: Option<(usize, usize)>,
}

/// Substitute over `lines[first..=last]`.
pub fn substitute_lines(
    lines: &[&str],
    first: usize,
    last: usize,
    re: &Regex,
    sub: &Sub,
) -> Outcome {
    let mut out: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
    let mut count = 0;
    let mut hits: Option<(usize, usize)> = None;
    for (i, line) in out.iter_mut().enumerate().take(last + 1).skip(first) {
        let mut n = 0;
        let limit = if sub.global { 0 } else { 1 };
        let replaced = re.replacen(line, limit, |caps: &Captures| {
            n += 1;
            expand(&sub.replacement, caps)
        });
        if n > 0 {
            count += n;
            hits = Some((hits.map_or(i, |h| h.0), i));
            *line = replaced.into_owned();
        }
    }
    Outcome {
        lines: out,
        count,
        hits,
    }
}

/// Run `sub` against the active document.
pub fn execute(app: &mut App, sub: Sub) -> ExResult {
    let re = match compile(&sub) {
        Ok(re) => re,
        Err(msg) => return ExResult::Err(msg),
    };
    let Some(doc) = app.document_mut() else {
        return ExResult::Err("no buffer".into());
    };
    let text = doc.source_text();
    let lines = source_pos::lines(&text);
    let cur = cursor_pos(doc).map_or(0, |p| p.0);
    let (first, last) = sub.range.lines(cur, lines.len());
    let Outcome {
        lines: new_lines,
        count,
        hits,
    } = substitute_lines(&lines, first, last, &re, &sub);
    let Some((first_hit, hit)) = hits else {
        return ExResult::Err(format!("E486: Pattern not found: {}", sub.pattern));
    };
    let mut new_text = new_lines.join("\n");
    if text.ends_with('\n') {
        new_text.push('\n');
    }
    // Lines a `\r` split shift the landing line down.
    let landing = hit
        + new_lines[..hit]
            .iter()
            .map(|l| l.matches('\n').count())
            .sum::<usize>();
    doc.snapshot();
    let undo_at = cursor_at(doc, (first_hit, 0));
    doc.set_undo_cursor(undo_at);
    let at = doc.cursor();
    if let Err(e) = doc.replace_with_text(&new_text, at) {
        return ExResult::Err(format!("substitute reparse failed: {e}"));
    }
    let line_text = source_pos::lines(&new_text)
        .get(landing)
        .map(|l| source_pos::first_non_blank(l))
        .unwrap_or(0);
    let c = cursor_at(doc, (landing, line_text));
    doc.set_cursor(c);
    app.refresh_viewport_for_cursor();
    ExResult::Ok(format!("{count} substitutions"))
}

#[cfg(test)]
#[path = "substitute_tests.rs"]
mod tests;
