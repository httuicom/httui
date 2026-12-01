use super::*;
use crate::input::apply::settings_keymaps_view::{Cell, DetailView, KeymapRow, RowView};
use crate::input::registry::{Category, Profile};
use ratatui::backend::TestBackend;
use ratatui::Terminal;
use std::path::PathBuf;

fn term(w: u16, h: u16) -> Terminal<TestBackend> {
    Terminal::new(TestBackend::new(w, h)).unwrap()
}

fn buffer_text(t: &Terminal<TestBackend>) -> String {
    let buf = t.backend().buffer();
    let mut out = String::new();
    for y in 0..buf.area.height {
        for x in 0..buf.area.width {
            out.push_str(buf.cell((x, y)).unwrap().symbol());
        }
        out.push('\n');
    }
    out
}

fn fresh_state() -> SettingsPageState {
    SettingsPageState::new(PathBuf::from("/tmp/cfg.toml"))
}

fn keymaps() -> KeymapsView {
    KeymapsView {
        rows: vec![
            RowView {
                row: KeymapRow::Header {
                    category: Category::Blocks,
                    collapsed: false,
                    count: 1,
                },
                label: "Blocks".into(),
                std: Cell::Unbound,
                vim: Cell::Unbound,
                changed: false,
            },
            RowView {
                row: KeymapRow::Entry(0),
                label: "Run block".into(),
                std: Cell::Keys(vec!["alt+r".into()]),
                vim: Cell::Keys(vec!["r".into(), "alt+r".into()]),
                changed: false,
            },
        ],
        cursor: 1,
        column: Profile::Standard,
        detail: DetailView {
            title: "Run block: Run the block under the cursor".into(),
            config: "config: keymap.run_block = \"alt+r\"".into(),
            status: "default · no conflicts".into(),
            status_error: false,
        },
        search: String::new(),
        searching: false,
        capturing: None,
    }
}

fn fake_editor() -> Vec<EditorRowView> {
    vec![
        EditorRowView {
            label: "Editor mode".into(),
            value: "Standard".into(),
            hint: "Arrows + Ctrl-Z/Y/C/V/S, no modes.".into(),
        },
        EditorRowView {
            label: "Mouse enabled".into(),
            value: "OFF".into(),
            hint: String::new(),
        },
    ]
}

fn fake_themes() -> Vec<ThemeRowView> {
    ["default-dark", "default-light", "terminal-native"]
        .iter()
        .enumerate()
        .map(|(i, n)| ThemeRowView {
            name: (*n).into(),
            is_active: i == 0,
        })
        .collect()
}

fn draw(state: &SettingsPageState, km: &KeymapsView, w: u16, h: u16) -> Terminal<TestBackend> {
    let mut t = term(w, h);
    t.draw(|f| {
        render(
            f,
            Rect::new(0, 0, w, h),
            state,
            km,
            &fake_themes(),
            &fake_editor(),
            "Alt-,",
        )
    })
    .unwrap();
    t
}

#[test]
fn renders_section_tabs_and_the_search_box() {
    let text = buffer_text(&draw(&fresh_state(), &keymaps(), 80, 16));
    for s in ["Settings · Alt-,", "Keymaps", "Theme", "Editor", "/ search"] {
        assert!(text.contains(s), "{s} in\n{text}");
    }
    let mut km = keymaps();
    km.search = "set".into();
    km.searching = true;
    let text = buffer_text(&draw(&fresh_state(), &km, 80, 16));
    assert!(text.contains("/ search: set_"), "{text}");
}

#[test]
fn renders_the_keymaps_table_and_its_footer() {
    let text = buffer_text(&draw(&fresh_state(), &keymaps(), 120, 16));
    for s in [
        "ACTION",
        "STANDARD",
        "VIM",
        "Run block",
        "alt+r",
        "r, alt+r",
        "Enter change",
        "a add",
    ] {
        assert!(text.contains(s), "{s} in\n{text}");
    }
}

