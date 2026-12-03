use super::*;
use crate::app::{BlockMeta, FileBlocks};
use crate::buffer::Document;
use crate::pane::Pane;
use ratatui::{backend::TestBackend, Terminal};
use std::path::PathBuf;

fn index() -> BlockIndex {
    let meta = |ty: &str, alias: &str, method: Option<&str>| BlockMeta {
        alias: Some(alias.to_string()),
        block_type: ty.to_string(),
        line_start: 0,
        method: method.map(str::to_string),
    };
    BlockIndex {
        files: vec![FileBlocks {
            path: PathBuf::from("api.md"),
            display: "api.md".into(),
            blocks: vec![
                meta("db-pg", "db1", None),
                meta("http", "req2", Some("POST")),
                meta("shell", "cmd1", None),
                meta("http", "", None),
            ],
        }],
    }
}

fn note(name: &str, dirty: bool) -> TabState {
    let mut doc = Document::from_markdown("body\n").unwrap();
    if dirty {
        doc.mark_dirty();
    }
    TabState::new(Pane::new(doc, PathBuf::from(name)))
}

fn block_tab(block_idx: Option<usize>, draft: bool) -> TabState {
    let mut tb = TabBar::default();
    tb.open_block_tab(block_idx.map(|block_idx| BlockRef {
        file_idx: 0,
        block_idx,
    }));
    let mut tab = tb.tabs.pop().unwrap();
    if draft {
        tab.active_leaf_mut().block_draft = Some(Box::new(crate::app::BlockDraft {
            file_path: PathBuf::from("api.md"),
            block_line_start: 0,
            block: httui_core::blocks::parse_blocks("```http alias=a\nGET https://x\n```\n")
                .remove(0),
        }));
    }
    tab
}

fn paint(tabs: &TabBar, index: Option<&BlockIndex>) -> String {
    let mut term = Terminal::new(TestBackend::new(100, 1)).unwrap();
    term.draw(|f| render(f, Rect::new(0, 0, 100, 1), tabs, index))
        .unwrap();
    let buf = term.backend().buffer().clone();
    (0..100).map(|x| buf[(x, 0)].symbol()).collect()
}

#[test]
fn blocks_tabs_read_kind_and_alias_and_notes_their_file_name() {
    let idx = index();
    let short = |tab: &TabState| title(tab, Some(&idx), false).name;
    assert_eq!(short(&note("sub/asdf.md", false)), "asdf.md");
    assert_eq!(short(&block_tab(Some(0), false)), "SQL db1");
    assert_eq!(short(&block_tab(Some(1), false)), "POST req2");
    assert_eq!(short(&block_tab(Some(2), false)), "SH cmd1");
    assert_eq!(short(&block_tab(Some(3), false)), "GET untitled");
    assert_eq!(short(&block_tab(None, false)), "untitled", "empty BLOCKS");
    assert_eq!(short(&block_tab(Some(9), false)), "untitled", "stale ref");
    assert_eq!(
        title(&block_tab(Some(1), false), None, false).name,
        "untitled",
        "no index yet"
    );
    assert_eq!(
        title(&TabState::new(Pane::empty()), None, false).name,
        "(no name)"
    );
}

#[test]
fn the_long_form_names_the_note_too() {
    let idx = index();
    assert_eq!(
        title(&note("sub/asdf.md", false), Some(&idx), true).name,
        "sub/asdf.md"
    );
    assert_eq!(
        title(&block_tab(Some(1), false), Some(&idx), true).name,
        "POST req2 · api.md"
    );
}

#[test]
fn marks_follow_the_note_or_the_draft() {
    let idx = index();
    let mark = |tab: &TabState| title(tab, Some(&idx), false).mark;
    assert_eq!(mark(&note("a.md", false)), TabMark::Clean);
    assert_eq!(mark(&note("a.md", true)), TabMark::Dirty);
    assert_eq!(mark(&block_tab(Some(1), false)), TabMark::Clean);
    assert_eq!(mark(&block_tab(Some(1), true)), TabMark::Draft);
}

#[test]
fn one_bar_lists_notes_and_blocks_in_order() {
    let idx = index();
    let tabs = TabBar {
        tabs: vec![
            note("asdf.md", false),
            note("teste.md", true),
            block_tab(Some(0), false),
            block_tab(Some(1), true),
            note("tono.md", false),
        ],
        active: 3,
    };
    let row = paint(&tabs, Some(&idx));
    let cells: Vec<&str> = row.split('│').map(str::trim).collect();
    assert_eq!(
        &cells[..5],
        [
            "1 asdf.md",
            "2 teste.md*",
            "3 SQL db1",
            "4 POST req2 •",
            "5 tono.md"
        ],
        "{row}"
    );
}
