//! The settings chord from a block: block settings first, then the app
//! Settings page.

#![cfg(test)]

use crate::input::action::Action;
use crate::modal::Modal;
use crate::vim::mode::Mode;
use crossterm::event::{KeyCode, KeyModifiers};

use super::settings_page::apply_settings_page;
use super::settings_page_tests::{app_fixture, key, page};

/// Alt+, on a block opens its settings; pressed again there it moves on
/// to the app Settings page, the way in from BLOCKS view.
async fn settings_chord_twice_from_a_block(mode: crate::config::EditorMode) {
    use crate::buffer::{Cursor, Document, Segment};
    use crate::pane::{Pane, TabState};
    let md = "```http alias=a\nGET /x\n```\n";
    let (mut app, _d, vault) = app_fixture(md).await;
    app.config.editor.mode = mode;
    let pane = Pane::new(
        Document::from_markdown(md).unwrap(),
        vault.path().join("note.md"),
    );
    app.tabs.tabs.clear();
    app.tabs.tabs.push(TabState::new(pane));
    app.tabs.active = 0;
    let idx = app
        .document()
        .unwrap()
        .segments()
        .iter()
        .position(|s| matches!(s, Segment::Block(_)))
        .unwrap();
    app.document_mut().unwrap().set_cursor(Cursor::InBlock {
        segment_idx: idx,
        offset: 0,
    });
    let alt_comma = key(KeyCode::Char(','), KeyModifiers::ALT);
    crate::input::route::route(&mut app, alt_comma);
    assert!(matches!(app.modal, Some(Modal::DbSettings(_))), "{mode:?}");
    crate::input::route::route(&mut app, alt_comma);
    assert!(page(&app).is_some(), "{mode:?}: app Settings");
    assert_eq!(app.vim.mode, Mode::Modal);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_settings_chord_reaches_app_settings_through_block_settings() {
    settings_chord_twice_from_a_block(crate::config::EditorMode::Standard).await;
    settings_chord_twice_from_a_block(crate::config::EditorMode::Vim).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn open_app_settings_works_without_block_settings_open() {
    let (mut app, _d, _v) = app_fixture("stub\n").await;
    apply_settings_page(&mut app, Action::OpenAppSettings);
    assert!(page(&app).is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn open_app_settings_reports_a_missing_config_path() {
    let (mut app, _d, _v) = app_fixture("stub\n").await;
    app.config_path = None;
    apply_settings_page(&mut app, Action::OpenAppSettings);
    assert!(app.modal.is_none());
    assert!(app.status_message.is_some());
}
