use super::*;

fn line(t: &str) -> Register {
    Register::new(t, true)
}

fn chars(t: &str) -> Register {
    Register::new(t, false)
}

#[test]
fn empty_register_starts_empty() {
    let r = Register::empty();
    assert!(r.is_empty());
    assert!(!r.linewise);
}

#[test]
fn set_linewise_flips_the_type() {
    let mut r = chars("a");
    r.set_linewise("a\n".into());
    assert_eq!(r, line("a\n"));
}

#[test]
fn clipboard_text_with_trailing_newline_is_linewise() {
    assert!(Register::from_clipboard("a\n".into()).linewise);
    assert!(!Register::from_clipboard("a".into()).linewise);
}

#[test]
fn yank_fills_zero_and_unnamed_and_asks_for_the_clipboard() {
    let mut regs = Registers::default();
    let mut unnamed = Register::empty();
    let clip = regs.store(&mut unnamed, None, RegWrite::Yank, chars("hello"));
    assert_eq!(clip.as_deref(), Some("hello"));
    assert_eq!(unnamed, chars("hello"));
    assert_eq!(regs.get(&unnamed, Some('0')), chars("hello"));
}

#[test]
fn line_deletes_shift_the_numbered_history() {
    let mut regs = Registers::default();
    let mut unnamed = Register::empty();
    for t in ["one\n", "two\n", "three\n"] {
        assert!(regs
            .store(&mut unnamed, None, RegWrite::Delete, line(t))
            .is_none());
    }
    assert_eq!(regs.get(&unnamed, Some('1')), line("three\n"));
    assert_eq!(regs.get(&unnamed, Some('2')), line("two\n"));
    assert_eq!(regs.get(&unnamed, Some('3')), line("one\n"));
    assert_eq!(unnamed, line("three\n"));
}

#[test]
fn multi_line_charwise_delete_goes_to_one_small_to_minus() {
    let mut regs = Registers::default();
    let mut unnamed = Register::empty();
    regs.store(&mut unnamed, None, RegWrite::Delete, chars("a\nb"));
    regs.store(&mut unnamed, None, RegWrite::Delete, chars("x"));
    assert_eq!(regs.get(&unnamed, Some('1')), chars("a\nb"));
    assert_eq!(regs.get(&unnamed, Some('-')), chars("x"));
    assert_eq!(regs.get(&unnamed, None), chars("x"));
}

#[test]
fn named_registers_store_and_append() {
    let mut regs = Registers::default();
    let mut unnamed = Register::empty();
    regs.store(&mut unnamed, Some('a'), RegWrite::Yank, chars("ab"));
    regs.store(&mut unnamed, Some('A'), RegWrite::Yank, chars("cd"));
    assert_eq!(regs.get(&unnamed, Some('a')), chars("abcd"));
    assert_eq!(regs.get(&unnamed, Some('A')), chars("abcd"));
    regs.store(&mut unnamed, Some('A'), RegWrite::Delete, line("line\n"));
    assert_eq!(regs.get(&unnamed, Some('a')), line("abcd\nline\n"));
    assert_eq!(unnamed, line("abcd\nline\n"));
    regs.store(&mut unnamed, Some('B'), RegWrite::Yank, chars("new"));
    assert_eq!(regs.get(&unnamed, Some('b')), chars("new"));
    assert_eq!(
        regs.get(&unnamed, Some('0')),
        Register::empty(),
        "named skips 0"
    );
}

#[test]
fn black_hole_and_read_only_names_store_nothing() {
    let mut regs = Registers::default();
    let mut unnamed = chars("keep");
    assert!(regs
        .store(&mut unnamed, Some('_'), RegWrite::Delete, line("x\n"))
        .is_none());
    regs.store(&mut unnamed, Some('/'), RegWrite::Yank, chars("y"));
    assert_eq!(unnamed, chars("keep"));
    assert_eq!(regs.get(&unnamed, Some('_')), Register::empty());
    assert_eq!(regs.get(&unnamed, Some('/')), Register::empty());
}

