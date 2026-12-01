use super::*;

#[test]
fn default_lists_every_binding_of_both_profiles() {
    let cfg = KeymapConfig::default();
    assert_eq!(cfg.chord_for("copy"), Some("ctrl+c"));
    assert_eq!(
        cfg.bindings(Profile::Vim, "run_block"),
        Some(vec!["r".to_string(), "alt+r".to_string()])
    );
    assert_eq!(
        cfg.bindings(Profile::Standard, "block_settings"),
        Some(vec![])
    );
    assert_eq!(cfg.bindings(Profile::Vim, "move_up"), None);
    assert_eq!(cfg.bindings(Profile::Vim, "toggle_editor_mode"), None);
}

#[test]
fn a_partial_file_is_backfilled_but_keeps_its_values() {
    let cfg: KeymapConfig =
        toml::from_str("save = \"f9\"\nlegacy_thing = \"f1\"\n[vim]\nblock_settings = \"g b\"\n")
            .unwrap();
    assert_eq!(cfg.chord_for("save"), Some("f9"));
    assert_eq!(cfg.chord_for("copy"), Some("ctrl+c"), "backfilled");
    assert_eq!(
        cfg.chord_for("legacy_thing"),
        Some("f1"),
        "unknown ids kept"
    );
    assert_eq!(
        cfg.bindings(Profile::Vim, "block_settings"),
        Some(vec!["g b".to_string()])
    );
    assert!(cfg.ids(Profile::Standard).any(|id| id == "legacy_thing"));
    assert!(cfg.invalid().is_empty());
}

#[test]
fn non_string_values_are_reported_not_fatal() {
    let cfg: KeymapConfig =
        toml::from_str("save = 3\ncopy = [1]\n[vim]\nrun_block = true\n").unwrap();
    assert_eq!(
        cfg.invalid(),
        &[
            "keymap.copy".to_string(),
            "keymap.save".to_string(),
            "keymap.vim.run_block".to_string()
        ]
    );
    assert_eq!(cfg.chord_for("save"), Some("ctrl+s"), "default instead");
}

#[test]
fn round_trips_strings_arrays_and_the_vim_table() {
    let mut cfg = KeymapConfig::default();
    cfg.set_bindings(
        Profile::Standard,
        "run_block",
        vec!["alt+r".into(), "f5".into()],
    );
    cfg.set_bindings(Profile::Vim, "block_settings", vec!["g b".into()]);
    cfg.set_bindings(Profile::Vim, "open_help", vec![]);
    let text = toml::to_string(&cfg).unwrap();
    assert!(text.contains("run_block = [\"alt+r\", \"f5\"]"), "{text}");
    assert!(text.contains("[vim]"), "{text}");
    assert!(text.contains("block_settings = \"g b\""), "{text}");
    assert!(text.contains("open_help = \"\""), "{text}");
    let back: KeymapConfig = toml::from_str(&text).unwrap();
    assert_eq!(back, cfg);
}

#[test]
fn serializes_in_registry_order_with_unknown_ids_last() {
    let mut cfg = KeymapConfig::default();
    cfg.set("aaa_unknown", "f1".into());
    let text = toml::to_string(&cfg).unwrap();
    let pos = |needle: &str| text.find(needle).unwrap_or_else(|| panic!("{needle}"));
    assert!(pos("run_block =") < pos("copy ="), "registry order");
    assert!(pos("copy =") < pos("aaa_unknown ="), "unknown last");
}

#[test]
fn set_remove_and_reset() {
    let mut cfg = KeymapConfig::default();
    cfg.set("copy", "ctrl+y".into());
    assert_eq!(cfg.chord_for("copy"), Some("ctrl+y"));
    cfg.remove("copy");
    assert_eq!(cfg.chord_for("copy"), None);
    cfg.reset(Profile::Vim, "run_block");
    assert_eq!(cfg.bindings(Profile::Vim, "run_block"), None);
    cfg.set_bindings(Profile::Standard, "paste", vec!["a".into(), "b".into()]);
    assert_eq!(cfg.chord_for("paste"), Some("a"));
}

#[test]
fn binding_lists_ignore_blank_entries() {
    assert!(Binding::One("  ".into()).list().is_empty());
    assert_eq!(
        Binding::Many(vec!["".into(), "x".into()]).list(),
        vec!["x".to_string()]
    );
    assert_eq!(Binding::from_list(vec![]), Binding::One(String::new()));
}
