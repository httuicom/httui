use super::*;
use crate::config::KeymapConfig;
use ratatui::{backend::TestBackend, Terminal};

fn screen(state: &HelpState, keymap: &Keymap, profile: Profile, w: u16, h: u16) -> String {
    let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
    term.draw(|f| render(f, f.area(), state, keymap, profile, false, "g?"))
        .unwrap();
    let buf = term.backend().buffer().clone();
    (0..buf.area.height)
        .map(|y| {
            (0..buf.area.width)
                .map(|x| buf[(x, y)].symbol())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn keys_of(rows: &[HelpRow], label: &str) -> Option<String> {
    rows.iter().find_map(|r| match r {
        HelpRow::Binding { keys, label: l, .. } if *l == label => Some(keys.clone()),
        _ => None,
    })
}

#[test]
fn rows_show_the_active_profiles_bindings() {
    let km = Keymap::defaults();
    let vim = help_rows(&km, Profile::Vim, false);
    assert_eq!(keys_of(&vim, "Block settings").as_deref(), Some("gs"));
    assert_eq!(keys_of(&vim, "Run block").as_deref(), Some("Alt-R"));
    assert_eq!(
        keys_of(&vim, "Rerun last block").as_deref(),
        Some("gr / Alt-.")
    );
    assert!(keys_of(&vim, "Move up").is_none(), "standard-only entry");
    let std = help_rows(&km, Profile::Standard, false);
    assert_eq!(keys_of(&std, "Run block").as_deref(), Some("Alt-R"));
    let std_cmd = help_rows(&km, Profile::Standard, true);
    assert_eq!(
        keys_of(&std_cmd, "Run block").as_deref(),
        Some("Cmd-Enter / Alt-R"),
        "Cmd chords show once the terminal reports them"
    );
    assert!(
        keys_of(&std, "Block settings").is_none(),
        "unbound in standard"
    );
    assert_eq!(keys_of(&std, "Move up").as_deref(), Some("↑"));
}

#[test]
fn rows_reflect_remaps() {
    let mut cfg = KeymapConfig::empty();
    cfg.set_bindings(Profile::Vim, "block_settings", vec!["g b".into()]);
    cfg.set_bindings(Profile::Standard, "open_help", vec!["f1".into()]);
    let km = Keymap::resolve(&cfg);
    assert_eq!(
        keys_of(&help_rows(&km, Profile::Vim, false), "Block settings").as_deref(),
        Some("gb")
    );
    assert_eq!(
        keys_of(&help_rows(&km, Profile::Standard, false), "Help").as_deref(),
        Some("F1")
    );
}

#[test]
fn builtins_follow_their_category_and_headers_lead_each_group() {
    let km = Keymap::defaults();
    let rows = help_rows(&km, Profile::Vim, false);
    assert_eq!(rows.first(), Some(&HelpRow::Header("Blocks")));
    let grammar = rows
        .iter()
        .position(|r| *r == HelpRow::Header("Vim grammar"))
        .unwrap();
    assert!(matches!(
        &rows[grammar + 1],
        HelpRow::Binding { builtin: true, .. }
    ));
    assert_eq!(keys_of(&rows, "Count").as_deref(), Some("1…9"));
    assert!(!rows.contains(&HelpRow::Header("Vim grammar")) || rows.len() > 50);
    let std = help_rows(&km, Profile::Standard, false);
    assert!(!std.contains(&HelpRow::Header("Vim grammar")));
    assert_eq!(
        keys_of(&std, "Cancel running query").as_deref(),
        Some("Esc")
    );
    assert_eq!(
        keys_of(&rows, "Cancel running query").as_deref(),
        Some("Ctrl-C")
    );
}

#[test]
fn renders_the_title_headers_and_highlight() {
    let km = Keymap::defaults();
    let state = HelpState::new(help_rows(&km, Profile::Vim, false).len());
    let text = screen(&state, &km, Profile::Vim, 100, 40);
    assert!(text.contains("Keymap help · g?"), "{text}");
    assert!(text.contains("Blocks"));
    assert!(text.contains("Run block"));
    assert!(text.contains("j/k"));
    assert!(text.contains("Run the block under the cursor"), "{text}");
}

#[test]
fn the_highlight_scrolls_the_body() {
    let km = Keymap::defaults();
    let total = help_rows(&km, Profile::Vim, false).len();
    let mut state = HelpState::new(total);
    state.step(i64::MAX / 2);
    assert_eq!(state.cursor, total - 1);
    let text = screen(&state, &km, Profile::Vim, 100, 30);
    assert!(
        text.contains("Detail modal copy"),
        "last row visible:\n{text}"
    );
    state.step(i64::MIN / 2);
    assert_eq!(state.cursor, 0);
    let mut empty = HelpState::new(0);
    empty.step(5);
    assert_eq!(empty.cursor, 0);
}

#[test]
fn long_key_lists_are_cut_and_narrow_screens_still_render() {
    assert_eq!(fit("abcdef", 4), "abc…");
    assert_eq!(fit("abc", 4), "abc");
    let km = Keymap::defaults();
    let state = HelpState::new(10);
    let text = screen(&state, &km, Profile::Standard, 40, 12);
    assert!(text.contains("Keymap help"));
    let mut term = Terminal::new(TestBackend::new(60, 20)).unwrap();
    term.draw(|f| render(f, f.area(), &state, &km, Profile::Vim, false, ""))
        .unwrap();
}