#[test]
fn explicit_numbered_minus_and_unnamed_names() {
    let mut regs = Registers::default();
    let mut unnamed = Register::empty();
    regs.store(&mut unnamed, Some('5'), RegWrite::Yank, chars("five"));
    assert_eq!(regs.get(&unnamed, Some('5')), chars("five"));
    regs.store(&mut unnamed, Some('-'), RegWrite::Yank, chars("dash"));
    assert_eq!(regs.get(&unnamed, Some('-')), chars("dash"));
    let clip = regs.store(&mut unnamed, Some('"'), RegWrite::Yank, chars("q"));
    assert_eq!(clip.as_deref(), Some("q"));
    assert_eq!(regs.get(&unnamed, Some('"')), chars("q"));
}

#[test]
fn last_inserted_reads_through_dot() {
    let regs = Registers {
        last_inserted: "typed".into(),
        ..Registers::default()
    };
    assert_eq!(regs.get(&Register::empty(), Some('.')), chars("typed"));
}

#[test]
fn clipboard_register_keeps_the_type_httui_wrote() {
    let mut regs = Registers::default();
    let mut unnamed = Register::empty();
    let clip = regs.store(&mut unnamed, Some('+'), RegWrite::Yank, line("l\n"));
    assert_eq!(clip.as_deref(), Some("l\n"));
    assert_eq!(regs.clipboard("l\n".into()), line("l\n"));
    assert_eq!(regs.clipboard("other".into()), chars("other"));
}

#[test]
fn adopt_clipboard_takes_text_copied_elsewhere() {
    let mut regs = Registers::default();
    let mut unnamed = Register::empty();
    regs.adopt_clipboard(&mut unnamed, Some("outside".into()));
    assert_eq!(unnamed, chars("outside"), "empty unnamed adopts");
    regs.store(&mut unnamed, None, RegWrite::Yank, chars("hello"));
    regs.store(&mut unnamed, None, RegWrite::Delete, line("gone\n"));
    regs.adopt_clipboard(&mut unnamed, Some("hello".into()));
    assert_eq!(unnamed, line("gone\n"), "own yank on the clipboard");
    regs.adopt_clipboard(&mut unnamed, Some("copied\n".into()));
    assert_eq!(unnamed, line("copied\n"));
    regs.adopt_clipboard(&mut unnamed, None);
    regs.adopt_clipboard(&mut unnamed, Some(String::new()));
    assert_eq!(unnamed, line("copied\n"));
}

#[test]
fn first_look_at_the_clipboard_is_a_baseline_when_unnamed_is_full() {
    let mut regs = Registers::default();
    let mut unnamed = line("deleted\n");
    regs.adopt_clipboard(&mut unnamed, Some("stale".into()));
    assert_eq!(unnamed, line("deleted\n"));
    regs.adopt_clipboard(&mut unnamed, Some("stale".into()));
    assert_eq!(unnamed, line("deleted\n"));
    regs.adopt_clipboard(&mut unnamed, Some("fresh".into()));
    assert_eq!(unnamed, chars("fresh"));
}

#[test]
fn valid_names() {
    for c in ['a', 'Z', '0', '"', '-', '_', '+', '*', '.', '/', ':'] {
        assert!(is_valid_name(c), "{c}");
    }
    for c in ['!', '@', ' ', '\''] {
        assert!(!is_valid_name(c), "{c}");
    }
    assert!(is_clipboard('+') && is_clipboard('*') && !is_clipboard('a'));
}

#[test]
fn macros_record_into_named_or_numbered_registers_only() {
    let mut regs = Registers::default();
    let unnamed = chars("u");
    assert!(regs.record_macro('q', "dd".into()));
    assert!(regs.record_macro('Q', "j".into()));
    assert!(regs.record_macro('3', "x".into()));
    assert!(!regs.record_macro('+', "x".into()));
    assert_eq!(regs.get(&unnamed, Some('q')), chars("ddj"));
    assert_eq!(regs.get(&unnamed, Some('3')), chars("x"));
    regs.last_cmdline = "s/a/b/".into();
    assert_eq!(regs.get(&unnamed, Some(':')), chars("s/a/b/"));
}
