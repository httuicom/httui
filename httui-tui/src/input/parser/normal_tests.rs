use super::*;

fn k(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)
}

fn code(c: KeyCode) -> KeyEvent {
    KeyEvent::new(c, KeyModifiers::NONE)
}

/// The action the last of `keys` produces from a fresh state.
fn run(keys: &[KeyEvent]) -> (Action, VimState) {
    let mut s = VimState::new();
    let mut last = Action::Noop;
    for key in keys {
        last = parse_normal(&mut s, *key);
    }
    (last, s)
}

fn chars(text: &str) -> Vec<KeyEvent> {
    text.chars().map(k).collect()
}

#[test]
fn z_chords_place_the_cursor_line() {
    for (c, pos) in [
        ('z', ScrollPos::Center),
        ('t', ScrollPos::Top),
        ('b', ScrollPos::Bottom),
    ] {
        assert_eq!(run(&[k('z'), k(c)]).0, Action::ScrollCursorTo(pos));
    }
    assert_eq!(run(&chars("zq")).0, Action::Noop);
    let (a, s) = run(&[k('z'), code(KeyCode::Enter)]);
    assert_eq!(a, Action::Noop);
    assert!(!s.pending_z);
}

#[test]
fn a_non_character_cancels_a_find_or_a_text_object() {
    let (a, s) = run(&[k('d'), k('f'), code(KeyCode::Enter)]);
    assert_eq!(a, Action::Noop);
    assert!(s.pending_find_kind.is_none() && s.pending_operator.is_none());
    let (a, s) = run(&[k('d'), k('i'), code(KeyCode::Enter)]);
    assert_eq!(a, Action::Noop);
    assert!(s.pending_textobj_inner.is_none() && s.pending_operator.is_none());
}

#[test]
fn operators_take_line_start_document_and_repeat_find_motions() {
    assert_eq!(
        run(&chars("d0")).0,
        Action::OperatorMotion(Operator::Delete, Motion::LineStart, 1)
    );
    assert_eq!(
        run(&chars("dgg")).0,
        Action::OperatorMotion(Operator::Delete, Motion::DocStart, 1)
    );
    assert_eq!(
        run(&chars("d3gg")).0,
        Action::OperatorMotion(Operator::Delete, Motion::GotoLine(3), 1)
    );
    assert_eq!(
        run(&chars("dG")).0,
        Action::OperatorMotion(Operator::Delete, Motion::DocEnd, 1)
    );
    assert_eq!(
        run(&chars("y4G")).0,
        Action::OperatorMotion(Operator::Yank, Motion::GotoLine(4), 1)
    );
    assert_eq!(run(&chars("d;")).0, Action::Noop, "no find yet");
    assert_eq!(run(&chars("d,")).0, Action::Noop, "no find yet");
    let mut s = VimState::new();
    s.last_find = Some(Motion::FindForward('x'));
    parse_normal(&mut s, k('d'));
    assert_eq!(
        parse_normal(&mut s, k(';')),
        Action::OperatorMotion(Operator::Delete, Motion::FindForward('x'), 1)
    );
    parse_normal(&mut s, k('c'));
    assert_eq!(
        parse_normal(&mut s, k(',')),
        Action::OperatorMotion(Operator::Change, Motion::FindBackward('x'), 1)
    );
    assert_eq!(
        parse_normal(&mut s, k(';')),
        Action::Motion(Motion::FindForward('x'), 1)
    );
    assert_eq!(
        parse_normal(&mut s, k(',')),
        Action::Motion(Motion::FindBackward('x'), 1)
    );
    assert_eq!(run(&chars(";")).0, Action::Noop);
    assert_eq!(run(&chars(",")).0, Action::Noop);
}

#[test]
fn g_v_reselects_and_unknown_g_chords_clear_everything() {
    assert_eq!(run(&chars("gv")).0, Action::ReselectVisual);
    let (a, s) = run(&chars("3dgq"));
    assert_eq!(a, Action::Noop);
    assert!(s.pending_operator.is_none() && s.pending_count.is_none() && !s.pending_g);
}

#[test]
fn uppercase_shortcuts_decompose_into_operators() {
    assert_eq!(
        run(&chars("C")).0,
        Action::OperatorMotion(Operator::Change, Motion::LineEnd, 1)
    );
    assert_eq!(
        run(&chars("X")).0,
        Action::OperatorMotion(Operator::Delete, Motion::Left, 1)
    );
    assert_eq!(
        run(&chars("S")).0,
        Action::OperatorLinewise(Operator::Change, 1)
    );
}

#[test]
fn modifiers_must_match_and_unsupported_commands_swallow_an_argument() {
    let ctrl = |c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
    assert_eq!(run(&[ctrl('o')]).0, Action::Noop);
    assert_eq!(
        run(&[ctrl('a')]).0,
        Action::Edit(crate::input::types::EditCmd::Increment { down: false }, 1)
    );
    assert_eq!(run(&[ctrl('d')]).0, Action::Motion(Motion::HalfPageDown, 1));
    assert_eq!(run(&[ctrl('r')]).0, Action::Redo);
    let (a, s) = run(&[k('d'), ctrl('w')]);
    assert_eq!(a, Action::Noop);
    assert!(s.pending_operator.is_none());
    let mark = |linewise| Motion::Mark {
        name: 'x',
        linewise,
    };
    for (prefix, want) in [
        ('"', Action::Noop),
        ('q', Action::RecordMacro('x')),
        ('m', Action::SetMark('x')),
        ('\'', Action::Motion(mark(true), 1)),
        ('`', Action::Motion(mark(false), 1)),
        ('@', Action::PlayMacro('x', 1)),
    ] {
        let (a, s) = run(&[k(prefix), k('x')]);
        assert_eq!(a, want, "{prefix}");
        assert!(s.pending_arg.is_none(), "{prefix}");
    }
    assert_eq!(run(&chars("\"ax")).1.register, Some('a'));
    assert_eq!(run(&chars("3.")).0, Action::RepeatChange(3));
    assert_eq!(run(&chars(".")).0, Action::RepeatChange(0));
    assert_eq!(
        run(&chars("d'x")).0,
        Action::OperatorMotion(Operator::Delete, mark(true), 1)
    );
    let (a, s) = run(&chars("3i"));
    assert_eq!(
        (a, s.insert_count),
        (Action::EnterInsert(InsertPos::Current), 3)
    );
    assert_eq!(
        run(&chars("R")).0,
        Action::Edit(crate::input::types::EditCmd::EnterReplace, 1)
    );
    let (a, s) = run(&chars("d/"));
    assert_eq!(a, Action::EnterSearch(true));
    assert_eq!(s.edit.search_operator, Some((Operator::Delete, 1)));
    assert_eq!(run(&chars("y?")).0, Action::EnterSearch(false));
}
