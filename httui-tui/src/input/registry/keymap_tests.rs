use super::*;
use crate::config::Config;
use crossterm::event::{KeyCode, KeyModifiers};

fn cfg(toml_text: &str) -> KeymapConfig {
    toml::from_str(toml_text).unwrap()
}

fn ev(code: KeyCode, mods: KeyModifiers) -> KeyEvent {
    KeyEvent::new(code, mods)
}

fn ch(c: char) -> KeyEvent {
    ev(KeyCode::Char(c), KeyModifiers::NONE)
}

fn alt(c: char) -> KeyEvent {
    ev(KeyCode::Char(c), KeyModifiers::ALT)
}

fn sit(layers: &[Layer], typing: bool, global_only: bool) -> Situation {
    Situation {
        layers: layers.to_vec(),
        blocks_layers: 0,
        typing,
        global_only,
        insert: false,
    }
}

const EDITOR: Layer = Layer::Ctx(Ctx::EDITOR);

fn exact(km: &Keymap, p: Profile, s: &Situation, keys: &[KeyEvent]) -> Option<Action> {
    match km.lookup(p, s, keys) {
        Some((_, Hit::Exact(a))) => Some(a),
        _ => None,
    }
}

#[test]
fn defaults_resolve_every_entry_of_each_profile() {
    let km = Keymap::defaults();
    assert!(km.warnings.is_empty(), "{:?}", km.warnings);
    assert_eq!(km.seqs(Profile::Vim, "run_block").len(), 2);
    assert_eq!(km.seqs(Profile::Standard, "run_block").len(), 2);
    assert!(km.seqs(Profile::Vim, "move_up").is_empty());
    assert!(km.seqs(Profile::Standard, "block_settings").is_empty());
    assert!(km.seqs(Profile::Vim, "nope").is_empty());
}

#[test]
fn a_partial_legacy_keymap_overrides_only_its_keys() {
    let km = Keymap::resolve(&cfg("save = \"f9\"\n"));
    let s = sit(&[EDITOR], true, false);
    let p = Profile::Standard;
    assert_eq!(
        exact(&km, p, &s, &[ev(KeyCode::F(9), KeyModifiers::NONE)]),
        Some(Action::WriteFile)
    );
    assert_eq!(
        exact(&km, p, &s, &[ev(KeyCode::Char('s'), KeyModifiers::CONTROL)]),
        None
    );
    assert_eq!(
        exact(&km, p, &s, &[ev(KeyCode::Char('c'), KeyModifiers::CONTROL)]),
        Some(Action::Copy)
    );
}

#[test]
fn values_may_be_a_string_or_an_array_and_vim_takes_sequences() {
    let km = Keymap::resolve(&cfg(
        "run_block = [\"alt+r\", \"f5\"]\n[vim]\nblock_settings = \"g b\"\nshow_ref_preview = [\"g k\"]\n",
    ));
    assert!(km.warnings.is_empty(), "{:?}", km.warnings);
    let s = sit(&[EDITOR], true, false);
    assert_eq!(
        exact(
            &km,
            Profile::Standard,
            &s,
            &[ev(KeyCode::F(5), KeyModifiers::NONE)]
        ),
        Some(Action::RunBlock)
    );
    assert_eq!(
        exact(&km, Profile::Standard, &s, &[alt('r')]),
        Some(Action::RunBlock)
    );
    let normal = sit(&[EDITOR], false, false);
    let v = Profile::Vim;
    assert_eq!(
        km.lookup(v, &normal, &[ch('g')]).map(|h| h.1),
        Some(Hit::Prefix)
    );
    assert_eq!(
        exact(&km, v, &normal, &[ch('g'), ch('b')]),
        Some(Action::OpenDbSettingsModal)
    );
    assert_eq!(exact(&km, v, &normal, &[ch('g'), ch('s')]), None);
    assert_eq!(exact(&km, v, &normal, &[ch('K')]), None);
    assert_eq!(
        exact(&km, v, &normal, &[ch('g'), ch('k')]),
        Some(Action::ShowRefPreview)
    );
}

#[test]
fn an_empty_value_unbinds() {
    let km = Keymap::resolve(&cfg("copy = \"\"\n[vim]\nrun_block = []\n"));
    assert!(km.seqs(Profile::Standard, "copy").is_empty());
    assert!(km.seqs(Profile::Vim, "run_block").is_empty());
    assert!(km.warnings.is_empty());
}

#[test]
fn bad_values_warn_and_fall_back_to_the_default() {
    let km = Keymap::resolve(&cfg(
        "copy = \"not a chord\"\nnope = \"f2\"\nsave = 3\n[vim]\nmove_up = \"k\"\nrun_block = [\"r\", \"ctrl+\"]\n",
    ));
    let joined = km.warnings.join("\n");
    assert!(joined.contains("keymap.copy = \"not a chord\""), "{joined}");
    assert!(joined.contains("keymap.nope: unknown action"), "{joined}");
    assert!(joined.contains("keymap.save: expected"), "{joined}");
    assert!(
        joined.contains("keymap.vim.move_up: unknown action"),
        "{joined}"
    );
    assert!(
        joined.contains("keymap.vim.run_block = \"ctrl+\""),
        "{joined}"
    );
    let s = sit(&[EDITOR], true, false);
    assert_eq!(
        exact(
            &km,
            Profile::Standard,
            &s,
            &[ev(KeyCode::Char('c'), KeyModifiers::CONTROL)]
        ),
        Some(Action::Copy)
    );
    assert_eq!(km.seqs(Profile::Vim, "run_block").len(), 2, "default kept");
}

