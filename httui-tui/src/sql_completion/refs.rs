/// The word being typed inside an open `{{...}}` ref: what
/// `detect_ref_context` finds when the cursor sits between an opener
/// and the matching `}}`. Completion then offers refs only (refs and
/// SQL keywords don't mix). A segment is what follows the opener or
/// the last `.` of the path — or `/`, in a note path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefDetect {
    /// Where the *prefix* word starts in the body (column on the
    /// current line). Used by the popup's accept handler to know
    /// how many characters to backspace before splicing the chosen
    /// label.
    pub anchor_offset: usize,
    /// What the user has typed since the last `{{`, `.` or note-path
    /// `/` — the item the popup will filter on. Empty when the cursor
    /// sits right after one of them.
    pub prefix: String,
}

/// Detect whether the cursor sits inside an open `{{...}}` ref. Only
/// walks the current line — refs spanning multiple lines are
/// rare in practice and would complicate detection a lot. Returns
/// `None` when there's no open `{{` to the left, or when there's
/// already a `}}` between the opener and the cursor (the ref is
/// closed; we're back in plain SQL).
pub fn detect_ref_context(body: &str, line: usize, cursor_offset: usize) -> Option<RefDetect> {
    let line_text = body.lines().nth(line)?;
    let chars: Vec<char> = line_text.chars().collect();
    let take = cursor_offset.min(chars.len());
    let head: String = chars[..take].iter().collect();

    // Find the *last* `{{` to the left, then make sure no `}}`
    // appears between it and the cursor. If a `}}` is present, the
    // ref is closed and we're back in plain SQL.
    let last_open = head.rfind("{{")?;
    let after_open = &head[last_open + 2..];
    if after_open.contains("}}") {
        return None;
    }

    let prefix = ref_segment(after_open).to_string();

    let anchor_offset = cursor_offset.saturating_sub(prefix.chars().count());
    Some(RefDetect {
        anchor_offset,
        prefix,
    })
}

/// The segment of a ref body being typed. A path step follows a `.`;
/// in a note path (`{{notes/api/auth.md/login.…}}`) a `/` starts a step
/// too, and the dots of a file name don't.
fn ref_segment(body: &str) -> &str {
    if let Some(at) = body.rfind(".md/") {
        return ref_segment(&body[at + 4..]);
    }
    let cut = if body.contains('/') { '/' } else { '.' };
    body.rfind(cut).map_or(body, |at| &body[at + 1..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_path_completes_by_its_own_steps() {
        let prefix = |head: &str| {
            let col = head.chars().count();
            let got = detect_ref_context(head, 0, col).unwrap();
            assert_eq!(got.anchor_offset, col - got.prefix.chars().count());
            got.prefix
        };
        assert_eq!(prefix("GET {{notes/ap"), "ap");
        assert_eq!(prefix("GET {{notes/api/auth.m"), "auth.m");
        assert_eq!(prefix("GET {{notes/api/auth.md/"), "");
        assert_eq!(prefix("GET {{notes/api/auth.md/lo"), "lo");
        assert_eq!(prefix("GET {{notes/api/auth.md/login."), "");
        assert_eq!(prefix("GET {{notes/api/auth.md/login.response.bo"), "bo");
        assert_eq!(prefix("GET {{auth.md/login.st"), "st");
        assert_eq!(prefix("GET {{req.response.md"), "md");
    }

    #[test]
    fn detect_ref_context_returns_none_when_no_open_brace() {
        // Plain SQL with no `{{` to the left of the cursor.
        assert!(detect_ref_context("SELECT * FROM users", 0, 19).is_none());
    }

    #[test]
    fn detect_ref_context_picks_up_empty_open() {
        // `{{|` — cursor right after the opener. Prefix is empty,
        // path is None, anchor sits at the cursor.
        let got = detect_ref_context("SELECT * WHERE x = {{", 0, 21).unwrap();
        assert_eq!(got.prefix, "");
        assert_eq!(got.anchor_offset, 21);
    }

    #[test]
    fn detect_ref_context_returns_prefix_for_first_segment() {
        // `{{q1|` — typing the alias. Prefix is what's typed since
        // the opener; no `.` yet so path is None.
        let got = detect_ref_context("SELECT {{q1", 0, 11).unwrap();
        assert_eq!(got.prefix, "q1");
        assert_eq!(got.anchor_offset, 9); // start of `q1`
    }

    #[test]
    fn detect_ref_context_splits_path_after_dot() {
        // `{{q1.r|` — the path holds the alias, prefix is the new
        // segment ("r"). Lets the engine pivot from "list aliases"
        // to "list keys of q1's cached result".
        let got = detect_ref_context("SELECT {{q1.r", 0, 13).unwrap();
        assert_eq!(got.prefix, "r");
        assert_eq!(got.anchor_offset, 12); // start of `r`
    }

    #[test]
    fn detect_ref_context_supports_multi_segment_path() {
        // `{{q1.response.|` — two-segment path, empty current
        // prefix. Engine walks into `cached_result.response.*`.
        let got = detect_ref_context("SELECT {{q1.response.", 0, 21).unwrap();
        assert_eq!(got.prefix, "");
        assert_eq!(got.anchor_offset, 21);
    }

    #[test]
    fn detect_ref_context_returns_none_when_brace_already_closed() {
        // `{{q1}} AND id = 5|` — cursor is past a closed ref.
        assert!(
            detect_ref_context("WHERE x = {{q1}} AND id = 5", 0, 27).is_none(),
            "closed ref should not trigger"
        );
    }
}
