use super::*;
use crate::config::Config;
use crate::input::registry::{find, index_of};
use crate::vault::ResolvedVault;
use httui_core::db::init_db;
use tempfile::TempDir;

async fn app() -> (App, TempDir, TempDir) {
    let data = TempDir::new().unwrap();
    let vault = TempDir::new().unwrap();
    let pool = init_db(data.path()).await.unwrap();
    let resolved = ResolvedVault {
        vault: vault.path().to_path_buf(),
    };
    (App::new(Config::default(), resolved, pool), data, vault)
}

fn idx(id: &str) -> usize {
    index_of(id).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn rows_group_every_entry_and_builtin_under_its_category() {
    let (app, _d, _v) = app().await;
    let page = KeymapPageState::new(Profile::Vim);
    let rows = keymap_rows(&app, &page);
    let entries_shown = rows
        .iter()
        .filter(|r| matches!(r, KeymapRow::Entry(_)))
        .count();
    assert_eq!(entries_shown, entries().len(), "nothing hidden");
    let builtins_shown = rows
        .iter()
        .filter(|r| matches!(r, KeymapRow::Builtin(_)))
        .count();
    assert_eq!(builtins_shown, builtins().len());
    assert!(matches!(
        rows[0],
        KeymapRow::Header {
            category: Category::Blocks,
            collapsed: false,
            ..
        }
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn folding_hides_a_group_except_while_searching() {
    let (app, _d, _v) = app().await;
    let mut page = KeymapPageState::new(Profile::Vim);
    page.collapsed.push(Category::Blocks);
    let rows = keymap_rows(&app, &page);
    assert!(matches!(rows[0], KeymapRow::Header { collapsed: true, count, .. } if count > 5));
    assert!(matches!(rows[1], KeymapRow::Header { .. }));
    page.search = "run block".into();
    let rows = keymap_rows(&app, &page);
    assert!(rows.contains(&KeymapRow::Entry(idx("run_block"))));
}

#[tokio::test(flavor = "multi_thread")]
async fn cells_mark_unbound_missing_and_changed() {
    let (mut app, _d, _v) = app().await;
    let v = row_view(&app, KeymapRow::Entry(idx("run_block")));
    assert_eq!(v.std, Cell::Keys(vec!["cmd+enter".into(), "alt+r".into()]));
    assert_eq!(
        v.vim,
        Cell::Keys(vec!["r".into(), "cmd+enter".into(), "alt+r".into()])
    );
    assert!(!v.changed);
    let v = row_view(&app, KeymapRow::Entry(idx("block_settings")));
    assert_eq!(v.std, Cell::Unbound);
    let v = row_view(&app, KeymapRow::Entry(idx("move_up")));
    assert_eq!(v.vim, Cell::NotAvailable);
    app.config.keymap.set("copy", "ctrl+k".into());
    app.keymap = crate::input::registry::keymap::Keymap::from_config(&app.config);
    assert!(row_view(&app, KeymapRow::Entry(idx("copy"))).changed);
    let b = builtins()
        .iter()
        .position(|b| b.label == "Word motions")
        .unwrap();
    let v = row_view(&app, KeymapRow::Builtin(b));
    assert_eq!(v.std, Cell::NotAvailable);
    assert_eq!(v.vim, Cell::Keys(vec!["w".into(), "b".into(), "e".into()]));
}

#[tokio::test(flavor = "multi_thread")]
async fn config_lines_name_the_exact_key() {
    let (mut app, _d, _v) = app().await;
    assert_eq!(
        config_line(&app, idx("block_settings"), Profile::Vim),
        "config: keymap.vim.block_settings = \"g s\""
    );
    assert_eq!(
        config_line(&app, idx("run_block"), Profile::Vim),
        "config: keymap.vim.run_block = [\"r\", \"cmd+enter\", \"alt+r\"]"
    );
    assert_eq!(
        config_line(&app, idx("block_settings"), Profile::Standard),
        "config: keymap.block_settings = \"\""
    );
    assert_eq!(
        config_line(&app, idx("move_up"), Profile::Vim),
        "not a Vim command"
    );
    app.config.editor.toggle_mode_key = "f12".into();
    assert_eq!(
        config_line(&app, idx("toggle_editor_mode"), Profile::Vim),
        "config: editor.toggle_mode_key = \"f12\""
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn detail_reports_changes_conflicts_and_context() {
    let (mut app, _d, _v) = app().await;
    let mut page = KeymapPageState::new(Profile::Vim);
    let d = detail(&app, &page, Some(KeymapRow::Entry(idx("block_settings"))));
    assert!(d.title.starts_with("Block settings: "));
    assert_eq!(d.status, "default · no conflicts · in: editor");
    assert!(!d.status_error);
    app.config
        .keymap
        .set_bindings(Profile::Vim, "block_settings", vec!["g b".into()]);
    app.keymap = crate::input::registry::keymap::Keymap::from_config(&app.config);
    let d = detail(&app, &page, Some(KeymapRow::Entry(idx("block_settings"))));
    assert!(d
        .status
        .starts_with("● changed (default: g s) · conflicts with Tab picker"));
    assert!(d.status_error);
    page.column = Profile::Standard;
    let d = detail(&app, &page, Some(KeymapRow::Entry(idx("move_up"))));
    assert!(d.status.contains("changed") || d.status.starts_with("default"));
    page.column = Profile::Vim;
    let d = detail(&app, &page, Some(KeymapRow::Entry(idx("move_up"))));
    assert_eq!(d.status, "Not available in Vim");
    let d = detail(&app, &page, None);
    assert!(d.title.contains("No action"));
    let d = detail(
        &app,
        &page,
        Some(KeymapRow::Header {
            category: Category::Git,
            collapsed: false,
            count: 3,
        }),
    );
    assert_eq!(d.title, "Git — 3 rows");
    page.notice = Some(crate::app::Notice::error("nope"));
    let d = detail(&app, &page, Some(KeymapRow::Entry(idx("run_block"))));
    assert_eq!((d.status.as_str(), d.status_error), ("nope", true));
    page.capture = Some(crate::app::CaptureState {
        entry: idx("run_block"),
        profile: Profile::Standard,
        mode: crate::app::CaptureMode::Add,
        keys: Vec::new(),
    });
    let d = detail(&app, &page, Some(KeymapRow::Entry(idx("run_block"))));
    assert!(d.status.contains("Press the new chord"));
    assert!(find("run_block").is_some());
}

#[test]
fn toml_values_render_like_config_toml() {
    assert_eq!(toml_value(&[]), "\"\"");
    assert_eq!(toml_value(&["g s".into()]), "\"g s\"");
    assert_eq!(
        toml_value(&["r".into(), "alt+r".into()]),
        "[\"r\", \"alt+r\"]"
    );
    assert_eq!(display_list(&[]), "unbound");
    assert_eq!(
        default_bindings(idx("run_block"), Profile::Vim),
        vec!["r", "cmd+enter", "alt+r"]
    );
}
