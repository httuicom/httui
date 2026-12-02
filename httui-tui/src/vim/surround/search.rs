//! mini.surround's search for the surrounding a `ds` / `cs` acts on,
//! with `search_method = "cover_or_next"`: the narrowest match covering
//! the cursor, else the nearest one starting after it. The cursor's
//! line is searched first, then 20 lines around it. A count asks for
//! the n-th surrounding outwards.

use ropey::Rope;

use super::lua_pat::{self, Capture};

/// Lines searched around the cursor's when its own line has no match.
const NEIGHBOR_LINES: usize = 20;

/// An input surrounding: per nesting level, alternative patterns; the
/// last level's pattern also splits a match into its two parts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputSpec {
    levels: Vec<Vec<String>>,
}

impl InputSpec {
    /// The built-in surrounding for `id` (`?` excluded: it is custom).
    pub fn builtin(id: char) -> Self {
        let level = |alts: &[&str]| alts.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let pair = |o: char, c: char| format!("%b{o}{c}");
        let levels = match id {
            '(' | '[' | '{' | '<' => {
                let close = closing(id);
                vec![vec![pair(id, close)], level(&["^.%s*().-()%s*.$"])]
            }
            ')' | ']' | '}' | '>' => {
                let open = opening(id);
                vec![vec![pair(open, id)], level(&["^.().*().$"])]
            }
            'b' => vec![level(&["%b()", "%b[]", "%b{}"]), level(&["^.().*().$"])],
            'q' => vec![level(&["'.-'", "\".-\"", "`.-`"]), level(&["^.().*().$"])],
            't' => vec![
                level(&["<(%w-)%f[^<%w][^<>]->.-</%1>"]),
                level(&["^<.->().*()</[^/]->$"]),
            ],
            'f' => vec![
                level(&["%f[%w_%.][%w_%.]+%b()"]),
                level(&["^.-%(().*()%)$"]),
            ],
            c => {
                let e = lua_pat::escape(&c.to_string());
                vec![vec![format!("{e}().-(){e}")]]
            }
        };
        Self { levels }
    }

    /// `?`: the left and right parts typed at the prompts.
    pub fn custom(left: &str, right: &str) -> Self {
        let (l, r) = (lua_pat::escape(left), lua_pat::escape(right));
        Self {
            levels: vec![vec![format!("{l}().-(){r}")]],
        }
    }

    /// Every combination of one alternative per level.
    fn nested(&self) -> Vec<Vec<&str>> {
        let mut out: Vec<Vec<&str>> = vec![Vec::new()];
        for alts in &self.levels {
            out = out
                .iter()
                .flat_map(|prefix| {
                    alts.iter().map(move |a| {
                        let mut v = prefix.clone();
                        v.push(a.as_str());
                        v
                    })
                })
                .collect();
        }
        out
    }
}

fn closing(open: char) -> char {
    match open {
        '(' => ')',
        '[' => ']',
        '{' => '}',
        _ => '>',
    }
}

fn opening(close: char) -> char {
    match close {
        ')' => '(',
        ']' => '[',
        '}' => '{',
        _ => '<',
    }
}

/// `[from, to)` bytes of the searched text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub from: usize,
    pub to: usize,
}

/// The two parts of a surrounding, as rope char ranges `[start, end)`.
/// `end` past the rope stands for the newline after its last line,
/// which is not in the rope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Found {
    pub left: (usize, usize),
    pub right: (usize, usize),
}

/// Find the `count`-th surrounding `spec` describes around the cursor
/// at `(line, col)` (col in chars) of `rope`.
pub fn find(rope: &Rope, line: usize, col: usize, spec: &InputSpec, count: usize) -> Option<Found> {
    let hay = Haystack::new(rope, line, col);
    let (left, right) = search(&hay, spec, count.max(1))?;
    Some(Found {
        left: (hay.char_at(left.from), hay.char_at(left.to)),
        right: (hay.char_at(right.from), hay.char_at(right.to)),
    })
}

/// The lines around the cursor, each followed by `\n`.
struct Haystack {
    text: Vec<u8>,
    /// Rope char offset of the text's first byte.
    base: usize,
    /// Bytes of the cursor's line, its `\n` included.
    line: (usize, usize),
    cursor: usize,
}

impl Haystack {
    fn new(rope: &Rope, line: usize, col: usize) -> Self {
        let last = rope.len_lines().saturating_sub(1);
        let line = line.min(last);
        let first = line.saturating_sub(NEIGHBOR_LINES);
        let mut text = Vec::new();
        let mut cur = (0, 0);
        let mut cursor = 0;
        for l in first..=(line + NEIGHBOR_LINES).min(last) {
            let content = crate::vim::edit::line_text(rope, l);
            if l == line {
                cur.0 = text.len();
                cursor = text.len() + content.chars().take(col).map(char::len_utf8).sum::<usize>();
            }
            text.extend_from_slice(content.as_bytes());
            text.push(b'\n');
            if l == line {
                cur.1 = text.len();
            }
        }
        Self {
            text,
            base: rope.line_to_char(first),
            line: cur,
            cursor,
        }
    }

    fn char_at(&self, byte: usize) -> usize {
        let upto = &self.text[..byte.min(self.text.len())];
        self.base + String::from_utf8_lossy(upto).chars().count()
    }
}

