use super::*;

fn ev(code: KeyCode, mods: KeyModifiers) -> KeyEvent {
    KeyEvent::new(code, mods)
}

fn ch(c: char) -> KeyEvent {
    ev(KeyCode::Char(c), KeyModifiers::NONE)
}

fn key(s: &str) -> Key {
    parse_key(s).unwrap_or_else(|| panic!("{s} does not parse"))
}

#[test]
fn parses_modifiers_named_keys_and_function_keys() {
    let k = key("ctrl+alt+s");
    assert!(k.ctrl && k.alt && k.code == KeyCode::Char('s'));
    assert_eq!(key("Control+E"), key("ctrl+e"));
    assert_eq!(key("opt+x"), key("alt+x"));
    assert_eq!(key("option+x"), key("alt+x"));
    for (s, code) in [
        ("enter", KeyCode::Enter),
        ("return", KeyCode::Enter),
        ("tab", KeyCode::Tab),
        ("esc", KeyCode::Esc),
        ("escape", KeyCode::Esc),
        ("space", KeyCode::Char(' ')),
        ("plus", KeyCode::Char('+')),
        ("backspace", KeyCode::Backspace),
        ("del", KeyCode::Delete),
        ("delete", KeyCode::Delete),
        ("insert", KeyCode::Insert),
        ("up", KeyCode::Up),
        ("down", KeyCode::Down),
        ("left", KeyCode::Left),
        ("right", KeyCode::Right),
        ("home", KeyCode::Home),
        ("end", KeyCode::End),
        ("pgup", KeyCode::PageUp),
        ("pageup", KeyCode::PageUp),
        ("pgdn", KeyCode::PageDown),
        ("pagedown", KeyCode::PageDown),
        ("f5", KeyCode::F(5)),
        ("F12", KeyCode::F(12)),
    ] {
        assert_eq!(key(s).code, code, "{s}");
    }
}

#[test]
fn rejects_malformed_tokens() {
    for s in ["", "ctrl+", "+", "ctrl+a+b", "f13", "f0", "nope", "ctrl"] {
        assert!(parse_key(s).is_none(), "{s:?} should not parse");
    }
    assert!(parse_seq("").is_none());
    assert!(parse_seq("   ").is_none());
    assert!(parse_seq("g nope").is_none());
}

#[test]
fn bare_characters_keep_their_case_and_modified_letters_fold() {
    assert_eq!(key("K").code, KeyCode::Char('K'));
    assert_eq!(key("k").code, KeyCode::Char('k'));
    assert_eq!(key("shift+k"), key("K"));
    assert_eq!(key("ctrl+P"), key("ctrl+p"), "old [keymap] spelling");
    assert_eq!(key("alt+shift+t").code, KeyCode::Char('T'));
    assert_eq!(key("shift+1").code, KeyCode::Char('!'));
    assert_eq!(key("shift+tab").code, KeyCode::BackTab);
    assert!(!key("shift+tab").shift);
    assert!(key("shift+up").shift);
}

#[test]
fn a_sequence_is_space_separated_keys() {
    let s = parse_seq("g s").unwrap();
    assert_eq!(s, vec![key("g"), key("s")]);
    let s = parse_seq("  ctrl+w   v ").unwrap();
    assert_eq!(s, vec![key("ctrl+w"), key("v")]);
}

