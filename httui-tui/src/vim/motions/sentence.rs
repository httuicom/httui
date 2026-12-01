//! Sentences — vim's `findsent` (`(` / `)`) and `current_sent`
//! (`is` / `as`). A sentence ends at `.` `!` `?` followed (after any
//! closing `)` `]` `"` `'`) by a blank or the end of the line; empty
//! lines are sentence and paragraph boundaries.

use super::flat::Flat;

const ENDERS: &str = ".!?";
const CLOSERS: &str = ")]\"'";

fn is_white(c: char) -> bool {
    c == ' ' || c == '\t'
}

/// `)` (`forward`) / `(` from `start`; `None` when a count runs out of
/// text before its last step.
pub(super) fn find(f: &Flat, start: usize, count: usize, forward: bool) -> Option<usize> {
    let step = |p: usize| if forward { f.incl(p) } else { f.decl(p) };
    let mut pos = start;
    let mut left = count as isize;
    while left > 0 {
        left -= 1;
        let prev_pos = pos;
        let mut noskip = false;
        let mut found = false;
        if f.is_nul(pos) {
            while let Some(p) = step(pos) {
                pos = p;
                if !f.is_nul(pos) {
                    break;
                }
            }
            found = forward;
        } else if !forward {
            pos = f.decl(pos).unwrap_or(pos);
        }
        if !found {
            pos = back_to_text(f, pos, forward);
            match sentence_end(f, pos, forward, &step) {
                Ok(p) => pos = p,
                Err(_) if left > 0 => return None,
                Err(p) => {
                    pos = p;
                    noskip = true;
                }
            }
        }
        while !noskip && is_white(f.at(pos)) {
            let next = f.incl_or_end(pos);
            if next == pos {
                break;
            }
            pos = next;
        }
        if pos == prev_pos {
            match step(pos) {
                Some(p) => pos = p,
                None if left > 0 => return None,
                None => break,
            }
            left += 1;
        }
    }
    Some(pos)
}

/// Back over blanks and sentence punctuation to the char a sentence
/// scan starts from.
fn back_to_text(f: &Flat, mut pos: usize, forward: bool) -> usize {
    let mut found_dot = false;
    loop {
        let c = f.at(pos);
        if !(is_white(c) || ENDERS.contains(c) || CLOSERS.contains(c)) || f.is_nul(pos) {
            return pos;
        }
        let Some(tpos) = f.decl(pos) else {
            return pos;
        };
        if (f.on_empty_line(tpos) && forward) || found_dot {
            return pos;
        }
        if ENDERS.contains(c) {
            found_dot = true;
        }
        let before = f.at(tpos);
        if CLOSERS.contains(c) && !(ENDERS.contains(before) || CLOSERS.contains(before)) {
            return pos;
        }
        pos = tpos;
    }
}

/// Walk to the sentence boundary from `pos`. `Err` carries where the
/// walk ran off the text: forward, the last line's NUL, where vim's
/// failing `incl` leaves the cursor.
fn sentence_end(
    f: &Flat,
    mut pos: usize,
    forward: bool,
    step: &dyn Fn(usize) -> Option<usize>,
) -> Result<usize, usize> {
    let start_line = f.line_of(pos);
    loop {
        if f.is_nul(pos) {
            let line = f.line_of(pos);
            if !forward && line != start_line {
                return Ok(f.line_start(line + 1));
            }
            return Ok(pos);
        }
        if ENDERS.contains(f.at(pos)) {
            let mut tpos = pos;
            let mut ran_out = false;
            loop {
                match f.inc(tpos) {
                    Some((p, _)) => tpos = p,
                    None => {
                        ran_out = true;
                        break;
                    }
                }
                if !CLOSERS.contains(f.at(tpos)) || f.is_nul(tpos) {
                    break;
                }
            }
            if ran_out || is_white(f.at(tpos)) || f.is_nul(tpos) {
                if f.is_nul(tpos) {
                    tpos = f.inc(tpos).map_or(tpos, |(p, _)| p);
                }
                return Ok(tpos);
            }
        }
        match step(pos) {
            Some(p) => pos = p,
            None if forward => return Err(f.line_end(f.line_of(pos))),
            None => return Err(pos),
        }
    }
}

