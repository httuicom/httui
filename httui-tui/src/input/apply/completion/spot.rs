//! Where completion applies: the word being typed in a block body (DOC)
//! or in an open BLOCKS field, and whether its slot asks for completion
//! with nothing typed yet.

use crate::app::{App, AppView, EditField};
use crate::buffer::block::{raw_section_at, RawSection};
use crate::buffer::{Cursor, Segment};
use crate::pane::Pane;
use crate::sql_completion;

/// The word being completed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Spot {
    /// DOC segment holding the word; 0 in a BLOCKS field, whose popup
    /// anchors on the caret cell the field paints.
    pub segment_idx: usize,
    /// Line of the cursor in the block body, or in the field.
    pub line: usize,
    /// Column where the word starts.
    pub anchor: usize,
    pub prefix: String,
    /// The text before the word asks for completion with nothing typed
    /// yet: an open `{{`, a ref path's `.`, SQL's `table.`.
    pub triggered: bool,
    /// Connection a db block names, as written in its fence.
    pub connection: Option<String>,
}

pub(super) fn spot_at_cursor(app: &App) -> Option<Spot> {
    let pane = app.active_pane()?;
    match pane.view {
        AppView::Doc => doc_spot(pane),
        AppView::Blocks => field_spot(pane),
    }
}

fn doc_spot(pane: &Pane) -> Option<Spot> {
    let doc = pane.document.as_ref()?;
    let Cursor::InBlock {
        segment_idx,
        offset,
    } = doc.cursor()
    else {
        return None;
    };
    let Some(Segment::Block(block)) = doc.segments().get(segment_idx) else {
        return None;
    };
    let sql = block.is_db();
    if !(sql || block.is_http() || block.is_shell()) {
        return None;
    }
    let RawSection::Body { line, col } = raw_section_at(&block.raw, offset) else {
        return None;
    };
    let head: String = block.raw.line(line + 1).chars().take(col).collect();
    let connection = sql.then(|| connection_of(&block.params)).flatten();
    word(&head, sql).map(|w| w.at(segment_idx, line, connection))
}

fn field_spot(pane: &Pane) -> Option<Spot> {
    let edit = pane.block_edit.as_ref()?;
    let sql = matches!(edit.field, EditField::DbQuery);
    let (line, col) = edit.cursor_row_col();
    let text = edit.current_text();
    let head: String = text
        .split('\n')
        .nth(line)
        .unwrap_or("")
        .chars()
        .take(col)
        .collect();
    let connection = pane
        .block_draft
        .as_ref()
        .filter(|_| sql)
        .and_then(|d| connection_of(&d.block.params));
    word(&head, sql).map(|w| w.at(0, line, connection))
}

/// The word ending `head` (the line up to the cursor).
struct Word {
    anchor: usize,
    prefix: String,
    triggered: bool,
}

impl Word {
    fn at(self, segment_idx: usize, line: usize, connection: Option<String>) -> Spot {
        Spot {
            segment_idx,
            line,
            anchor: self.anchor,
            prefix: self.prefix,
            triggered: self.triggered,
            connection,
        }
    }
}

/// A `{{ref}}` being typed anywhere; otherwise, in SQL, the identifier
/// at the cursor (possibly empty).
fn word(head: &str, sql: bool) -> Option<Word> {
    let col = head.chars().count();
    if let Some(r) = sql_completion::detect_ref_context(head, 0, col) {
        return Some(Word {
            anchor: r.anchor_offset,
            prefix: r.prefix,
            triggered: true,
        });
    }
    if !sql {
        return None;
    }
    let (anchor, prefix) =
        sql_completion::prefix_at_cursor(head, 0, col).unwrap_or((col, String::new()));
    Some(Word {
        anchor,
        triggered: prefix.is_empty() && head.ends_with('.'),
        prefix,
    })
}

fn connection_of(params: &serde_json::Value) -> Option<String> {
    params
        .get("connection")
        .or_else(|| params.get("connection_id"))
        .and_then(|v| v.as_str())
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refs_complete_everywhere_and_identifiers_only_in_sql() {
        let r = word("echo {{re", false).unwrap();
        assert_eq!((r.anchor, r.prefix.as_str(), r.triggered), (7, "re", true));
        assert!(word("echo plain", false).is_none());
        let sql = word("SELECT u.", true).unwrap();
        assert_eq!(
            (sql.anchor, sql.prefix.as_str(), sql.triggered),
            (9, "", true)
        );
        let typed = word("SELECT na", true).unwrap();
        assert_eq!((typed.anchor, typed.prefix.as_str()), (7, "na"));
        assert!(!typed.triggered);
    }

    #[test]
    fn the_connection_comes_from_either_key() {
        let canonical = serde_json::json!({"connection": "main"});
        let legacy = serde_json::json!({"connection_id": "old"});
        assert_eq!(connection_of(&canonical).as_deref(), Some("main"));
        assert_eq!(connection_of(&legacy).as_deref(), Some("old"));
        assert_eq!(connection_of(&serde_json::json!({})), None);
    }
}
