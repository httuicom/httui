//! Sessions written before the single tab bar, when each BLOCKS pane
//! kept its own strip of block tabs: every block tab survives, as a
//! tab of its own.

use super::schema::VaultSession;
use super::tests::{active_pane, app_with_blocks, reopen, TWO_BLOCKS};
use crate::app::AppView;

/// A session written while block tabs lived in a strip inside each
/// BLOCKS pane: a note tab, then a pane with three block tabs (the
/// second one shown) and a blank one, then another note tab.
const OLD_SESSION: &str = r#"
last_view = "blocks"
sidebar_open = true
active_tab = 1

[[tabs]]
[tabs.root]
kind = "leaf"
active_slot = 0
view = "doc"
[[tabs.root.slots]]
file = "note.md"

[[tabs]]
[tabs.root]
kind = "leaf"
active_slot = 1
view = "blocks"
[[tabs.root.slots]]
file = "api.md"
[tabs.root.slots.block]
file = "api.md"
alias = "ping"
line_start = 2
[[tabs.root.slots]]
file = "api.md"
region = 3
[tabs.root.slots.block]
file = "api.md"
alias = "save"
line_start = 6
[[tabs.root.slots]]
file = "api.md"
[tabs.root.slots.block]
file = "api.md"
alias = "third"
line_start = 10
[[tabs.root.slots]]

[[tabs]]
[tabs.root]
kind = "leaf"
active_slot = 0
view = "doc"
[[tabs.root.slots]]
file = "other.md"
"#;

#[tokio::test(flavor = "multi_thread")]
async fn an_old_session_opens_each_block_tab_of_a_pane_as_a_tab() {
    let body = format!("{TWO_BLOCKS}\n```http alias=third\nGET https://y.com\n```\n");
    let (app, _d, vault) = app_with_blocks(&body).await;
    std::fs::write(vault.path().join("note.md"), "# note\n").unwrap();
    std::fs::write(vault.path().join("other.md"), "# other\n").unwrap();
    let snap: VaultSession = toml::from_str(OLD_SESSION).unwrap();

    let (app2, _d2) = reopen(&app, &snap).await;
    let shown: Vec<(AppView, Option<String>, Option<usize>)> = app2
        .tabs
        .tabs
        .iter()
        .map(|t| {
            let p = t.active_leaf();
            (
                p.view,
                p.document_path.as_ref().map(|d| d.display().to_string()),
                p.block_selected.map(|b| b.block_idx),
            )
        })
        .collect();
    let api = Some("api.md".to_string());
    assert_eq!(
        shown,
        vec![
            (AppView::Doc, Some("note.md".into()), None),
            (AppView::Blocks, api.clone(), Some(1)),
            (AppView::Blocks, api.clone(), Some(0)),
            (AppView::Blocks, api, Some(2)),
            (AppView::Doc, Some("other.md".into()), None),
        ],
        "the shown slot keeps its place, the others follow it; the blank one is dropped"
    );
    assert_eq!(app2.tabs.active, 1, "the tab that was active");
    assert_eq!(active_pane(&app2).block_region, 3);
    assert!(app2.tabs.tabs.iter().all(|t| t.leaf_count() == 1));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_old_pane_whose_shown_slot_is_gone_keeps_its_other_block_tabs() {
    let (app, _d, _v) = app_with_blocks(TWO_BLOCKS).await;
    let old = r#"
last_view = "blocks"
active_tab = 0
[[tabs]]
[tabs.root]
kind = "leaf"
active_slot = 0
view = "blocks"
[[tabs.root.slots]]
file = "gone.md"
[[tabs.root.slots]]
file = "api.md"
[tabs.root.slots.block]
file = "api.md"
alias = "save"
line_start = 6
"#;
    let snap: VaultSession = toml::from_str(old).unwrap();
    let (app2, _d2) = reopen(&app, &snap).await;
    assert_eq!(app2.tabs.len(), 1);
    assert_eq!(app2.tabs.active, 0);
    assert_eq!(
        active_pane(&app2).block_selected.map(|b| b.block_idx),
        Some(1)
    );
}