fn first_blank(f: &Flat, mut pos: usize) -> usize {
    while let Some(p) = f.decl(pos) {
        pos = p;
        if !is_white(f.at(pos)) {
            return f.incl_or_end(pos);
        }
    }
    pos
}

fn forward_ends(f: &Flat, mut pos: usize, count: usize, mut at_start: bool) -> usize {
    for left in (0..count).rev() {
        pos = find(f, pos, 1, true).unwrap_or(pos);
        if at_start {
            pos = first_blank(f, pos);
        }
        if left == 0 || at_start {
            pos = f.decl(pos).unwrap_or(pos);
        }
        at_start = !at_start;
    }
    pos
}

/// `is` / `as`: the `[start, end)` chars of `count` sentences (and
/// the blanks between them) around `cursor`.
pub(crate) fn object(f: &Flat, cursor: usize, count: usize, around: bool) -> (usize, usize) {
    let next = find(f, cursor, 1, true).unwrap_or(cursor);
    let mut pos = cursor;
    while is_white(f.at(pos)) {
        let step = f.incl_or_end(pos);
        if step == pos {
            break;
        }
        pos = step;
    }
    let start_blank = pos == next;
    let (mut start, cur) = if start_blank {
        (first_blank(f, cursor), next)
    } else {
        let s = find(f, next, 1, false).unwrap_or(next);
        (s, s)
    };
    let n = if around {
        count * 2
    } else {
        count - usize::from(start_blank)
    };
    let mut end = if n > 0 {
        forward_ends(f, cur, n, true)
    } else {
        f.decl(cur).unwrap_or(cur)
    };
    if around {
        if start_blank {
            end = first_blank(f, end);
            if is_white(f.at(end)) {
                end = f.decl(end).unwrap_or(end);
            }
        } else if !is_white(f.at(end)) {
            start = first_blank(f, start);
        }
    }
    (start, end + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "One two.  Three? Four\n\nFive (six). Seven";

    #[test]
    fn close_paren_walks_sentence_starts() {
        let f = Flat::from_text(TEXT);
        assert_eq!(find(&f, 0, 1, true), Some(10));
        assert_eq!(find(&f, 10, 1, true), Some(17));
        assert_eq!(find(&f, 17, 1, true), Some(22), "empty line");
        assert_eq!(find(&f, 22, 1, true), Some(23));
        assert_eq!(find(&f, 23, 1, true), Some(35));
        assert_eq!(find(&f, 0, 9, true), None);
    }

    #[test]
    fn open_paren_walks_back() {
        let f = Flat::from_text(TEXT);
        assert_eq!(find(&f, 38, 1, false), Some(35));
        assert_eq!(find(&f, 35, 1, false), Some(23));
        assert_eq!(find(&f, 23, 1, false), Some(22));
        assert_eq!(find(&f, 12, 1, false), Some(10));
        assert_eq!(find(&f, 10, 1, false), Some(0));
        assert_eq!(find(&f, 0, 1, false), Some(0));
    }

    #[test]
    fn sentence_objects() {
        let f = Flat::from_text(TEXT);
        assert_eq!(object(&f, 4, 1, false), (0, 8));
        assert_eq!(object(&f, 4, 1, true), (0, 10));
        assert_eq!(object(&f, 12, 1, false), (10, 16));
        assert_eq!(object(&f, 8, 1, false), (8, 10), "on the blanks");
        assert_eq!(object(&f, 38, 1, true), (34, 40), "no blank after");
        assert_eq!(find(&f, 35, 1, true), Some(40), "end: the last NUL");
    }
}
