//! `/` and `?` search over the whole document text — prose and block
//! raw text alike — with vim patterns run through the `regex` crate
//! (see [`translate`]). Smartcase: a pattern without uppercase matches
//! case-insensitively; `\c` / `\C` force either way.

use std::cell::RefCell;

use regex::{Regex, RegexBuilder};

use crate::vim::motions::flat::Flat;

/// Search offset typed after the pattern (`/pat/e+1`, `/pat/+2`, ...).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Offset {
    #[default]
    None,
    /// `/pat/{n}` — `n` lines down from the match, linewise.
    Line(i32),
    /// `/pat/e{n}` — `n` chars from the match's last char.
    End(i32),
    /// `/pat/s{n}` / `/pat/b{n}` — `n` chars from the match start.
    Start(i32),
}

impl Offset {
    /// Parse the text after the delimiter; anything unknown is no offset.
    pub fn parse(text: &str) -> Offset {
        let num = |s: &str| -> i32 {
            match s {
                "" => 0,
                "+" => 1,
                "-" => -1,
                _ => s.parse().unwrap_or(0),
            }
        };
        match text.chars().next() {
            None => Offset::None,
            Some('e') => Offset::End(num(&text[1..])),
            Some('s' | 'b') => Offset::Start(num(&text[1..])),
            Some(_) => {
                let n = num(text);
                if n == 0 && !text.starts_with(['+', '-', '0']) {
                    Offset::None
                } else {
                    Offset::Line(n)
                }
            }
        }
    }
}

/// Split a typed query at its first unescaped `delim` (`/` or `?`).
pub fn split_query(raw: &str, delim: char) -> (String, Offset) {
    let mut escaped = false;
    for (i, c) in raw.char_indices() {
        if escaped {
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == delim {
            return (raw[..i].to_string(), Offset::parse(&raw[i + 1..]));
        }
    }
    (raw.to_string(), Offset::None)
}

/// Smartcase: an uppercase letter that is not part of a `\X` atom.
pub fn is_case_sensitive(pattern: &str) -> bool {
    let mut escaped = false;
    pattern.chars().any(|c| {
        let hit = !escaped && c.is_uppercase();
        escaped = !escaped && c == '\\';
        hit
    })
}

/// Vim pattern (default `magic`) to a `regex` source, plus the `\c` /
/// `\C` case override. `\<` `\>` become `\b`; `\(` `\)` `\|` `\+` `\=`
/// `\?` `\{n,m}` `\{-}` turn into their regex forms; `\s` `\d` `\w`
/// `\a` `\l` `\u` `\x` `\h` (and negations) into classes. Unescaped
/// regex syntax vim takes literally (`+ ? ( ) | { }`) is escaped.
pub fn translate(pattern: &str) -> (String, Option<bool>) {
    let chars: Vec<char> = pattern.chars().collect();
    let mut out = String::new();
    let mut case = None;
    let mut i = 0;
    let lit = |out: &mut String, c: char| out.push_str(&regex::escape(c.encode_utf8(&mut [0; 4])));
    let at_atom_start = |out: &str| out.is_empty() || out.ends_with('(') || out.ends_with('|');
    while i < chars.len() {
        let c = chars[i];
        i += 1;
        if c == '\\' && i < chars.len() {
            let n = chars[i];
            i += 1;
            match n {
                '<' | '>' => out.push_str("\\b"),
                '(' | ')' | '|' => out.push(n),
                '+' | '=' | '?' if !at_atom_start(&out) => {
                    out.push(if n == '+' { '+' } else { '?' })
                }
                '{' => {
                    let close = chars[i..].iter().position(|&ch| ch == '}');
                    let Some(len) = close else {
                        lit(&mut out, '{');
                        continue;
                    };
                    let body: String = chars[i..i + len].iter().filter(|&&ch| ch != '\\').collect();
                    i += len + 1;
                    let (lazy, range) = match body.strip_prefix('-') {
                        Some(r) => (true, r.to_string()),
                        None => (false, body),
                    };
                    out.push_str(&if range.is_empty() {
                        "*".into()
                    } else {
                        format!("{{{range}}}")
                    });
                    if lazy {
                        out.push('?');
                    }
                }
                'c' => case = Some(false),
                'C' => case = Some(true),
                'n' => out.push_str("\\n"),
                't' => out.push_str("\\t"),
                _ => match class_atom(n) {
                    Some(class) => out.push_str(class),
                    None => lit(&mut out, n),
                },
            }
            continue;
        }
        match c {
            '.' => out.push('.'),
            '*' if !at_atom_start(&out) => out.push('*'),
            '^' if at_atom_start(&out) => out.push('^'),
            '$' if i == chars.len() || matches!(chars.get(i..i + 2), Some(['\\', '|' | ')'])) => {
                out.push('$')
            }
            '[' => match bracket(&chars[i..]) {
                Some((class, used)) => {
                    out.push_str(&class);
                    i += used;
                }
                None => lit(&mut out, '['),
            },
            _ => lit(&mut out, c),
        }
    }
    (out, case)
}

fn class_atom(c: char) -> Option<&'static str> {
    Some(match c {
        's' => "[ \\t]",
        'S' => "[^ \\t\\n]",
        'd' => "[0-9]",
        'D' => "[^0-9\\n]",
        'w' => "[0-9A-Za-z_]",
        'W' => "[^0-9A-Za-z_\\n]",
        'a' => "[A-Za-z]",
        'A' => "[^A-Za-z\\n]",
        'l' => "[a-z]",
        'L' => "[^a-z\\n]",
        'u' => "[A-Z]",
        'U' => "[^A-Z\\n]",
        'x' => "[0-9A-Fa-f]",
        'X' => "[^0-9A-Fa-f\\n]",
        'h' => "[A-Za-z_]",
        'H' => "[^A-Za-z_\\n]",
        _ => return None,
    })
}

