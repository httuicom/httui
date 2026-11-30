use super::restore::{block_matches, clamp_cursor, sanitize_focus};
use super::schema::{CursorKind, CursorSnapshot, PaneSnapshot, VaultSession};
use super::*;
use crate::app::{App, AppView, BlockIndex, BlockMeta, BlockRef, BlocksWorkspace};
use crate::buffer::{Cursor, Document};
use crate::config::Config;
use crate::pane::{Pane, PaneNode, SplitDir, TabState};
use crate::pane_tabs::BlockTab;
use crate::vault::ResolvedVault;
use httui_core::db::init_db;
use httui_core::vault_config::BlockKey;
use tempfile::TempDir;

const LOGIN: &str = "# api\n\n```http alias=login\nGET https://x.com\n```\n";

async fn app_in(vault: &std::path::Path) -> (App, TempDir) {
    let data = TempDir::new().unwrap();
    let pool = init_db(data.path()).await.unwrap();
    let resolved = ResolvedVault {
        vault: vault.to_path_buf(),
    };
    (App::new(Config::default(), resolved, pool), data)
}

async fn app_with_blocks(body: &str) -> (App, TempDir, TempDir) {
    let vault = TempDir::new().unwrap();
    std::fs::write(vault.path().join("api.md"), body).unwrap();
    let (app, data) = app_in(vault.path()).await;
    (app, data, vault)
}

/// Fresh App over the same vault with `snap` restored.
async fn reopen(app: &App, snap: &VaultSession) -> (App, TempDir) {
    let (mut app2, data) = app_in(&app.vault_path).await;
    restore(&mut app2, snap);
    (app2, data)
}

fn enter_blocks(app: &mut App) {
    app.set_view(AppView::Blocks);
    app.blocks_workspace = Some(BlocksWorkspace::new(BlockIndex::build(&app.vault_path)));
}

fn active_pane(app: &App) -> &Pane {
    app.tabs.tabs[app.tabs.active].active_leaf()
}

fn active_pane_mut(app: &mut App) -> &mut Pane {
    let i = app.tabs.active;
    app.tabs.tabs[i].active_leaf_mut()
}

fn open_pane(app: &App, rel: &str) -> Pane {
    let text = std::fs::read_to_string(app.vault_path.join(rel)).unwrap();
    Pane::new(Document::from_markdown(&text).unwrap(), rel.into())
}