/// mini.surround's `find_surrounding_region_pair`.
fn search(hay: &Haystack, spec: &InputSpec, count: usize) -> Option<(Span, Span)> {
    let reference = Span {
        from: hay.cursor,
        to: hay.cursor,
    };
    let mut window = hay.line;
    let mut find_next = |cur: Span| -> Option<(Span, String)> {
        if let Some(hit) = best_match(hay, window, spec, cur) {
            return Some(hit);
        }
        if window == (0, hay.text.len()) {
            return None;
        }
        window = (0, hay.text.len());
        best_match(hay, window, spec, cur)
    };
    let mut hit = (reference, String::new());
    for _ in 0..count {
        hit = find_next(hit.0)?;
    }
    let mut parts = extract(&hay.text, hit.0, &hit.1)?;
    if covering(reference, outer(parts)) {
        hit = find_next(hit.0)?;
        parts = extract(&hay.text, hit.0, &hit.1)?;
        if covering(reference, outer(parts)) {
            return None;
        }
    }
    Some(parts)
}

fn outer((left, right): (Span, Span)) -> Span {
    Span {
        from: left.from,
        to: right.to,
    }
}

/// The best span in `window` and the pattern that splits it.
fn best_match(
    hay: &Haystack,
    window: (usize, usize),
    spec: &InputSpec,
    reference: Span,
) -> Option<(Span, String)> {
    let text = &hay.text[window.0..window.1];
    let mut best: Option<(Span, String)> = None;
    for nested in spec.nested() {
        let mut visited = std::collections::HashSet::new();
        each_match(text, window.0, &nested, 0, &mut visited, &mut |span| {
            if better(span, best.as_ref().map(|b| b.0), reference) {
                best = Some((span, nested[nested.len() - 1].to_string()));
            }
        });
    }
    best
}

/// Every span matching the nested patterns, depth first.
fn each_match(
    text: &[u8],
    offset: usize,
    nested: &[&str],
    level: usize,
    visited: &mut std::collections::HashSet<(usize, usize)>,
    f: &mut dyn FnMut(Span),
) {
    let mut init = 0;
    while init < text.len() {
        let Some((from, to)) = pattern_find(text, nested[level], init) else {
            break;
        };
        if level + 1 == nested.len() {
            let span = Span {
                from: from + offset,
                to: to + offset,
            };
            if visited.insert((span.from, span.to)) {
                f(span);
            }
        } else {
            each_match(
                &text[from..to],
                offset + from,
                nested,
                level + 1,
                visited,
                f,
            );
        }
        init = from + 1;
    }
}

/// mini.surround's `string_find`: `^` only matches at the start, and an
/// `x.-y` pattern yields its narrowest match ending where the first
/// one does.
fn pattern_find(s: &[u8], pat: &str, init: usize) -> Option<(usize, usize)> {
    if pat.starts_with('^') {
        if init > 0 {
            return None;
        }
        return lua_pat::find(s, pat.as_bytes(), 0).map(|(a, b, _)| (a, b));
    }
    let (mut from, mut to) = lua_pat::find(s, pat.as_bytes(), init).map(|(a, b, _)| (a, b))?;
    if !narrowest(pat) {
        return Some((from, to));
    }
    let mut cur = (from, to);
    while cur.1 == to {
        (from, to) = cur;
        match lua_pat::find(s, pat.as_bytes(), cur.0 + 1) {
            Some((a, b, _)) => cur = (a, b),
            None => break,
        }
    }
    Some((from, to))
}

/// The first `.-` of the pattern follows something other than `%`.
fn narrowest(pat: &str) -> bool {
    let b = pat.as_bytes();
    (1..b.len().saturating_sub(1))
        .find(|&i| b[i] == b'.' && b[i + 1] == b'-')
        .is_some_and(|i| b[i - 1] != b'%')
}

/// Split the matched `span` with the last level's pattern.
fn extract(text: &[u8], span: Span, pat: &str) -> Option<(Span, Span)> {
    let s = &text[span.from..span.to];
    let pos = lua_pat::captures(s, pat.as_bytes())?
        .into_iter()
        .map(|c| match c {
            Capture::Position(p) => Some(p + span.from),
            Capture::Text(..) => None,
        })
        .collect::<Option<Vec<_>>>()?;
    let at = |from, to| Span { from, to };
    match pos[..] {
        [l, r] => Some((at(span.from, l), at(r, span.to))),
        [a, b, c, d] => Some((at(a, b), at(c, d))),
        _ => None,
    }
}

/// `cover_or_next`: a span covering the reference beats one that does
/// not (narrower wins), else the nearest one starting after it.
fn better(cand: Span, cur: Option<Span>, reference: Span) -> bool {
    if covering(reference, cand) || cand == reference {
        return false;
    }
    let cand_covers = covering(cand, reference);
    let cur_covers = cur.is_some_and(|c| covering(c, reference));
    match (cand_covers, cur_covers, cur) {
        (true, true, Some(c)) => return cand.to - cand.from < c.to - c.from,
        (true, false, _) => return true,
        (false, true, _) => return false,
        _ => {}
    }
    if !(reference.from <= cand.from && reference.to <= cand.to) {
        return false;
    }
    match cur {
        None => true,
        Some(c) => cand.from.abs_diff(reference.from) < c.from.abs_diff(reference.from),
    }
}

fn covering(span: Span, inner: Span) -> bool {
    if span.from == span.to {
        return span == inner;
    }
    if inner.from == inner.to {
        return span.from <= inner.from && inner.to < span.to;
    }
    span.from <= inner.from && inner.to <= span.to
}

#[cfg(test)]
#[path = "search_tests.rs"]
mod tests;
