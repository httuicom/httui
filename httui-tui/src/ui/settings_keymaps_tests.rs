//! Keymaps section rendered from a real App at 80 and 120 columns.

use super::*;
use crate::app::{App, KeymapPageState};
use crate::config::Config;
use crate::input::apply::settings_keymaps_view::keymaps_view;
use crate::vault::ResolvedVault;
use httui_core::db::init_db;
use ratatui::{backend::TestBackend, Terminal};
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

fn screen(view: &KeymapsView, w: u16, h: u16) -> Vec<String> {
    let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
    t.draw(|f| render(f, f.area(), view)).unwrap();
    let buf = t.backend().buffer().clone();
    (0..buf.area.height)
        .map(|y| {
            (0..buf.area.width)
                .map(|x| buf[(x, y)].symbol())
                .collect::<String>()
        })
        .collect()
}

fn line_with<'a>(lines: &'a [String], needle: &str) -> &'a str {
    lines
        .iter()
        .find(|l| l.contains(needle))
        .unwrap_or_else(|| panic!("{needle} not in\n{}", lines.join("\n")))
}

#[tokio::test(flavor = "multi_thread")]
async fn renders_grouped_rows_with_both_columns_at_120() {
    let (app, _d, _v) = app().await;
    let mut page = KeymapPageState::new(Profile::Vim);
    page.cursor = 4;
    let view = keymaps_view(&app, &page);
    let lines = screen(&view, 120, 24);
    assert!(line_with(&lines, "ACTION").contains("STANDARD"));
    assert!(
        line_with(&lines, "▾ Blocks").starts_with("  ▾ Blocks")
            || line_with(&lines, "▾ Blocks").contains("▾ Blocks")
    );
    let run = line_with(&lines, "Run block");
    assert!(run.contains("alt+r") && run.contains("r +1"), "{run}");
    let settings = line_with(&lines, "Block settings");
    assert!(
        settings.contains("g s") && settings.contains("—"),
        "{settings}"
    );
    assert!(lines.iter().any(|l| l.starts_with("▸ ")), "cursor marker");
    let text = lines.join("\n");
    assert!(
        text.contains("config: keymap.vim."),
        "detail config line:\n{text}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn at_80_columns_labels_are_cut_and_keys_kept() {
    let (app, _d, _v) = app().await;
    let mut page = KeymapPageState::new(Profile::Standard);
    page.search = "other view".into();
    let view = keymaps_view(&app, &page);
    let lines = screen(&view, 80, 20);
    assert!(lines.iter().all(|l| l.chars().count() == 80));
    let split = line_with(&lines, "alt+v");
    assert!(split.contains("g O"), "{split}");
    let narrow = screen(&view, 40, 20);
    let cut = line_with(&narrow, "alt+v");
    assert!(
        cut.contains('…') && cut.contains("g O"),
        "label cut, keys kept: {cut}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn read_only_changed_capture_and_empty_states() {
    let (mut app, _d, _v) = app().await;
    app.config
        .keymap
        .set_bindings(Profile::Vim, "block_settings", vec!["g b".into()]);
    app.keymap = crate::input::registry::keymap::Keymap::from_config(&app.config);
    let mut page = KeymapPageState::new(Profile::Vim);
    page.search = "block settings".into();
    page.cursor = 1;
    let view = keymaps_view(&app, &page);
    let lines = screen(&view, 100, 16);
    assert!(
        line_with(&lines, "Block settings").contains('●'),
        "changed mark"
    );
    let text = lines.join("\n");
    assert!(text.contains("changed (default: g s)"), "{text}");

    page.capture = Some(crate::app::CaptureState {
        entry: crate::input::registry::index_of("block_settings").unwrap(),
        profile: Profile::Vim,
        mode: crate::app::CaptureMode::Replace,
        keys: vec![crate::input::registry::seq::parse_key("g").unwrap()],
    });
    let text = screen(&keymaps_view(&app, &page), 100, 16).join("\n");
    assert!(
        text.contains("Enter to finish") && text.contains(": g_"),
        "{text}"
    );

    page.capture = None;
    page.search = "word motions".into();
    let text = screen(&keymaps_view(&app, &page), 100, 16).join("\n");
    assert!(text.contains("read-only"), "{text}");

    page.search = "zzzz no match".into();
    let view = keymaps_view(&app, &page);
    assert!(screen(&view, 100, 16)
        .join("\n")
        .contains("No action matches"));
    assert_eq!(search_spans(&view).len(), 2);
    let tiny = screen(&view, 30, 5);
    assert_eq!(tiny.len(), 5);
}

#[test]
fn cells_and_widths() {
    assert_eq!(cell_text(&Cell::Keys("a".into(), 0)), "a");
    assert_eq!(cell_text(&Cell::Keys("a".into(), 2)), "a +2");
    assert_eq!(cell_text(&Cell::Unbound), "—");
    assert_eq!(cell_text(&Cell::NotAvailable), "n/a");
    assert_eq!(fit("abcdef", 4), "abc…");
    assert_eq!(fit("ab", 4), "ab  ");
    assert_eq!(key_width(&[]), KEY_MIN);
    assert!(label_width(20, 16) >= LABEL_MIN);
}