/// A `[...]` collection starting after the `[`: its regex form and the
/// chars it used, `None` when it never closes (then `[` is literal).
fn bracket(rest: &[char]) -> Option<(String, usize)> {
    let mut out = String::from("[");
    let mut i = 0;
    if rest.first() == Some(&'^') {
        out.push('^');
        i += 1;
    }
    let first = i;
    while i < rest.len() {
        let c = rest[i];
        match c {
            ']' if i > first => return Some((out + "]", i + 1)),
            '\\' if i + 1 < rest.len() => {
                out.push_str(&regex::escape(rest[i + 1].encode_utf8(&mut [0; 4])));
                i += 1;
            }
            '[' if rest.get(i + 1) == Some(&':') => {
                let end = rest[i..].windows(2).position(|w| w == [':', ']'])?;
                out.extend(&rest[i..i + end + 2]);
                i += end + 1;
            }
            '[' | ']' | '&' | '~' => {
                out.push('\\');
                out.push(c);
            }
            _ => out.push(c),
        }
        i += 1;
    }
    None
}

thread_local! {
    static CACHE: RefCell<Option<(String, bool, Option<Regex>)>> = const { RefCell::new(None) };
}

/// Compile `pattern`; smartcase decides the case unless it says `\c` /
/// `\C`. A pattern the translation still gets wrong searches literally.
pub fn compile(pattern: &str) -> Option<Regex> {
    compile_with(pattern, is_case_sensitive(pattern))
}

fn compile_with(pattern: &str, case_sensitive: bool) -> Option<Regex> {
    if pattern.is_empty() {
        return None;
    }
    let hit = CACHE.with(|c| {
        c.borrow()
            .as_ref()
            .filter(|(p, cs, _)| p == pattern && *cs == case_sensitive)
            .map(|(_, _, re)| re.clone())
    });
    if let Some(re) = hit {
        return re;
    }
    let (source, case) = translate(pattern);
    let sensitive = case.unwrap_or(case_sensitive);
    let build = |src: &str| {
        RegexBuilder::new(src)
            .multi_line(true)
            .case_insensitive(!sensitive)
            .build()
            .ok()
    };
    let re = build(&source).or_else(|| build(&regex::escape(pattern)));
    CACHE.with(|c| *c.borrow_mut() = Some((pattern.to_string(), case_sensitive, re.clone())));
    re
}

/// Char ranges of `pattern` in `line`, for the search highlight.
pub fn find_matches_in_line(
    line: &str,
    pattern: &str,
    case_sensitive: bool,
) -> Vec<(usize, usize)> {
    let Some(re) = compile_with(pattern, case_sensitive) else {
        return Vec::new();
    };
    re.find_iter(line)
        .filter(|m| !m.is_empty())
        .map(|m| {
            (
                line[..m.start()].chars().count(),
                line[..m.end()].chars().count(),
            )
        })
        .collect()
}

/// Every match of `pattern` in the flat text, as char ranges.
pub(crate) fn all_matches(f: &Flat, pattern: &str) -> Vec<(usize, usize)> {
    let Some(re) = compile(pattern) else {
        return Vec::new();
    };
    let text: String = f.chars.iter().collect();
    let mut char_at = Vec::with_capacity(text.len() + 1);
    for (ci, (bi, ch)) in text.char_indices().enumerate() {
        char_at.resize(bi + 1, ci);
        char_at.resize(bi + ch.len_utf8(), ci);
    }
    char_at.push(f.len());
    re.find_iter(&text)
        .map(|m| (char_at[m.start()], char_at[m.end()]))
        .collect()
}

/// Where a search from `pos` lands: the next match (wrapping around the
/// text) in `forward` direction, moved by `offset`. Matches are judged
/// by where they put the cursor, so `n` after `/pat/e` moves on.
pub(crate) fn find_from(
    f: &Flat,
    pos: usize,
    pattern: &str,
    forward: bool,
    offset: Offset,
) -> Option<usize> {
    let landings: Vec<usize> = all_matches(f, pattern)
        .into_iter()
        .map(|m| land(f, m, offset))
        .collect();
    if forward {
        landings
            .iter()
            .find(|&&p| p > pos)
            .or_else(|| landings.first())
            .copied()
    } else {
        landings
            .iter()
            .rev()
            .find(|&&p| p < pos)
            .or_else(|| landings.last())
            .copied()
    }
}

fn land(f: &Flat, (start, end): (usize, usize), offset: Offset) -> usize {
    let shift = |p: usize, n: i32| p.saturating_add_signed(n as isize).min(f.len());
    match offset {
        Offset::None => start,
        Offset::Start(n) => shift(start, n),
        Offset::End(n) => shift(end.saturating_sub(1).max(start), n),
        Offset::Line(n) => {
            let line = f.line_of(start).saturating_add_signed(n as isize);
            f.first_non_blank(line.min(f.line_count() - 1))
        }
    }
}

/// `gn` / `gN`: the match under the cursor, else the next (previous)
/// one — `[start, end)` chars.
pub(crate) fn match_around(
    f: &Flat,
    pos: usize,
    pattern: &str,
    forward: bool,
) -> Option<(usize, usize)> {
    let matches = all_matches(f, pattern);
    if let Some(m) = matches.iter().find(|(s, e)| *s <= pos && pos < *e) {
        return Some(*m);
    }
    if forward {
        matches
            .iter()
            .find(|(s, _)| *s > pos)
            .or(matches.first())
            .copied()
    } else {
        matches
            .iter()
            .rev()
            .find(|(s, _)| *s < pos)
            .or(matches.last())
            .copied()
    }
}

#[cfg(test)]
#[path = "search_tests.rs"]
mod tests;
