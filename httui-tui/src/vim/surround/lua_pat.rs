//! Lua 5.1 patterns (`lstrlib.c`), matched over bytes like Lua does,
//! so the surroundings search runs mini.surround's own patterns:
//! classes (`%s`, `%w`, …), sets, `* + - ?`, anchors, `%b`, `%f`,
//! position / string captures and back references.

const MAX_CAPTURES: usize = 32;
const UNFINISHED: isize = -1;
const POSITION: isize = -2;

/// A capture of a successful match.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Capture {
    /// `()`: a byte offset.
    Position(usize),
    /// `(…)`: bytes `[start, end)`.
    Text(usize, usize),
}

struct Matcher<'a> {
    src: &'a [u8],
    pat: &'a [u8],
    level: usize,
    caps: [(usize, isize); MAX_CAPTURES],
}

/// `string.find(s, pat, init + 1)`: the first match starting at or
/// after byte `init`, as `[start, end)` plus its captures.
pub fn find(s: &[u8], pat: &[u8], init: usize) -> Option<(usize, usize, Vec<Capture>)> {
    let (anchor, body) = match pat.first() {
        Some(b'^') => (true, &pat[1..]),
        _ => (false, pat),
    };
    let mut m = Matcher {
        src: s,
        pat: body,
        level: 0,
        caps: [(0, 0); MAX_CAPTURES],
    };
    let mut start = init.min(s.len());
    loop {
        m.level = 0;
        if let Some(end) = m.at(start, 0) {
            return Some((start, end, m.captures(start, end)));
        }
        if anchor || start >= s.len() {
            return None;
        }
        start += 1;
    }
}

/// `string.match(s, pat)`: the captures of the first match.
pub fn captures(s: &[u8], pat: &[u8]) -> Option<Vec<Capture>> {
    find(s, pat, 0).map(|(_, _, caps)| caps)
}

