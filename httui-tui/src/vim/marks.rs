//! Buffer marks `a`-`z` plus the previous-context mark (`''` /
//! `` `` ``). Positions are `(line, col)` pairs over the document's
//! source text, so they survive the segment reshuffles a re-parse does,
//! and [`Marks::adjust`] shifts them when an edit adds or removes lines
//! above them — a mark on a deleted line is erased, like vim.

/// `(line, col)`, both 0-based, col in chars.
pub type MarkPos = (usize, usize);

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Marks {
    named: [Option<MarkPos>; 26],
    context: Option<MarkPos>,
}

fn slot(name: char) -> Option<usize> {
    name.is_ascii_lowercase()
        .then(|| name as usize - 'a' as usize)
}

impl Marks {
    pub fn is_empty(&self) -> bool {
        self.context.is_none() && self.named.iter().all(Option::is_none)
    }

    /// `m{name}`. `'` / `` ` `` set the context mark. Returns `false`
    /// for a name marks can't hold.
    pub fn set(&mut self, name: char, pos: MarkPos) -> bool {
        if matches!(name, '\'' | '`') {
            self.context = Some(pos);
            return true;
        }
        match slot(name) {
            Some(i) => {
                self.named[i] = Some(pos);
                true
            }
            None => false,
        }
    }

    pub fn get(&self, name: char) -> Option<MarkPos> {
        if matches!(name, '\'' | '`') {
            return self.context;
        }
        self.named[slot(name)?]
    }

    /// The text went from `old` to `new`: lines after the changed run
    /// move by the line delta; a mark inside the run keeps its line
    /// while the run still reaches it, else its line was deleted.
    pub fn adjust(&mut self, old: &str, new: &str) {
        let o: Vec<&str> = old.split('\n').collect();
        let n: Vec<&str> = new.split('\n').collect();
        let prefix = o.iter().zip(&n).take_while(|(a, b)| a == b).count();
        let room = o.len().min(n.len()) - prefix;
        let suffix = (0..room)
            .take_while(|&i| o[o.len() - 1 - i] == n[n.len() - 1 - i])
            .count();
        let (old_end, new_end) = (o.len() - suffix, n.len() - suffix);
        let shift = |pos: Option<MarkPos>| -> Option<MarkPos> {
            let (line, col) = pos?;
            if line < prefix {
                Some((line, col))
            } else if line >= old_end {
                Some((line + new_end - old_end, col))
            } else if line < new_end {
                Some((line, col))
            } else {
                None
            }
        };
        for m in self.named.iter_mut() {
            *m = shift(*m);
        }
        self.context = shift(self.context);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_and_get_named_and_context_marks() {
        let mut m = Marks::default();
        assert!(m.is_empty());
        assert!(m.set('a', (2, 3)));
        assert_eq!(m.get('a'), Some((2, 3)));
        assert!(!m.set('A', (0, 0)));
        assert!(!m.set('1', (0, 0)));
        assert_eq!(m.get('b'), None);
        assert_eq!(m.get('!'), None);
        assert!(m.set('\'', (5, 1)));
        assert_eq!(m.get('`'), Some((5, 1)));
        assert!(!m.is_empty());
    }

    #[test]
    fn marks_below_an_inserted_line_move_down() {
        let mut m = Marks::default();
        m.set('a', (0, 1));
        m.set('b', (2, 4));
        m.set('\'', (1, 0));
        m.adjust("a\nb\nc", "a\nnew\nb\nc");
        assert_eq!(m.get('a'), Some((0, 1)));
        assert_eq!(m.get('b'), Some((3, 4)));
        assert_eq!(m.get('\''), Some((2, 0)));
    }

    #[test]
    fn a_mark_on_a_deleted_line_is_erased_and_later_ones_move_up() {
        let mut m = Marks::default();
        m.set('a', (1, 0));
        m.set('b', (2, 2));
        m.adjust("a\nb\nc", "a\nc");
        assert_eq!(m.get('a'), None);
        assert_eq!(m.get('b'), Some((1, 2)));
    }

    #[test]
    fn a_mark_on_a_changed_line_stays() {
        let mut m = Marks::default();
        m.set('a', (1, 3));
        m.adjust("a\nbbbb\nc", "a\nbb\nc");
        assert_eq!(m.get('a'), Some((1, 3)));
        m.adjust("a\nbb\nc", "a\nbb\nc");
        assert_eq!(m.get('a'), Some((1, 3)));
    }
}
