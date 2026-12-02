use super::*;
use crate::input::parser::visual::parse_visual;

fn k(c: char) -> KeyEvent {
    let mods = if c.is_ascii_uppercase() {
        KeyModifiers::SHIFT
    } else {
        KeyModifiers::NONE
    };
    KeyEvent::new(KeyCode::Char(c), mods)
}

fn run(mode: Mode, text: &str) -> (Action, VimState) {
    let mut s = VimState::new();
    s.mode = mode;
    let mut last = Action::Noop;
    for c in text.chars() {
        last = parse_visual(&mut s, k(c));
    }
    (last, s)
}

fn visual(text: &str) -> Action {
    run(Mode::Visual, text).0
}

fn edit(t: Transform, n: usize) -> Action {
    Action::Edit(EditCmd::Transform(t, EditTarget::Visual), n)
}

#[test]
fn finds_repeats_and_search_extend_the_selection() {
    assert_eq!(visual("fo"), Action::Motion(Motion::FindForward('o'), 1));
    assert_eq!(visual("2Tx"), Action::Motion(Motion::TillBackward('x'), 2));
    let mut s = VimState::new();
    s.mode = Mode::Visual;
    s.last_find = Some(Motion::FindForward('o'));
    assert_eq!(
        parse_visual(&mut s, k(';')),
        Action::Motion(Motion::FindForward('o'), 1)
    );
    assert_eq!(
        parse_visual(&mut s, k(',')),
        Action::Motion(Motion::FindBackward('o'), 1)
    );
    assert_eq!(visual(";"), Action::Noop, "nothing to repeat");
    assert_eq!(
        visual("N"),
        Action::Motion(Motion::SearchNext { reverse: true }, 1)
    );
    let mut s = VimState::new();
    s.mode = Mode::Visual;
    parse_visual(&mut s, k('f'));
    let left = KeyEvent::new(KeyCode::Left, KeyModifiers::NONE);
    assert_eq!(parse_visual(&mut s, left), Action::Noop);
}

#[test]
fn v_and_capital_v_switch_the_selection_kind() {
    let (a, s) = run(Mode::Visual, "V");
    assert_eq!((a, s.mode), (Action::Noop, Mode::VisualLine));
    let (a, s) = run(Mode::VisualLine, "v");
    assert_eq!((a, s.mode), (Action::Noop, Mode::Visual));
    assert_eq!(run(Mode::Visual, "v").0, Action::ExitVisual);
}

#[test]
fn edits_on_the_selection() {
    assert_eq!(visual("~"), edit(Transform::ToggleCase, 1));
    assert_eq!(visual("u"), edit(Transform::Lower, 1));
    assert_eq!(visual("U"), edit(Transform::Upper, 1));
    assert_eq!(visual("3>"), edit(Transform::ShiftRight, 3));
    assert_eq!(visual("<"), edit(Transform::ShiftLeft, 1));
    assert_eq!(visual("g~"), edit(Transform::ToggleCase, 1));
    assert_eq!(visual("gu"), edit(Transform::Lower, 1));
    assert_eq!(visual("gU"), edit(Transform::Upper, 1));
    assert_eq!(visual("J"), Action::Edit(EditCmd::Join { spaces: true }, 0));
    assert_eq!(
        visual("gJ"),
        Action::Edit(EditCmd::Join { spaces: false }, 0)
    );
    assert_eq!(visual("rx"), Action::Edit(EditCmd::Replace('x'), 1));
    let mut s = VimState::new();
    s.mode = Mode::Visual;
    parse_visual(&mut s, k('r'));
    let up = KeyEvent::new(KeyCode::Up, KeyModifiers::NONE);
    assert_eq!(parse_visual(&mut s, up), Action::Noop);
}

#[test]
fn capital_verbs_work_on_lines() {
    for (c, op) in [
        ('D', Operator::Delete),
        ('X', Operator::Delete),
        ('Y', Operator::Yank),
        ('C', Operator::Change),
        ('R', Operator::Change),
    ] {
        let (a, s) = run(Mode::Visual, &c.to_string());
        assert_eq!(a, Action::VisualOperator(op), "{c}");
        assert_eq!(s.mode, Mode::VisualLine, "{c}");
    }
}

#[test]
fn capital_s_surrounds_the_selection_with_its_count() {
    let surround = |n| Action::Edit(EditCmd::Surround(SurroundCmd::Visual), n);
    assert_eq!(run(Mode::Visual, "S").0, surround(1));
    let (a, s) = run(Mode::VisualLine, "2S");
    assert_eq!((a, s.mode), (surround(2), Mode::VisualLine));
}

#[test]
fn g_motions_and_search_match() {
    assert_eq!(visual("ge"), Action::Motion(Motion::WordEndBackward, 1));
    assert_eq!(visual("gE"), Action::Motion(Motion::BigWordEndBackward, 1));
    assert_eq!(visual("g_"), Action::Motion(Motion::LastNonBlank, 1));
    assert_eq!(
        visual("gn"),
        Action::VisualSelectTextObject(TextObject::SearchMatch { forward: true })
    );
    assert_eq!(visual("gg"), Action::Motion(Motion::DocStart, 1));
    assert_eq!(visual("}"), Action::Motion(Motion::ParagraphForward, 1));
    assert_eq!(
        visual("ip"),
        Action::VisualSelectTextObject(TextObject::Paragraph { around: false })
    );
    let ctrl = KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL);
    let mut s = VimState::new();
    s.mode = Mode::Visual;
    assert_eq!(
        parse_visual(&mut s, ctrl),
        Action::Motion(Motion::HalfPageUp, 1)
    );
}
