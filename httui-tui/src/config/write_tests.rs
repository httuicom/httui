use super::*;
use crate::input::registry::Profile;

const USER: &str = r#"# my httui config
theme = "tokyo-night" # dark at night

[editor]
# vim forever
mode = "vim"

[keymap]
# I like F5
run_block = "f5"
save = "ctrl+s"
"#;

fn user_cfg() -> Config {
    toml::from_str(USER).unwrap()
}

#[test]
fn comments_order_and_formatting_survive_a_change() {
    let mut cfg = user_cfg();
    cfg.keymap
        .set_bindings(Profile::Vim, "block_settings", vec!["g b".into()]);
    cfg.keymap.set("save", "f2".into());
    let out = render_merged(USER, &cfg).unwrap();
    assert!(
        out.starts_with("# my httui config\ntheme = \"tokyo-night\" # dark at night"),
        "{out}"
    );
    assert!(out.contains("# vim forever\nmode = \"vim\""), "{out}");
    assert!(out.contains("# I like F5\nrun_block = \"f5\""), "{out}");
    assert!(out.contains("save = \"f2\""), "{out}");
    assert!(out.contains("[keymap.vim]"), "{out}");
    assert!(out.contains("block_settings = \"g b\""), "{out}");
    let back: Config = toml::from_str(&out).unwrap();
    assert_eq!(
        back.keymap.bindings(Profile::Vim, "block_settings"),
        Some(vec!["g b".to_string()])
    );
    assert_eq!(back.theme, "tokyo-night");
}

#[test]
fn an_unchanged_config_rewrites_nothing_but_missing_keys() {
    let cfg = user_cfg();
    let once = render_merged(USER, &cfg).unwrap();
    let twice = render_merged(&once, &cfg).unwrap();
    assert_eq!(once, twice, "idempotent");
    assert!(
        once.contains("copy = \"ctrl+c\""),
        "backfilled key appended"
    );
}

#[test]
fn keys_the_config_dropped_are_removed() {
    let text = "[keymap]\nopen_block_settings = \"ctrl+,\"\n";
    let mut cfg: Config = toml::from_str(text).unwrap();
    crate::config::migrate_legacy_keymap(&mut cfg);
    let out = render_merged(text, &cfg).unwrap();
    assert!(!out.contains("open_block_settings"), "{out}");
    assert!(out.contains("open_settings = \"ctrl+,\""), "{out}");
}

#[test]
fn a_value_that_changed_type_is_replaced_whole() {
    let text =
        "[keymap]\nrun_block = \"alt+r\"\nsidebar_width = 3\n[ui]\nshow_line_numbers = true\n";
    let mut cfg: Config = toml::from_str(text).unwrap();
    cfg.keymap.set_bindings(
        Profile::Standard,
        "run_block",
        vec!["alt+r".into(), "f5".into()],
    );
    let out = render_merged(text, &cfg).unwrap();
    assert!(out.contains("run_block = [\"alt+r\", \"f5\"]"), "{out}");
    let back: Config = toml::from_str(&out).unwrap();
    assert_eq!(back.keymap.chord_for("run_block"), Some("alt+r"));
}

#[test]
fn an_unparseable_file_falls_back_to_the_canonical_rendering() {
    let cfg = Config::default();
    let out = render_merged("this is = = not toml", &cfg).unwrap();
    assert_eq!(out, render_config(&cfg).unwrap());
}

#[test]
fn an_inline_table_merges_like_a_table() {
    let text = "editor = { mode = \"vim\" }\n";
    let mut cfg: Config = toml::from_str(text).unwrap();
    cfg.editor.mode = crate::config::EditorMode::Standard;
    let out = render_merged(text, &cfg).unwrap();
    assert!(out.contains("mode = \"standard\""), "{out}");
}