fn first_leaf(snap: &VaultSession) -> &super::schema::LeafSnapshot {
    match &snap.tabs[0].root {
        PaneSnapshot::Leaf(l) => l,
        PaneSnapshot::Split(_) => panic!("expected leaf"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn capture_records_doc_view_with_open_document() {
    let (app, _d, _v) = app_with_blocks(LOGIN).await;
    let snap = capture(&app);
    assert_eq!(snap.last_view, "doc");
    assert!(snap.blocks.is_none());
    assert_eq!(snap.tabs.len(), 1);
    let leaf = first_leaf(&snap);
    assert_eq!(leaf.slots.len(), 1);
    assert_eq!(leaf.slots[0].file.as_deref(), Some("api.md"));
    assert!(leaf.slots[0].cursor.is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn doc_view_round_trips_tabs_splits_cursor_and_scroll() {
    let (mut app, _d, vault) = app_with_blocks(LOGIN).await;
    std::fs::write(vault.path().join("notes.md"), "line one\nline two\n").unwrap();
    // Tab 0: api.md split with notes.md; tab 1: notes.md alone.
    let notes = open_pane(&app, "notes.md");
    app.tabs.tabs[0].split(SplitDir::Vertical, notes);
    {
        let pane = active_pane_mut(&mut app);
        pane.document.as_mut().unwrap().set_cursor(Cursor::InProse {
            segment_idx: 0,
            offset: 7,
        });
        pane.viewport_top = 3;
    }
    app.tabs
        .tabs
        .push(TabState::new(open_pane(&app, "notes.md")));
    app.tabs.active = 1;

    let snap = capture(&app);
    let (app2, _d2) = reopen(&app, &snap).await;

    assert!(matches!(app2.view(), AppView::Doc));
    assert_eq!(app2.tabs.tabs.len(), 2);
    assert_eq!(app2.tabs.active, 1);
    let tab0 = &app2.tabs.tabs[0];
    assert_eq!(tab0.leaf_count(), 2);
    assert_eq!(tab0.focused, vec![1], "focus stays on the new split");
    let focused = tab0.active_leaf();
    assert_eq!(
        focused.document_path.as_deref(),
        Some(std::path::Path::new("notes.md"))
    );
    assert_eq!(
        focused.document.as_ref().unwrap().cursor(),
        Cursor::InProse {
            segment_idx: 0,
            offset: 7
        }
    );
    assert_eq!(focused.viewport_top, 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn restore_drops_tabs_whose_files_vanished() {
    let (mut app, _d, vault) = app_with_blocks(LOGIN).await;
    std::fs::write(vault.path().join("gone.md"), "bye\n").unwrap();
    app.tabs
        .tabs
        .push(TabState::new(open_pane(&app, "gone.md")));
    app.tabs.active = 1;
    let snap = capture(&app);
    std::fs::remove_file(vault.path().join("gone.md")).unwrap();

    let (app2, _d2) = reopen(&app, &snap).await;
    assert_eq!(app2.tabs.tabs.len(), 1);
    assert_eq!(app2.tabs.active, 0, "active index clamped");
}

#[tokio::test(flavor = "multi_thread")]
async fn restore_keeps_initial_document_when_nothing_survives() {
    let (mut app, _d, vault) = app_with_blocks(LOGIN).await;
    std::fs::write(vault.path().join("gone.md"), "bye\n").unwrap();
    app.tabs.tabs = vec![TabState::new(open_pane(&app, "gone.md"))];
    let snap = capture(&app);
    std::fs::remove_file(vault.path().join("gone.md")).unwrap();

    let (app2, _d2) = reopen(&app, &snap).await;
    assert_eq!(app2.tabs.tabs.len(), 1);
    assert!(active_pane(&app2).document.is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn blocks_view_round_trips_selection_region_and_sidebar() {
    let (mut app, _d, _v) = app_with_blocks(LOGIN).await;
    enter_blocks(&mut app);
    app.tree.visible = true;
    if let Some(ws) = app.blocks_workspace.as_mut() {
        // Single-file vaults auto-expand: row 1 is the first block.
        ws.cursor = 1;
    }
    {
        let pane = active_pane_mut(&mut app);
        pane.block_selected = Some(BlockRef {
            file_idx: 0,
            block_idx: 0,
        });
        pane.block_region = 2;
    }
    let snap = capture(&app);
    assert_eq!(snap.last_view, "blocks");
    let sidebar = snap.blocks.as_ref().expect("blocks sidebar");
    assert_eq!(sidebar.expanded_files, vec!["api.md".to_string()]);
    let sel = first_leaf(&snap).slots[0].block.as_ref().unwrap();
    assert_eq!(sel.key.alias.as_deref(), Some("login"));

    let (app2, _d2) = reopen(&app, &snap).await;
    assert!(matches!(app2.view(), AppView::Blocks));
    assert!(app2.tree.block_index.is_some());
    assert!(app2.tree.visible);
    // Focus lands on the pane — Ctrl+W h/j/k/l need a non-Tree mode.
    assert!(!matches!(app2.vim.mode, crate::vim::mode::Mode::Tree));
    let ws = app2.blocks_workspace.as_ref().unwrap();
    assert!(ws.expanded.contains(&0));
    assert_eq!(ws.cursor, 1);
    assert_eq!(ws.selected.map(|b| b.block_idx), Some(0));
    let pane = active_pane(&app2);
    assert_eq!(pane.block_region, 2);
    assert_eq!(pane.block_req_tab, 1, "Body region implies Body card tab");
    assert_eq!(pane.block_selected.map(|b| b.block_idx), Some(0));
}

#[tokio::test(flavor = "multi_thread")]
async fn blocks_selection_survives_a_session_that_ended_in_doc_view() {
    let (mut app, _d, _v) = app_with_blocks(LOGIN).await;
    enter_blocks(&mut app);
    active_pane_mut(&mut app).block_selected = Some(BlockRef {
        file_idx: 0,
        block_idx: 0,
    });
    app.set_view(AppView::Doc);
    let snap = capture(&app);

    let (app2, _d2) = reopen(&app, &snap).await;
    assert!(matches!(app2.view(), AppView::Doc));
    assert!(app2.blocks_workspace.is_some());
    assert!(app2.tree.block_index.is_none(), "DOC tree lists files only");
    assert_eq!(
        active_pane(&app2).block_selected.map(|b| b.block_idx),
        Some(0)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn sidebar_tree_expansion_round_trips() {
    let (mut app, _d, _v) = app_with_blocks(LOGIN).await;
    std::fs::create_dir_all(app.vault_path.join("sub")).unwrap();
    std::fs::write(
        app.vault_path.join("sub/inner.md"),
        "```http alias=ping\nGET https://y.com\n```\n",
    )
    .unwrap();
    enter_blocks(&mut app);
    app.tree.block_index = Some(BlockIndex::build(&app.vault_path));
    app.tree.visible = true;
    app.tree.expanded.insert("sub".to_string());
    app.tree.expanded.insert("sub/inner.md".to_string());
    let snap = capture(&app);
    assert_eq!(snap.tree_expanded, vec!["sub", "sub/inner.md"]);

    let (app2, _d2) = reopen(&app, &snap).await;
    assert!(app2.tree.expanded.contains("sub"));
    assert!(app2.tree.expanded.contains("sub/inner.md"));
    let names: Vec<&str> = app2.tree.entries.iter().map(|e| e.name.as_str()).collect();
    assert!(names.contains(&"inner.md"), "rows: {names:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn multi_tab_strip_round_trips() {
    let body = "# api\n\n\
        ```http alias=ping\nGET https://x.com\n```\n\n\
        ```http alias=save\nPOST https://x.com\n```\n";
    let (mut app, _d, _v) = app_with_blocks(body).await;
    enter_blocks(&mut app);
    {
        let pane = active_pane_mut(&mut app);
        pane.block_selected = Some(BlockRef {
            file_idx: 0,
            block_idx: 0,
        });
        pane.push_block_tab(BlockTab {
            block_selected: Some(BlockRef {
                file_idx: 0,
                block_idx: 1,
            }),
            block_region: 3,
            ..BlockTab::empty()
        });
    }
    let snap = capture(&app);

    let (app2, _d2) = reopen(&app, &snap).await;
    let pane = active_pane(&app2);
    assert_eq!(pane.tab_count(), 2);
    assert_eq!(pane.block_tab_active, 1);
    assert_eq!(pane.block_selected.map(|b| b.block_idx), Some(1));
    assert_eq!(pane.block_region, 3);
    let inactive = pane.inactive_tab(0).expect("inactive slot 0");
    assert_eq!(inactive.block_selected.map(|b| b.block_idx), Some(0));
    assert!(
        inactive.document.is_some(),
        "inactive slot reopens its document"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn restore_drops_selection_when_block_alias_missing() {
    let (mut app, _d, _v) = app_with_blocks(LOGIN).await;
    enter_blocks(&mut app);
    active_pane_mut(&mut app).block_selected = Some(BlockRef {
        file_idx: 0,
        block_idx: 0,
    });
    let mut snap = capture(&app);
    if let PaneSnapshot::Leaf(leaf) = &mut snap.tabs[0].root {
        let key = &mut leaf.slots[0].block.as_mut().unwrap().key;
        key.alias = Some("missing-alias".into());
        key.line_start = 9999;
    }

    let (app2, _d2) = reopen(&app, &snap).await;
    assert!(active_pane(&app2).block_selected.is_none());
    assert!(matches!(app2.view(), AppView::Blocks));
}

#[tokio::test(flavor = "multi_thread")]
async fn save_and_load_round_trip_through_the_session_file() {
    let (mut app, _d, vault) = app_with_blocks(LOGIN).await;
    let v = vault.path().to_path_buf();
    save(&mut app, &v);
    assert!(app
        .user_config_path
        .with_file_name("tui-session.toml")
        .exists());
    assert_eq!(load(&app), Some(capture(&app)));
}

#[tokio::test(flavor = "multi_thread")]
async fn save_after_closing_every_tab_keeps_the_last_layout() {
    let (mut app, _d, vault) = app_with_blocks(LOGIN).await;
    let before = capture(&app);
    // `:q` on the last tab: remember, then the bar empties.
    app.close_tab(true).unwrap();
    assert!(app.tabs.is_empty());
    let v = vault.path().to_path_buf();
    save(&mut app, &v);
    assert_eq!(load(&app), Some(before));
}

#[tokio::test(flavor = "multi_thread")]
async fn save_with_empty_tabs_and_no_memory_writes_nothing() {
    let (mut app, _d, vault) = app_with_blocks(LOGIN).await;
    app.tabs.tabs.clear();
    let v = vault.path().to_path_buf();
    save(&mut app, &v);
    assert!(load(&app).is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn on_tick_writes_periodically_and_only_on_change() {
    let (mut app, _d, _v) = app_with_blocks(LOGIN).await;
    let path = app.user_config_path.with_file_name("tui-session.toml");
    for _ in 0..SAVE_EVERY_TICKS - 1 {
        on_tick(&mut app);
    }
    assert!(!path.exists(), "no write before the interval");
    on_tick(&mut app);
    assert!(path.exists());

    // Unchanged state → the next interval doesn't rewrite.
    std::fs::remove_file(&path).unwrap();
    for _ in 0..SAVE_EVERY_TICKS {
        on_tick(&mut app);
    }
    assert!(!path.exists());

    // Layout change → written again.
    app.tree.visible = !app.tree.visible;
    for _ in 0..SAVE_EVERY_TICKS {
        on_tick(&mut app);
    }
    assert!(path.exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn on_tick_skips_an_empty_tab_bar() {
    let (mut app, _d, _v) = app_with_blocks(LOGIN).await;
    app.tabs.tabs.clear();
    for _ in 0..SAVE_EVERY_TICKS {
        on_tick(&mut app);
    }
    assert!(!app
        .user_config_path
        .with_file_name("tui-session.toml")
        .exists());
}

#[test]
fn clamp_cursor_validates_segment_kind_and_bounds() {
    let doc = Document::from_markdown(LOGIN).unwrap();
    let prose = |segment, pos| CursorSnapshot {
        kind: CursorKind::Prose,
        segment,
        pos,
    };
    assert_eq!(
        clamp_cursor(&doc, prose(0, 999)),
        Some(Cursor::InProse {
            segment_idx: 0,
            offset: "# api\n".chars().count()
        }),
        "offset clamped to the segment end"
    );
    assert_eq!(
        clamp_cursor(&doc, prose(1, 0)),
        None,
        "segment 1 is a block"
    );
    assert_eq!(clamp_cursor(&doc, prose(42, 0)), None, "segment gone");
    let result = CursorSnapshot {
        kind: CursorKind::Result,
        segment: 1,
        pos: 5,
    };
    assert_eq!(
        clamp_cursor(&doc, result),
        Some(Cursor::InBlock {
            segment_idx: 1,
            offset: 0
        })
    );
    let block = CursorSnapshot {
        kind: CursorKind::Block,
        segment: 1,
        pos: 3,
    };
    assert_eq!(
        clamp_cursor(&doc, block),
        Some(Cursor::InBlock {
            segment_idx: 1,
            offset: 3
        })
    );
}

#[test]
fn sanitize_focus_collapses_to_leftmost_when_stale() {
    let root = PaneNode::Split {
        direction: SplitDir::Vertical,
        ratio: 0.5,
        first: Box::new(PaneNode::Leaf(Pane::empty())),
        second: Box::new(PaneNode::Leaf(Pane::empty())),
    };
    assert_eq!(sanitize_focus(&root, &[0, 1, 1]), vec![0]);
    assert_eq!(sanitize_focus(&root, &[1]), vec![1]);
}

#[test]
fn block_matches_prefers_alias_then_line_start() {
    let aliased = BlockMeta {
        alias: Some("login".into()),
        block_type: "http".into(),
        line_start: 5,
        method: None,
    };
    let key = |alias: Option<&str>, line_start| BlockKey {
        alias: alias.map(Into::into),
        line_start,
    };
    assert!(block_matches(&aliased, &key(Some("login"), 999)));
    // A renamed block is gone, not a line-number coincidence.
    assert!(!block_matches(&aliased, &key(Some("other"), 5)));
    let bare = BlockMeta {
        alias: None,
        block_type: "http".into(),
        line_start: 7,
        method: None,
    };
    assert!(block_matches(&bare, &key(None, 7)));
    assert!(!block_matches(&bare, &key(None, 8)));
}

#[test]
fn session_file_toml_round_trips_nested_splits() {
    use super::schema::{LeafSnapshot, SessionFile, SlotSnapshot, SplitSnapshot, TabSnapshot};
    let leaf = |file: &str| {
        Box::new(PaneSnapshot::Leaf(LeafSnapshot {
            slots: vec![SlotSnapshot {
                file: Some(file.into()),
                cursor: Some(CursorSnapshot {
                    kind: CursorKind::Block,
                    segment: 1,
                    pos: 4,
                }),
                ..SlotSnapshot::default()
            }],
            active_slot: 0,
            view: Some("blocks".into()),
        }))
    };
    let mut file = SessionFile::default();
    file.vaults.insert(
        "/v".into(),
        VaultSession {
            last_view: "doc".into(),
            tabs: vec![TabSnapshot {
                root: PaneSnapshot::Split(SplitSnapshot {
                    direction: "horizontal".into(),
                    ratio: 0.25,
                    first: leaf("a.md"),
                    second: leaf("b.md"),
                }),
                focused: vec![1],
            }],
            ..VaultSession::default()
        },
    );
    let text = toml::to_string(&file).unwrap();
    let back: SessionFile = toml::from_str(&text).unwrap();
    assert_eq!(back, file);
}