impl Matcher<'_> {
    fn pat_at(&self, p: usize) -> u8 {
        self.pat.get(p).copied().unwrap_or(0)
    }

    fn src_at(&self, s: usize) -> u8 {
        self.src.get(s).copied().unwrap_or(0)
    }

    fn captures(&self, start: usize, end: usize) -> Vec<Capture> {
        if self.level == 0 {
            return vec![Capture::Text(start, end)];
        }
        self.caps[..self.level]
            .iter()
            .map(|&(init, len)| match len {
                POSITION => Capture::Position(init),
                len => Capture::Text(init, init + len.max(0) as usize),
            })
            .collect()
    }

    /// Index just past the single-char class starting at `p`.
    fn class_end(&self, p: usize) -> usize {
        match self.pat_at(p) {
            b'%' => p + 2,
            b'[' => {
                let mut q = p + 1;
                if self.pat_at(q) == b'^' {
                    q += 1;
                }
                loop {
                    if q >= self.pat.len() {
                        return self.pat.len();
                    }
                    let c = self.pat[q];
                    q += 1;
                    if c == b'%' {
                        q += 1;
                    }
                    if self.pat_at(q) == b']' {
                        return q + 1;
                    }
                }
            }
            _ => p + 1,
        }
    }

    fn single(&self, c: u8, p: usize, ep: usize) -> bool {
        match self.pat_at(p) {
            b'.' => true,
            b'%' => class(c, self.pat_at(p + 1)),
            b'[' => self.bracket(c, p, ep - 1),
            pc => pc == c,
        }
    }

    /// `[set]` from `p` (the `[`) to `ec` (the `]`).
    fn bracket(&self, c: u8, p: usize, ec: usize) -> bool {
        let mut p = p;
        let mut sig = true;
        if self.pat_at(p + 1) == b'^' {
            sig = false;
            p += 1;
        }
        p += 1;
        while p < ec {
            let pc = self.pat[p];
            if pc == b'%' {
                p += 1;
                if class(c, self.pat_at(p)) {
                    return sig;
                }
            } else if self.pat_at(p + 1) == b'-' && p + 2 < ec {
                if pc <= c && c <= self.pat[p + 2] {
                    return sig;
                }
                p += 2;
            } else if pc == c {
                return sig;
            }
            p += 1;
        }
        !sig
    }

    /// Match the pattern from `p` against the source from `s`; the end
    /// of the match on success.
    fn at(&mut self, mut s: usize, mut p: usize) -> Option<usize> {
        loop {
            match self.pat_at(p) {
                0 if p >= self.pat.len() => return Some(s),
                b'(' => {
                    return if self.pat_at(p + 1) == b')' {
                        self.start_capture(s, p + 2, POSITION)
                    } else {
                        self.start_capture(s, p + 1, UNFINISHED)
                    };
                }
                b')' => return self.end_capture(s, p + 1),
                b'%' if self.pat_at(p + 1) == b'b' => {
                    s = self.balance(s, p + 2)?;
                    p += 4;
                }
                b'%' if self.pat_at(p + 1) == b'f' => {
                    p += 2;
                    let ep = self.class_end(p);
                    let prev = if s == 0 { 0 } else { self.src_at(s - 1) };
                    if self.bracket(prev, p, ep - 1) || !self.bracket(self.src_at(s), p, ep - 1) {
                        return None;
                    }
                    p = ep;
                }
                b'%' if self.pat_at(p + 1).is_ascii_digit() => {
                    s = self.back_ref(s, self.pat_at(p + 1))?;
                    p += 2;
                }
                b'$' if p + 1 == self.pat.len() => {
                    return (s == self.src.len()).then_some(s);
                }
                _ => {
                    let ep = self.class_end(p);
                    let m = s < self.src.len() && self.single(self.src[s], p, ep);
                    match self.pat_at(ep) {
                        b'?' => {
                            if m {
                                if let Some(end) = self.at(s + 1, ep + 1) {
                                    return Some(end);
                                }
                            }
                            p = ep + 1;
                        }
                        b'*' => return self.max_expand(s, p, ep),
                        b'+' => {
                            return if m {
                                self.max_expand(s + 1, p, ep)
                            } else {
                                None
                            }
                        }
                        b'-' => return self.min_expand(s, p, ep),
                        _ => {
                            if !m {
                                return None;
                            }
                            s += 1;
                            p = ep;
                        }
                    }
                }
            }
        }
    }

    fn max_expand(&mut self, s: usize, p: usize, ep: usize) -> Option<usize> {
        let mut i = 0;
        while s + i < self.src.len() && self.single(self.src[s + i], p, ep) {
            i += 1;
        }
        loop {
            if let Some(end) = self.at(s + i, ep + 1) {
                return Some(end);
            }
            if i == 0 {
                return None;
            }
            i -= 1;
        }
    }

    fn min_expand(&mut self, mut s: usize, p: usize, ep: usize) -> Option<usize> {
        loop {
            if let Some(end) = self.at(s, ep + 1) {
                return Some(end);
            }
            if s < self.src.len() && self.single(self.src[s], p, ep) {
                s += 1;
            } else {
                return None;
            }
        }
    }

    fn start_capture(&mut self, s: usize, p: usize, what: isize) -> Option<usize> {
        if self.level >= MAX_CAPTURES {
            return None;
        }
        self.caps[self.level] = (s, what);
        self.level += 1;
        let res = self.at(s, p);
        if res.is_none() {
            self.level -= 1;
        }
        res
    }

    fn end_capture(&mut self, s: usize, p: usize) -> Option<usize> {
        let l = (0..self.level)
            .rev()
            .find(|&l| self.caps[l].1 == UNFINISHED)?;
        self.caps[l].1 = (s - self.caps[l].0) as isize;
        let res = self.at(s, p);
        if res.is_none() {
            self.caps[l].1 = UNFINISHED;
        }
        res
    }

    fn balance(&self, s: usize, p: usize) -> Option<usize> {
        let (open, close) = (self.pat_at(p), self.pat_at(p + 1));
        if s >= self.src.len() || self.src[s] != open {
            return None;
        }
        let mut depth = 1;
        let mut i = s + 1;
        while i < self.src.len() {
            let c = self.src[i];
            if c == close {
                depth -= 1;
                if depth == 0 {
                    return Some(i + 1);
                }
            } else if c == open {
                depth += 1;
            }
            i += 1;
        }
        None
    }

    fn back_ref(&self, s: usize, digit: u8) -> Option<usize> {
        let l = digit.checked_sub(b'1')? as usize;
        let (init, len) = *self.caps.get(l).filter(|_| l < self.level)?;
        if len < 0 {
            return None;
        }
        let len = len as usize;
        let want = &self.src[init..init + len];
        (self.src.len() - s >= len && &self.src[s..s + len] == want).then_some(s + len)
    }
}

/// `%x` class test, C locale: lowercase classes match, uppercase ones
/// are their complement, anything else is the literal char.
fn class(c: u8, cl: u8) -> bool {
    let res = match cl.to_ascii_lowercase() {
        b'a' => c.is_ascii_alphabetic(),
        b'c' => c.is_ascii_control(),
        b'd' => c.is_ascii_digit(),
        b'l' => c.is_ascii_lowercase(),
        b'p' => c.is_ascii_punctuation(),
        b's' => matches!(c, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r'),
        b'u' => c.is_ascii_uppercase(),
        b'w' => c.is_ascii_alphanumeric(),
        b'x' => c.is_ascii_hexdigit(),
        b'z' => c == 0,
        _ => return cl == c,
    };
    if cl.is_ascii_lowercase() {
        res
    } else {
        !res
    }
}

/// `vim.pesc`: escape the pattern magic chars of a literal.
pub fn escape(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if "^$()%.[]*+-?".contains(c) {
            out.push('%');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
#[path = "lua_pat_tests.rs"]
mod tests;