#[test]
fn warnings_summarize_into_one_status_line() {
    assert_eq!(Keymap::defaults().warning_summary(), None);
    let one = Keymap::resolve(&cfg("nope = \"f2\"\n"));
    assert_eq!(
        one.warning_summary().as_deref(),
        Some("config: keymap.nope: unknown action")
    );
    let two = Keymap::resolve(&cfg("nope = \"f2\"\nzzz = \"f3\"\n"));
    assert!(two.warning_summary().unwrap().ends_with("(+1 more)"));
}

#[test]
fn typing_situations_only_take_command_keys() {
    let km = Keymap::defaults();
    let typing = sit(&[EDITOR], true, true);
    assert_eq!(exact(&km, Profile::Vim, &typing, &[ch('r')]), None);
    assert_eq!(
        exact(&km, Profile::Vim, &typing, &[alt('r')]),
        Some(Action::RunBlock)
    );
    let normal = sit(&[EDITOR], false, false);
    assert_eq!(
        exact(&km, Profile::Vim, &normal, &[ch('r')]),
        None,
        "r is vim's replace"
    );
    assert_eq!(
        exact(&km, Profile::Vim, &normal, &[alt('r')]),
        Some(Action::RunBlock)
    );
}

#[test]
fn outside_normal_mode_only_global_entries_fire() {
    let km = Keymap::defaults();
    let insert = sit(&[EDITOR], true, true);
    let ctrl_x = ev(KeyCode::Char('x'), KeyModifiers::CONTROL);
    assert_eq!(exact(&km, Profile::Vim, &insert, &[ctrl_x]), None);
    assert_eq!(
        exact(&km, Profile::Vim, &insert, &[alt('x')]),
        Some(Action::ExplainBlock)
    );
    let curl = ev(KeyCode::Char('C'), KeyModifiers::CONTROL);
    assert_eq!(exact(&km, Profile::Vim, &insert, &[curl]), None);
    let normal = sit(&[EDITOR], false, false);
    assert_eq!(
        exact(&km, Profile::Vim, &normal, &[curl]),
        Some(Action::CopyAsCurl)
    );
}

#[test]
fn completion_fires_only_in_insert_mode() {
    let km = Keymap::defaults();
    let ctrl_space = ev(KeyCode::Char(' '), KeyModifiers::CONTROL);
    let mut s = sit(&[EDITOR], true, true);
    assert_eq!(exact(&km, Profile::Vim, &s, &[ctrl_space]), None);
    s.insert = true;
    assert_eq!(
        exact(&km, Profile::Vim, &s, &[ctrl_space]),
        Some(Action::TriggerCompletion)
    );
}

#[test]
fn blocks_layers_win_over_the_editor() {
    let km = Keymap::defaults();
    let nav = sit(&[Layer::Ctx(Ctx::NAV), EDITOR], false, false);
    let tab = ev(KeyCode::Tab, KeyModifiers::NONE);
    assert_eq!(
        km.lookup(Profile::Standard, &nav, &[tab]),
        Some((0, Hit::Exact(Action::BlocksPaneNextRegion)))
    );
    let doc = sit(&[EDITOR], true, false);
    assert_eq!(
        exact(&km, Profile::Standard, &doc, &[tab]),
        Some(Action::TabNext)
    );
    let table = sit(
        &[Layer::Ctx(Ctx::TABLE), Layer::Ctx(Ctx::NAV), EDITOR],
        false,
        false,
    );
    assert_eq!(
        exact(&km, Profile::Vim, &table, &[ch('o')]),
        Some(Action::BlocksTableInsertRow)
    );
    assert_eq!(
        exact(&km, Profile::Vim, &nav, &[ch('o')]),
        Some(Action::BlocksRegionEnterEditInsert)
    );
    assert_eq!(
        km.lookup(Profile::Vim, &nav, &[ch('g')]),
        Some((1, Hit::Prefix))
    );
}

#[test]
fn the_tree_takes_its_own_keys_and_global_command_keys() {
    let km = Keymap::defaults();
    let tree = sit(&[Layer::Ctx(Ctx::TREE), Layer::TreeGlobal], false, false);
    let ctrl_w = ev(KeyCode::Char('w'), KeyModifiers::CONTROL);
    assert_eq!(
        km.lookup(Profile::Vim, &tree, &[ctrl_w]),
        Some((0, Hit::Prefix))
    );
    assert_eq!(
        exact(&km, Profile::Vim, &tree, &[ctrl_w, ch('l')]),
        Some(Action::Window(crate::input::types::WindowCmd::FocusRight))
    );
    assert_eq!(
        exact(&km, Profile::Vim, &tree, &[alt('t')]),
        Some(Action::OpenTabPicker)
    );
    assert_eq!(exact(&km, Profile::Vim, &tree, &[ch('r')]), None);
}

#[test]
fn is_bound_checks_single_key_bindings() {
    let km = Keymap::defaults();
    assert!(km.is_bound(Profile::Vim, "open_settings", alt(',')));
    assert!(!km.is_bound(Profile::Vim, "open_settings", ch(',')));
    assert!(!km.is_bound(Profile::Vim, "block_settings", ch('g')));
}

#[test]
fn from_config_adds_the_profile_toggle() {
    let mut c = Config::default();
    assert!(Keymap::from_config(&c)
        .seqs(Profile::Vim, "toggle_editor_mode")
        .is_empty());
    c.editor.toggle_mode_key = "f12".into();
    let km = Keymap::from_config(&c);
    for p in Profile::BOTH {
        assert_eq!(km.seqs(p, "toggle_editor_mode").len(), 1);
    }
}
