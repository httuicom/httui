//! Multi-statement DB results. A run of `a; b; c` stores one entry per
//! statement in `cached_result.results`; `BlockNode.result_idx` picks
//! the one every reader (table, summary, heights, row detail, export,
//! load-more) works on, in both DOC and BLOCKS view.

use serde_json::Value;

use super::block::BlockNode;

/// The `results` array of a cached DB response (empty otherwise).
pub fn results_of(value: &Value) -> &[Value] {
    value
        .get("results")
        .and_then(|v| v.as_array())
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

/// `idx` clamped into `results` — a re-run with fewer statements must
/// not leave the selection pointing past the end.
pub fn clamp_index(value: &Value, idx: usize) -> usize {
    idx.min(results_of(value).len().saturating_sub(1))
}

pub fn result_at(value: &Value, idx: usize) -> Option<&Value> {
    results_of(value).get(clamp_index(value, idx))
}

/// `"select"`, `"mutation"`, `"error"` — the `kind` tag of one result.
pub fn kind_of(result: &Value) -> &str {
    result.get("kind").and_then(|k| k.as_str()).unwrap_or("")
}

pub fn rows_of(result: &Value) -> &[Value] {
    result
        .get("rows")
        .and_then(|v| v.as_array())
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

impl BlockNode {
    pub fn result_count(&self) -> usize {
        self.cached_result
            .as_ref()
            .map(|v| results_of(v).len())
            .unwrap_or(0)
    }

    pub fn active_result_index(&self) -> usize {
        self.cached_result
            .as_ref()
            .map(|v| clamp_index(v, self.result_idx))
            .unwrap_or(0)
    }

    pub fn active_result(&self) -> Option<&Value> {
        result_at(self.cached_result.as_ref()?, self.result_idx)
    }

    /// Rows of the active result (empty for mutations / errors).
    pub fn active_rows(&self) -> &[Value] {
        self.active_result().map(rows_of).unwrap_or(&[])
    }

    /// Step the selection by `delta`, wrapping. `false` when there is
    /// nothing to switch between.
    pub fn cycle_result(&mut self, delta: isize) -> bool {
        let n = self.result_count();
        if n < 2 {
            return false;
        }
        let cur = self.active_result_index() as isize;
        self.result_idx = (cur + delta).rem_euclid(n as isize) as usize;
        true
    }
}

/// Rows a DB block's result panel takes for its active result set:
/// the tab bar + separator, the statement strip when there are
/// several, plus the body — a capped table, the error banner, or the
/// one-line mutation summary. Layout and renderer both read this so
/// switching statements reflows consistently.
pub fn panel_height(b: &BlockNode, max_visible_rows: usize) -> u16 {
    const ERROR_PANEL_ROWS: usize = 6;
    let Some(active) = b.active_result() else {
        return 0;
    };
    let body = match kind_of(active) {
        "error" => ERROR_PANEL_ROWS,
        "mutation" => 1,
        "select" => match rows_of(active).len() {
            0 => 1,
            n => 1 + n.min(max_visible_rows),
        },
        _ => return 0,
    };
    let chrome = 2 + usize::from(b.result_count() > 1);
    (body + chrome) as u16
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn block(result: Option<Value>) -> BlockNode {
        let doc = crate::buffer::Document::from_markdown(
            "```db-postgres alias=q connection=c\nSELECT 1\n```\n",
        )
        .unwrap();
        let mut b = doc
            .segments()
            .iter()
            .find_map(|s| match s {
                crate::buffer::Segment::Block(b) => Some(b.clone()),
                _ => None,
            })
            .unwrap();
        b.cached_result = result;
        b
    }

    fn three() -> Value {
        json!({"results": [
            {"kind": "select", "columns": [], "rows": [{"a": 1}, {"a": 2}], "has_more": false},
            {"kind": "mutation", "rows_affected": 3},
            {"kind": "error", "message": "boom"}
        ]})
    }

    #[test]
    fn active_result_follows_index_and_clamps() {
        let mut b = block(Some(three()));
        assert_eq!(b.result_count(), 3);
        assert_eq!(kind_of(b.active_result().unwrap()), "select");
        assert_eq!(b.active_rows().len(), 2);
        b.result_idx = 1;
        assert_eq!(kind_of(b.active_result().unwrap()), "mutation");
        assert!(b.active_rows().is_empty());
        b.result_idx = 99;
        assert_eq!(b.active_result_index(), 2);
        assert_eq!(kind_of(b.active_result().unwrap()), "error");
    }

    #[test]
    fn panel_height_follows_the_active_result() {
        let mut b = block(Some(three()));
        // select: header + 2 rows + tab bar/separator + statement strip.
        assert_eq!(panel_height(&b, 10), 3 + 3);
        b.result_idx = 1;
        assert_eq!(panel_height(&b, 10), 1 + 3, "mutation shows one line");
        b.result_idx = 2;
        assert_eq!(panel_height(&b, 10), 6 + 3);
        let single = block(Some(
            json!({"results": [{"kind": "mutation", "rows_affected": 1}]}),
        ));
        assert_eq!(panel_height(&single, 10), 1 + 2);
        assert_eq!(panel_height(&block(None), 10), 0);
    }

    #[test]
    fn cycle_wraps_both_ways_and_needs_two_results() {
        let mut b = block(Some(three()));
        assert!(b.cycle_result(-1));
        assert_eq!(b.active_result_index(), 2);
        assert!(b.cycle_result(1));
        assert_eq!(b.active_result_index(), 0);
        let mut single = block(Some(json!({"results": [{"kind": "select", "rows": []}]})));
        assert!(!single.cycle_result(1));
        let mut empty = block(None);
        assert!(!empty.cycle_result(1));
        assert_eq!(empty.active_result_index(), 0);
        assert!(empty.active_result().is_none());
    }
}