#[test]
fn the_footer_follows_capture_and_search() {
    let mut km = keymaps();
    km.capturing = Some(Profile::Vim);
    let text = buffer_text(&draw(&fresh_state(), &km, 120, 16));
    assert!(text.contains("Enter finish"), "{text}");
    km.capturing = Some(Profile::Standard);
    let text = buffer_text(&draw(&fresh_state(), &km, 120, 16));
    assert!(text.contains("any chord bind"), "{text}");
    km.capturing = None;
    km.searching = true;
    let text = buffer_text(&draw(&fresh_state(), &km, 120, 16));
    assert!(text.contains("Esc clear"), "{text}");
}

#[test]
fn renders_footer_hints_and_last_error() {
    let mut state = fresh_state();
    state.section = SettingsSection::Theme;
    state.last_error = Some("disk full".into());
    let text = buffer_text(&draw(&state, &keymaps(), 120, 12));
    assert!(text.contains("Enter change"));
    assert!(text.contains("close"));
    assert!(text.contains("disk full"), "missing error: {text}");
}

#[test]
fn a_narrow_page_drops_trailing_footer_hints_whole() {
    let mut state = fresh_state();
    state.section = SettingsSection::Theme;
    let text = buffer_text(&draw(&state, &keymaps(), 50, 12));
    assert!(text.contains("- back"), "{text}");
    assert!(!text.contains("Esc"), "no partial hint: {text}");
}

#[test]
fn theme_section_lists_presets_with_active_marker() {
    let mut state = fresh_state();
    state.section = SettingsSection::Theme;
    let text = buffer_text(&draw(&state, &keymaps(), 100, 14));
    assert!(text.contains("default-dark"));
    assert!(text.contains("terminal-native"));
    assert!(text.contains("(active)"));
    assert!(text.contains("config.toml"));
}

#[test]
fn theme_section_highlights_cursor_row() {
    let mut state = fresh_state();
    state.section = SettingsSection::Theme;
    state.theme_cursor = 1;
    let t = draw(&state, &keymaps(), 100, 14);
    let buf = t.backend().buffer().clone();
    let row_of = |needle: &str| {
        (0..buf.area.height)
            .find(|&y| {
                (0..buf.area.width)
                    .map(|x| buf[(x, y)].symbol().to_string())
                    .collect::<String>()
                    .contains(needle)
            })
            .expect("row")
    };
    let row = row_of("default-light");
    let selected = crate::ui::modal_frame::selected_row();
    assert_eq!(buf[(2, row)].bg, selected.bg.unwrap());
    assert_eq!(buf[(buf.area.width - 3, row)].bg, selected.bg.unwrap());
    assert_ne!(buf[(2, row_of("default-dark"))].bg, selected.bg.unwrap());
}

#[test]
fn editor_section_lists_rows_with_current_values() {
    let mut state = fresh_state();
    state.section = SettingsSection::Editor;
    let text = buffer_text(&draw(&state, &keymaps(), 120, 14));
    for s in [
        "Editor mode",
        "Mouse enabled",
        "Standard",
        "OFF",
        "steps back",
    ] {
        assert!(text.contains(s), "{s}");
    }
}

#[test]
fn empty_rows_render_without_panicking() {
    let mut km = keymaps();
    km.rows.clear();
    let mut t = term(80, 12);
    t.draw(|f| {
        render(
            f,
            Rect::new(0, 0, 80, 12),
            &fresh_state(),
            &km,
            &[],
            &[],
            "",
        )
    })
    .unwrap();
    assert!(buffer_text(&t).contains("No action matches"));
    let text = buffer_text(&t);
    assert!(
        text.contains(" Settings ") && !text.contains("Settings ·"),
        "an unbound Settings key leaves the bare title: {text}"
    );
    for section in [SettingsSection::Theme, SettingsSection::Editor] {
        let mut state = fresh_state();
        state.section = section;
        t.draw(|f| render(f, Rect::new(0, 0, 80, 12), &state, &km, &[], &[], ""))
            .unwrap();
    }
}

#[test]
fn scroll_offset_clamps_when_cursor_near_end() {
    assert_eq!(scroll_offset(0, 5, 20), 0);
    assert_eq!(scroll_offset(19, 5, 20), 15);
    assert_eq!(scroll_offset(2, 10, 5), 0);
    assert_eq!(scroll_offset(10, 5, 20), 8);
}
