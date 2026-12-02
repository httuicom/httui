//! Every modal paints with the shared look on a real render: rounded
//! frame in the border color, accent title, panel background.

use httui_core::db::init_db;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::style::Modifier;
use ratatui::Terminal;
use tempfile::TempDir;

use crate::app::{
    App, DbRowDetailState, EnvFormState, SettingsPageState, TabPickerEntry, TabPickerState,
};
use crate::config::Config;
use crate::modal::Modal;
use crate::ui::palette;
use crate::vault::ResolvedVault;

const W: u16 = 140;
const H: u16 = 40;

async fn app() -> (App, TempDir, TempDir) {
    let data = TempDir::new().unwrap();
    let vault = TempDir::new().unwrap();
    std::fs::write(vault.path().join("n.md"), "# n\n\nprose\n").unwrap();
    let pool = init_db(data.path()).await.unwrap();
    let resolved = ResolvedVault {
        vault: vault.path().to_path_buf(),
    };
    let mut app = App::new(Config::default(), resolved, pool);
    app.open_document(std::path::PathBuf::from("n.md"), true)
        .unwrap();
    (app, data, vault)
}

fn draw(app: &mut App) -> Buffer {
    let mut t = Terminal::new(TestBackend::new(W, H)).unwrap();
    t.draw(|f| crate::ui::render(f, app)).unwrap();
    t.backend().buffer().clone()
}

/// `(x, y)` of the first cell of `needle` on screen.
pub(super) fn find(buf: &Buffer, needle: &str) -> (u16, u16) {
    let chars: Vec<char> = needle.chars().collect();
    for y in 0..H {
        let row: Vec<String> = (0..W).map(|x| buf[(x, y)].symbol().to_string()).collect();
        for x in 0..W as usize {
            if x + chars.len() <= row.len()
                && chars
                    .iter()
                    .enumerate()
                    .all(|(i, c)| row[x + i] == c.to_string())
            {
                return (x as u16, y);
            }
        }
    }
    panic!("{needle:?} not on screen");
}

fn assert_shared_frame(buf: &Buffer, title: &str) {
    let (x, y) = find(buf, title.trim());
    let t = &buf[(x, y)];
    assert_eq!(t.fg, palette::accent(), "{title}: accent title");
    assert!(t.modifier.contains(Modifier::BOLD), "{title}: bold title");
    let corner = (0..x)
        .rev()
        .find(|&cx| buf[(cx, y)].symbol() == "╭")
        .unwrap_or_else(|| panic!("{title}: rounded corner left of the title"));
    assert_eq!(
        buf[(corner, y)].fg,
        palette::border(),
        "{title}: border color"
    );
    assert_eq!(
        buf[(corner, y)].bg,
        palette::popup_bg(),
        "{title}: panel bg"
    );
    assert_eq!(t.bg, palette::popup_bg(), "{title}: title on the panel");
}

#[tokio::test(flavor = "multi_thread")]
async fn help_settings_picker_form_and_detail_share_the_frame() {
    let (mut app, data, _v) = app().await;
    let cases: Vec<(Modal, &str)> = vec![
        (Modal::Help(Default::default()), "Keymap help"),
        (
            Modal::Settings(SettingsPageState::new(data.path().join("c.toml"))),
            "Settings",
        ),
        (
            Modal::TabPicker(TabPickerState {
                entries: vec![TabPickerEntry {
                    idx: 0,
                    label: "n.md".into(),
                    mark: crate::app::TabMark::Clean,
                }],
                selected: 0,
            }),
            "Pick tab",
        ),
        (Modal::EnvForm(EnvFormState::default()), "New env"),
        (
            Modal::DbRowDetail(DbRowDetailState {
                segment_idx: 0,
                row: 0,
                title: " Row 1 ".into(),
                doc: crate::buffer::Document::from_markdown("id: 1\n").unwrap(),
                viewport_height: 5,
                viewport_top: 0,
            }),
            "Row 1",
        ),
    ];
    for (modal, title) in cases {
        app.modal = Some(modal);
        let buf = draw(&mut app);
        assert_shared_frame(&buf, title);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn lists_in_modals_select_with_the_sidebar_highlight() {
    let (mut app, data, _v) = app().await;
    let selected = crate::ui::modal_frame::selected_row();
    app.modal = Some(Modal::TabPicker(TabPickerState {
        entries: vec![
            TabPickerEntry {
                idx: 0,
                label: "alpha.md".into(),
                mark: crate::app::TabMark::Clean,
            },
            TabPickerEntry {
                idx: 1,
                label: "beta.md".into(),
                mark: crate::app::TabMark::Clean,
            },
        ],
        selected: 1,
    }));
    let buf = draw(&mut app);
    let (x, y) = find(&buf, "beta.md");
    assert_eq!(buf[(x, y)].bg, selected.bg.unwrap(), "picker row");
    let (x, y) = find(&buf, "alpha.md");
    assert_ne!(buf[(x, y)].bg, selected.bg.unwrap());

    let mut page = SettingsPageState::new(data.path().join("c.toml"));
    page.section = crate::app::SettingsSection::Editor;
    app.modal = Some(Modal::Settings(page));
    let buf = draw(&mut app);
    let (x, y) = find(&buf, "Editor mode");
    assert_eq!(buf[(x, y)].bg, selected.bg.unwrap(), "settings row");
    assert_eq!(buf[(x, y)].fg, selected.fg.unwrap());
}

#[tokio::test(flavor = "multi_thread")]
async fn footers_hint_keys_like_the_blocks_status_bar() {
    let (mut app, _d, _v) = app().await;
    app.modal = Some(Modal::Help(Default::default()));
    let buf = draw(&mut app);
    let (x, y) = find(&buf, "Esc/q close");
    assert_eq!(buf[(x, y)].fg, palette::secondary(), "key");
    assert_eq!(buf[(x + 6, y)].fg, palette::muted(), "label");
}
