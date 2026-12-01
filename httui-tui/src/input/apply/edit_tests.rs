use super::*;
use crate::input::vim_flow_support_tests::vim;

#[tokio::test(flavor = "multi_thread")]
async fn backspace_before_any_overwrite_only_moves_left() {
    let mut v = vim(&["abc"], 1, 2).await;
    v.keys("R<BS>");
    assert_eq!(v.pos(), (1, 1));
    v.keys("x<Esc>");
    assert_eq!(v.lines(), ["axc"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_edit_records_nothing_and_leaves_visual() {
    let mut v = vim(&["ab"], 1, 0).await;
    v.keys("J");
    assert!(v.app.vim.last_change.is_none());
    v.keys("vJ");
    assert_eq!(v.app.vim.mode, Mode::Normal);
    v.keys("r");
    v.keys("<Esc>");
    assert!(!v.app.vim.edit.pending_replace);
}

#[tokio::test(flavor = "multi_thread")]
async fn visual_replace_is_not_repeated() {
    let mut v = vim(&["abcd"], 1, 0).await;
    v.keys("vlrx");
    assert_eq!(v.lines(), ["xxcd"]);
    assert!(v.app.vim.last_change.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn edits_record_for_repeat() {
    let mut v = vim(&["ab cd"], 1, 0).await;
    v.keys("g~iw");
    let want = ChangeRecord::Edit(
        EditCmd::Transform(
            Transform::ToggleCase,
            EditTarget::TextObject(crate::input::types::TextObject::Word { around: false }),
        ),
        1,
    );
    assert_eq!(v.app.vim.last_change, Some(want));
    v.keys("Vj>");
    assert!(matches!(
        v.app.vim.last_change,
        Some(ChangeRecord::Edit(
            EditCmd::Transform(_, EditTarget::Region(_)),
            1
        ))
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn replay_visual_without_a_region_in_reach_is_a_noop() {
    let mut v = vim(&["ab"], 1, 0).await;
    let region = Region {
        lines: 1,
        cols: 1,
        linewise: false,
    };
    v.app
        .document_mut()
        .unwrap()
        .set_cursor(Cursor::InBlockResult {
            segment_idx: 0,
            row: 0,
        });
    replay_visual(&mut v.app, Operator::Delete, region);
    assert_eq!(v.app.vim.mode, Mode::Normal);
}
