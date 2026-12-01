use super::*;
use crate::input::registry::index_of;

fn seq(s: &str) -> Seq {
    parse_seq(s).unwrap()
}

fn on(id: &str, keys: &str, profile: Profile) -> Vec<Conflict> {
    conflicts_for(
        &Keymap::defaults(),
        profile,
        index_of(id).unwrap(),
        &seq(keys),
    )
}

#[test]
fn the_same_chord_in_one_context_conflicts() {
    let c = on("open_help", "alt+t", Profile::Standard);
    assert_eq!(c.len(), 1);
    assert_eq!(
        c[0].other,
        Other::Entry(index_of("open_tab_picker").unwrap())
    );
    assert!(c[0].describe().starts_with("Tab picker (alt+t)"));
}

#[test]
fn a_prefix_of_another_sequence_conflicts_both_ways() {
    let c = on("open_help", "g", Profile::Vim);
    assert!(c
        .iter()
        .any(|c| c.other == Other::Entry(index_of("tab_next").unwrap())));
    let c = on("open_help", "g t x", Profile::Vim);
    assert!(c
        .iter()
        .any(|c| c.other == Other::Entry(index_of("tab_next").unwrap())));
}

#[test]
fn shadowing_a_builtin_is_a_conflict() {
    let c = on("open_help", "w", Profile::Vim);
    assert_eq!(c.len(), 1);
    assert!(matches!(c[0].other, Other::Builtin(_)));
    assert!(c[0].describe().contains("built-in Word motions"));
    assert!(on("open_help", "g g", Profile::Vim)
        .iter()
        .any(|c| matches!(c.other, Other::Builtin(_))));
}

#[test]
fn blocks_contexts_over_the_editor_are_not_conflicts() {
    assert!(on("blocks_next_region", "tab", Profile::Standard).is_empty());
    assert!(on("blocks_table_insert_row", "o", Profile::Vim).is_empty());
}

#[test]
fn global_command_keys_meet_tree_keys() {
    let c = on("open_help", "ctrl+enter", Profile::Vim);
    assert!(
        c.iter().any(|c| matches!(c.other, Other::Builtin(_))),
        "{c:?}"
    );
    assert!(on("block_settings", "ctrl+enter", Profile::Vim).is_empty());
}

#[test]
fn entries_sharing_an_action_never_conflict() {
    assert!(on("tab_next", "tab", Profile::Standard).is_empty());
}

#[test]
fn related_compares_the_shared_prefix() {
    assert!(related(&seq("g"), &seq("g s")));
    assert!(related(&seq("g s"), &seq("g s")));
    assert!(!related(&seq("g s"), &seq("g t")));
}

#[test]
fn a_hand_edited_conflict_warns_once_per_pair() {
    let mut cfg = crate::config::Config::default();
    cfg.keymap
        .set_bindings(Profile::Vim, "open_help", vec!["g b".into(), "w".into()]);
    let km = Keymap::from_config(&cfg);
    let mine: Vec<&String> = km.warnings.iter().filter(|w| w.contains("Help")).collect();
    assert_eq!(mine.len(), 2, "{:?}", km.warnings);
    assert!(mine[0].starts_with("keymap.vim: `g b` of Tab picker conflicts with Help"));
    assert!(mine[1].contains("of Help conflicts with built-in Word motions"));
    assert!(Keymap::from_config(&crate::config::Config::default())
        .warnings
        .is_empty());
}

#[test]
fn all_conflicts_lists_both_sides() {
    let mut cfg = crate::config::KeymapConfig::empty();
    cfg.set_bindings(Profile::Standard, "open_help", vec!["alt+t".into()]);
    let km = Keymap::resolve(&cfg);
    let found = all_conflicts(&km, Profile::Standard);
    let ids: Vec<&str> = found.iter().map(|(i, _, _)| entries()[*i].id).collect();
    assert!(
        ids.contains(&"open_help") && ids.contains(&"open_tab_picker"),
        "{ids:?}"
    );
}