#[test]
fn matching_is_exact_on_modifiers_and_case() {
    assert!(key("K").matches(ev(KeyCode::Char('K'), KeyModifiers::SHIFT)));
    assert!(key("K").matches(ch('K')));
    assert!(!key("K").matches(ch('k')));
    assert!(!key("k").matches(ev(KeyCode::Char('k'), KeyModifiers::CONTROL)));
    assert!(key("ctrl+c").matches(ev(KeyCode::Char('c'), KeyModifiers::CONTROL)));
    assert!(!key("ctrl+c").matches(ev(
        KeyCode::Char('c'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT
    )));
    assert!(key("ctrl+shift+c").matches(ev(KeyCode::Char('C'), KeyModifiers::CONTROL)));
    assert!(!key("k").matches(ev(KeyCode::Char('k'), KeyModifiers::SUPER)));
    assert!(key("shift+up").matches(ev(KeyCode::Up, KeyModifiers::SHIFT)));
    assert!(!key("up").matches(ev(KeyCode::Up, KeyModifiers::SHIFT)));
}

#[test]
fn back_tab_and_ctrl_space_accept_both_terminal_encodings() {
    let back = key("shift+tab");
    assert!(back.matches(ev(KeyCode::BackTab, KeyModifiers::SHIFT)));
    assert!(back.matches(ev(KeyCode::BackTab, KeyModifiers::NONE)));
    assert!(back.matches(ev(KeyCode::Tab, KeyModifiers::SHIFT)));
    assert!(!back.matches(ev(KeyCode::Tab, KeyModifiers::NONE)));
    let space = key("ctrl+space");
    assert!(space.matches(ev(KeyCode::Char(' '), KeyModifiers::CONTROL)));
    assert!(space.matches(ev(KeyCode::Char('\0'), KeyModifiers::CONTROL)));
}

#[test]
fn shifted_symbol_chords_match_legacy_and_kitty_encodings() {
    let k = key("alt+)");
    assert!(k.matches(ev(KeyCode::Char(')'), KeyModifiers::ALT)));
    assert!(k.matches(ev(
        KeyCode::Char('0'),
        KeyModifiers::ALT | KeyModifiers::SHIFT
    )));
}

#[test]
fn command_keys_are_the_ones_that_cannot_type() {
    assert!(!key("r").is_command());
    assert!(!key("space").is_command());
    assert!(key("alt+r").is_command());
    assert!(key("ctrl+w").is_command());
    assert!(key("tab").is_command());
    assert!(key("enter").is_command());
    assert!(key("f5").is_command());
}

#[test]
fn from_event_round_trips_through_format_and_parse() {
    let cases = [
        ev(KeyCode::Char('r'), KeyModifiers::ALT),
        ev(KeyCode::Char('K'), KeyModifiers::SHIFT),
        ev(KeyCode::Char('g'), KeyModifiers::NONE),
        ev(
            KeyCode::Char('c'),
            KeyModifiers::CONTROL | KeyModifiers::SHIFT,
        ),
        ev(KeyCode::Char(' '), KeyModifiers::CONTROL),
        ev(KeyCode::Char('+'), KeyModifiers::NONE),
        ev(KeyCode::Tab, KeyModifiers::SHIFT),
        ev(KeyCode::BackTab, KeyModifiers::SHIFT),
        ev(KeyCode::Up, KeyModifiers::SHIFT),
        ev(KeyCode::F(5), KeyModifiers::NONE),
        ev(KeyCode::F(5), KeyModifiers::SHIFT),
        ev(KeyCode::PageDown, KeyModifiers::CONTROL),
        ev(KeyCode::Enter, KeyModifiers::NONE),
    ];
    for e in cases {
        let k = Key::from_event(e).unwrap_or_else(|| panic!("{e:?}"));
        let text = format_key(&k);
        assert_eq!(parse_key(&text), Some(k), "{e:?} → {text}");
        assert!(k.matches(e), "{e:?} must match its own capture {text}");
    }
    assert_eq!(
        Key::from_event(ev(KeyCode::Char('\0'), KeyModifiers::CONTROL)),
        parse_key("ctrl+space")
    );
}

#[test]
fn from_event_refuses_esc_and_unnameable_keys() {
    assert!(Key::from_event(ev(KeyCode::Esc, KeyModifiers::NONE)).is_none());
    assert!(Key::from_event(ev(KeyCode::Null, KeyModifiers::NONE)).is_none());
    assert!(Key::from_event(ev(KeyCode::F(20), KeyModifiers::NONE)).is_none());
    assert!(Key::from_event(ev(KeyCode::CapsLock, KeyModifiers::NONE)).is_none());
    assert!(Key::from_event(ev(KeyCode::Char('a'), KeyModifiers::HYPER)).is_none());
}

#[test]
fn cmd_chords_parse_match_record_and_display() {
    let k = key("cmd+enter");
    assert!(k.cmd && !k.ctrl && !k.alt && k.code == KeyCode::Enter);
    assert_eq!(key("Command+Enter"), k);
    assert_eq!(key("super+enter"), k);
    assert!(k.matches(ev(KeyCode::Enter, KeyModifiers::SUPER)));
    assert!(!k.matches(ev(KeyCode::Enter, KeyModifiers::NONE)));
    assert!(!key("enter").matches(ev(KeyCode::Enter, KeyModifiers::SUPER)));
    assert_eq!(
        Key::from_event(ev(KeyCode::Enter, KeyModifiers::SUPER)),
        Some(k)
    );
    assert_eq!(format_key(&k), "cmd+enter");
    assert_eq!(display_seq(&[k]), "Cmd-Enter");
    // A Cmd letter is a command key and folds case like Ctrl/Alt.
    let r = key("cmd+R");
    assert!(r.is_command());
    assert_eq!(r.code, KeyCode::Char('r'));
    assert_eq!(format_key(&key("cmd+shift+r")), "cmd+shift+r");
    assert_eq!(display_seq(&[key("cmd+shift+r")]), "Cmd-Shift-R");
    assert_eq!(
        display_seq(&parse_seq("cmd+k cmd+s").unwrap()),
        "Cmd-K Cmd-S"
    );
}

#[test]
fn formats_in_config_spelling() {
    assert_eq!(format_seq(&parse_seq("g s").unwrap()), "g s");
    assert_eq!(
        format_seq(&parse_seq("Alt+Shift+T").unwrap()),
        "alt+shift+t"
    );
    assert_eq!(
        format_seq(&parse_seq("ctrl+w ctrl+w").unwrap()),
        "ctrl+w ctrl+w"
    );
    assert_eq!(format_key(&key("shift+tab")), "shift+tab");
    assert_eq!(format_key(&key("ctrl+space")), "ctrl+space");
    assert_eq!(format_key(&key("pagedown")), "pagedown");
    assert_eq!(format_key(&key("shift+f2")), "shift+f2");
}

#[test]
fn displays_like_the_help_modal() {
    let d = |s: &str| display_seq(&parse_seq(s).unwrap());
    assert_eq!(d("g s"), "gs");
    assert_eq!(d("g ?"), "g?");
    assert_eq!(d("K"), "K");
    assert_eq!(d("alt+r"), "Alt-R");
    assert_eq!(d("alt+?"), "Alt-?");
    assert_eq!(d("ctrl+shift+e"), "Ctrl-Shift-E");
    assert_eq!(d("ctrl+w v"), "Ctrl-W v");
    assert_eq!(d("shift+tab"), "Shift-Tab");
    assert_eq!(d("pagedown"), "PgDn");
    assert_eq!(d("ctrl+pageup"), "Ctrl-PgUp");
    assert_eq!(d("space"), "Space");
    assert_eq!(d("f5"), "F5");
    assert_eq!(d("enter"), "Enter");
    assert_eq!(d("up"), "↑");
    assert_eq!(d("backspace delete insert"), "Bksp Del Ins");
    assert_eq!(d("down left right home end"), "↓ ← → Home End");
}

#[test]
fn macos_option_glyphs_map_back_to_their_alt_chord() {
    let got = unmap_macos_option(ch('®')).unwrap();
    assert_eq!(got, ev(KeyCode::Char('r'), KeyModifiers::ALT));
    assert!(unmap_macos_option(ch('r')).is_none());
    assert!(unmap_macos_option(ev(KeyCode::Char('®'), KeyModifiers::ALT)).is_none());
    assert!(unmap_macos_option(ev(KeyCode::Enter, KeyModifiers::NONE)).is_none());
    for g in ['ˆ', '√', '†', '˙', '©', '≤', '˜', 'π', '´', '¿', '≈', '…'] {
        assert!(unmap_macos_option(ch(g)).is_some(), "{g}");
    }
}
