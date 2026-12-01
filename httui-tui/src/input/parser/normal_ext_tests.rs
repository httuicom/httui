use super::*;
use crate::input::parser::normal::parse_normal;

fn k(c: char) -> KeyEvent {
    let mods = if c.is_ascii_uppercase() {
        KeyModifiers::SHIFT
    } else {
        KeyModifiers::NONE
    };
    KeyEvent::new(KeyCode::Char(c), mods)
}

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

fn edit(t: Transform, target: EditTarget, n: usize) -> Action {
    Action::Edit(EditCmd::Transform(t, target), n)
}

#[test]
fn replace_takes_the_next_key() {
    assert_eq!(run(&chars("rx")).0, Action::Edit(EditCmd::Replace('x'), 1));
    assert_eq!(run(&chars("3rx")).0, Action::Edit(EditCmd::Replace('x'), 3));
    let enter = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(
        run(&[k('r'), enter]).0,
        Action::Edit(EditCmd::Replace('\n'), 1)
    );
    let tab = KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE);
    assert_eq!(
        run(&[k('r'), tab]).0,
        Action::Edit(EditCmd::Replace('\t'), 1)
    );
    let (a, s) = run(&[k('r'), KeyEvent::new(KeyCode::Left, KeyModifiers::NONE)]);
    assert_eq!(a, Action::Noop);
    assert!(!s.edit.busy());
    let (_, s) = run(&[k('r'), KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)]);
    assert!(!s.edit.pending_replace);
}

#[test]
fn single_key_edits() {
    assert_eq!(
        run(&chars("J")).0,
        Action::Edit(EditCmd::Join { spaces: true }, 1)
    );
    assert_eq!(
        run(&chars("2gJ")).0,
        Action::Edit(EditCmd::Join { spaces: false }, 2)
    );
    assert_eq!(
        run(&chars("3~")).0,
        edit(Transform::ToggleCase, EditTarget::Chars, 3)
    );
    assert_eq!(run(&chars("R")).0, Action::Edit(EditCmd::EnterReplace, 1));
    let ctrl = |c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
    assert_eq!(
        run(&[ctrl('x')]).0,
        Action::Edit(EditCmd::Increment { down: true }, 1)
    );
    assert_eq!(
        run(&[k('4'), ctrl('a')]).0,
        Action::Edit(EditCmd::Increment { down: false }, 4)
    );
    assert_eq!(command(&mut VimState::new(), ctrl('q'), 1), Action::Noop);
    let star = Action::SearchWord {
        forward: true,
        whole: true,
    };
    assert_eq!(run(&chars("*")).0, star);
    assert_eq!(
        run(&chars("g#")).0,
        Action::SearchWord {
            forward: false,
            whole: false
        }
    );
}

#[test]
fn case_and_shift_operators_take_motions_objects_and_doubling() {
    let w = EditTarget::Motion(Motion::WordForward);
    assert_eq!(run(&chars("g~w")).0, edit(Transform::ToggleCase, w, 1));
    assert_eq!(run(&chars("gU2w")).0, edit(Transform::Upper, w, 2));
    let iw = EditTarget::TextObject(TextObject::Word { around: false });
    assert_eq!(run(&chars("guiw")).0, edit(Transform::Lower, iw, 1));
    assert_eq!(
        run(&chars("guu")).0,
        edit(Transform::Lower, EditTarget::Lines, 1)
    );
    assert_eq!(
        run(&chars("gugu")).0,
        edit(Transform::Lower, EditTarget::Lines, 1)
    );
    assert_eq!(
        run(&chars("gUU")).0,
        edit(Transform::Upper, EditTarget::Lines, 1)
    );
    assert_eq!(
        run(&chars("g~~")).0,
        edit(Transform::ToggleCase, EditTarget::Lines, 1)
    );
    assert_eq!(
        run(&chars("3>>")).0,
        edit(Transform::ShiftRight, EditTarget::Lines, 3)
    );
    let j = EditTarget::Motion(Motion::Down);
    assert_eq!(run(&chars("<j")).0, edit(Transform::ShiftLeft, j, 1));
    let gg = EditTarget::Motion(Motion::DocStart);
    assert_eq!(run(&chars(">gg")).0, edit(Transform::ShiftRight, gg, 1));
    let (a, s) = run(&chars("guZ"));
    assert_eq!(a, Action::Noop);
    assert!(s.edit.pending_transform.is_none() && s.pending_operator.is_none());
    let (a, s) = run(&chars("g~"));
    assert_eq!(a, Action::Noop);
    assert_eq!(s.edit.pending_transform, Some(Transform::ToggleCase));
}

#[test]
fn g_motions_and_search_match() {
    assert_eq!(
        run(&chars("2ge")).0,
        Action::Motion(Motion::WordEndBackward, 2)
    );
    assert_eq!(
        run(&chars("gE")).0,
        Action::Motion(Motion::BigWordEndBackward, 1)
    );
    assert_eq!(run(&chars("g_")).0, Action::Motion(Motion::LastNonBlank, 1));
    assert_eq!(
        run(&chars("dge")).0,
        Action::OperatorMotion(Operator::Delete, Motion::WordEndBackward, 1)
    );
    let next = TextObject::SearchMatch { forward: true };
    assert_eq!(run(&chars("gn")).0, Action::VisualSelectTextObject(next));
    assert_eq!(
        run(&chars("cgN")).0,
        Action::OperatorTextObject(
            Operator::Change,
            TextObject::SearchMatch { forward: false },
            1
        )
    );
    assert_eq!(run(&chars("dgJ")).0, Action::Noop, "gJ takes no operator");
    assert_eq!(run(&chars("gg")).0, Action::Motion(Motion::DocStart, 1));
}

#[test]
fn search_as_an_operator_motion_and_percent_counts() {
    let (a, s) = run(&chars("2d/"));
    assert_eq!(a, Action::EnterSearch(true));
    assert_eq!(s.edit.search_operator, Some((Operator::Delete, 2)));
    assert!(s.pending_operator.is_none());
    assert_eq!(
        run(&chars("dN")).0,
        Action::OperatorMotion(Operator::Delete, Motion::SearchNext { reverse: true }, 1)
    );
    assert_eq!(run(&chars("50%")).0, Action::Motion(Motion::Percent, 50));
    assert_eq!(
        run(&chars("d50%")).0,
        Action::OperatorMotion(Operator::Delete, Motion::Percent, 50)
    );
    assert_eq!(run(&chars("%")).0, Action::Motion(Motion::MatchPair, 1));
    assert_eq!(
        run(&chars("2f%")).0,
        Action::Motion(Motion::FindForward('%'), 2),
        "a find target is not a command"
    );
}

#[test]
fn new_motion_keys() {
    for (c, m) in [
        ('W', Motion::BigWordForward),
        ('B', Motion::BigWordBackward),
        ('E', Motion::BigWordEnd),
        ('}', Motion::ParagraphForward),
        ('{', Motion::ParagraphBackward),
        (')', Motion::SentenceForward),
        ('(', Motion::SentenceBackward),
        ('H', Motion::ScreenTop),
        ('M', Motion::ScreenMiddle),
        ('L', Motion::ScreenBottom),
        ('+', Motion::NextLineStart),
        ('-', Motion::PrevLineStart),
        ('_', Motion::LineFirstNonBlank),
        ('|', Motion::Column),
        (' ', Motion::RightWrap),
    ] {
        assert_eq!(run(&[k(c)]).0, Action::Motion(m, 1), "{c}");
    }
    let bs = KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE);
    assert_eq!(run(&[bs]).0, Action::Motion(Motion::LeftWrap, 1));
}
