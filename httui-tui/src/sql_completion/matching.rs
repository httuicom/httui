//! How a typed word matches a schema name or a reference key, best
//! first: the name starts with it, a word inside the name starts with
//! it (`sett` → `user_settings`), it sits anywhere in the name, its
//! letters appear in order with gaps from the start of a word
//! (`sttings`), or it is a near miss (`sertings`). Keywords keep plain prefix matching; fuzzy tiers there
//! would flood the popup with unrelated words.

/// Ordered best → worst, so sorting by `Rank` puts the closest matches
/// on top.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Rank {
    Prefix,
    WordStart,
    Substring,
    /// Letters in order with gaps, the first one starting a word. Holds
    /// the negated subsequence score so a tighter match sorts first.
    Subsequence(i32),
    /// Edit distance to the closest prefix of the name or of a word in it.
    Typo(usize),
}

/// Below this many typed letters only prefix / word / substring matches
/// count: two letters in order match too much to be useful.
const MIN_SUBSEQUENCE_LEN: usize = 3;

/// `None` when `query` doesn't match `candidate` at all. Case-insensitive.
pub(crate) fn rank(query: &str, candidate: &str) -> Option<Rank> {
    let q = query.to_ascii_lowercase();
    let c = candidate.to_ascii_lowercase();
    if c.starts_with(&q) {
        return Some(Rank::Prefix);
    }
    let words: Vec<&str> = c
        .split(|ch: char| !ch.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    if words.iter().any(|w| w.starts_with(&q)) {
        return Some(Rank::WordStart);
    }
    if c.contains(&q) {
        return Some(Rank::Substring);
    }
    let q_len = q.chars().count();
    if q_len >= MIN_SUBSEQUENCE_LEN {
        if let Some(score) = subsequence_from_a_word(&q, &c) {
            return Some(Rank::Subsequence(-score));
        }
    }
    let allowed = allowed_typos(q_len);
    if allowed == 0 {
        return None;
    }
    std::iter::once(c.as_str())
        .chain(words.iter().copied())
        .map(|w| near_prefix_distance(&q, w))
        .min()
        .filter(|d| *d <= allowed)
        .map(Rank::Typo)
}

/// Best subsequence score of `query` anchored at a word start of
/// `candidate`, so `sett` doesn't pick letters out of `re|set|_|t|okens`.
fn subsequence_from_a_word(query: &str, candidate: &str) -> Option<i32> {
    let first = query.chars().next()?;
    let mut best = None;
    let mut prev_alnum = false;
    for (i, ch) in candidate.char_indices() {
        let alnum = ch.is_ascii_alphanumeric();
        if alnum && !prev_alnum && ch == first {
            let score = crate::vim::quickopen::fuzzy_score(&candidate[i..], query);
            best = best.max(score);
        }
        prev_alnum = alnum;
    }
    best
}

/// One slip from four letters on, two from eight; shorter words are
/// too ambiguous to guess at.
fn allowed_typos(len: usize) -> usize {
    match len {
        0..=3 => 0,
        4..=7 => 1,
        _ => 2,
    }
}

/// Distance from `query` to the closest prefix of `word` one letter
/// shorter, as long or one longer, so a word still being typed counts.
fn near_prefix_distance(query: &str, word: &str) -> usize {
    let q: Vec<char> = query.chars().collect();
    let w: Vec<char> = word.chars().collect();
    let lo = q.len().saturating_sub(1).min(w.len());
    let hi = (q.len() + 1).min(w.len());
    (lo..=hi)
        .map(|len| osa_distance(&q, &w[..len]))
        .min()
        .unwrap_or(usize::MAX)
}

/// Optimal string alignment distance: insertions, deletions,
/// substitutions and swaps of two adjacent letters each cost one.
fn osa_distance(a: &[char], b: &[char]) -> usize {
    let mut d = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in d[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut best = (d[i - 1][j] + 1)
                .min(d[i][j - 1] + 1)
                .min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(d[i - 2][j - 2] + 1);
            }
            d[i][j] = best;
        }
    }
    d[a.len()][b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiers_go_from_prefix_to_typo() {
        assert_eq!(rank("user", "user_settings"), Some(Rank::Prefix));
        assert_eq!(rank("USER", "user_settings"), Some(Rank::Prefix));
        assert_eq!(rank("", "anything"), Some(Rank::Prefix));
        assert_eq!(rank("sett", "user_settings"), Some(Rank::WordStart));
        assert_eq!(rank("ttin", "user_settings"), Some(Rank::Substring));
        assert!(matches!(
            rank("sttings", "user_settings"),
            Some(Rank::Subsequence(_))
        ));
        assert_eq!(rank("sertings", "app_settings"), Some(Rank::Typo(1)));
        assert_eq!(rank("setitngs", "user_settings"), Some(Rank::Typo(1)));
    }

    #[test]
    fn a_word_still_being_typed_tolerates_a_slip() {
        assert_eq!(rank("sertin", "app_settings"), Some(Rank::Typo(1)));
        assert_eq!(rank("setttings", "user_settings"), Some(Rank::Typo(1)));
    }

    #[test]
    fn unrelated_or_too_short_queries_do_not_match() {
        assert_eq!(rank("orders", "user_settings"), None);
        assert_eq!(rank("xq", "user_settings"), None);
        assert_eq!(rank("sxt", "user_settings"), None, "too short to guess");
        assert_eq!(rank("sett", "reset_tokens"), None, "not from a word start");
        assert_eq!(rank("zzzzzzzz", "id"), None);
    }

    #[test]
    fn better_tiers_sort_first() {
        let mut ranks = vec![
            Rank::Typo(1),
            Rank::Subsequence(-5),
            Rank::Substring,
            Rank::Subsequence(-20),
            Rank::Prefix,
            Rank::WordStart,
        ];
        ranks.sort();
        assert_eq!(
            ranks,
            vec![
                Rank::Prefix,
                Rank::WordStart,
                Rank::Substring,
                Rank::Subsequence(-20),
                Rank::Subsequence(-5),
                Rank::Typo(1),
            ]
        );
    }

    #[test]
    fn osa_counts_a_swap_as_one_edit() {
        let chars = |s: &str| s.chars().collect::<Vec<_>>();
        assert_eq!(osa_distance(&chars("ab"), &chars("ba")), 1);
        assert_eq!(osa_distance(&chars(""), &chars("abc")), 3);
        assert_eq!(osa_distance(&chars("kitten"), &chars("sitting")), 3);
    }
}
