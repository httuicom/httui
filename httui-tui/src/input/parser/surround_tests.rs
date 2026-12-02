use super::*;
use crossterm::event::{KeyCode, KeyModifiers};

use crate::input::parser::normal::parse_normal;
use crate::input::types::TextObject;

fn k(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)
}

fn feed(s: &mut VimState, keys: &str) -> Vec<Action> {
    keys.chars().map(|c| parse_normal(s, k(c))).collect()
}

fn last(s: &mut VimState, keys: &str) -> Action {
    *feed(s, keys).last().unwrap()
}

#[test]
fn ys_with_a_text_object_or_motion_builds_the_target() {
    let mut s = VimState::new();
    let iw = EditTarget::TextObject(TextObject::Word { around: false });
    assert_eq!(last(&mut s, "ysiw"), act(SurroundCmd::Target(iw, 1), 1));
    assert_eq!(s.edit.surround, None);
    let w = EditTarget::Motion(Motion::WordForward);
    assert_eq!(last(&mut s, "2ys3w"), act(SurroundCmd::Target(w, 3), 2));
    let line = EditTarget::Motion(Motion::LineFirstNonBlank);
    assert_eq!(last(&mut s, "3yss"), act(SurroundCmd::Target(line, 1), 3));
    let ge = EditTarget::Motion(Motion::WordEndBackward);
    assert_eq!(last(&mut s, "ysge"), act(SurroundCmd::Target(ge, 1), 1));
}

#[test]
fn ds_and_cs_read_the_surrounding() {
    let mut s = VimState::new();
    assert_eq!(last(&mut s, "ds)"), act(SurroundCmd::Delete(')'), 1));
    assert_eq!(last(&mut s, "2ds\""), act(SurroundCmd::Delete('"'), 2));
    assert_eq!(last(&mut s, "cs]"), act(SurroundCmd::ReplaceFrom(']'), 1));
    s.edit.surround = Some(Keys::Char);
    assert_eq!(last(&mut s, "x"), act(SurroundCmd::Char('x'), 0));
    assert_eq!(s.edit.surround, None);
}

#[test]
fn unknown_keys_cancel_without_running() {
    let mut s = VimState::new();
    assert_eq!(feed(&mut s, "ysy"), vec![Action::Noop; 3]);
    assert_eq!(s.pending_operator, None);
    assert_eq!(feed(&mut s, "ys2s"), vec![Action::Noop; 4]);
    assert_eq!(s.edit.surround, None);
    feed(&mut s, "ysq");
    assert_eq!((s.edit.surround, s.pending_operator), (None, None));
    feed(&mut s, "ds");
    let enter = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(parse_normal(&mut s, enter), Action::Noop);
    assert_eq!(s.edit.surround, None);
    feed(&mut s, "cs");
    let esc = KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE);
    assert_eq!(parse_normal(&mut s, esc), Action::Noop);
    assert_eq!(s.edit.surround, None);
    assert_eq!(last(&mut s, "ys/"), Action::EnterSearch(true));
    assert_eq!(s.pending_operator, None);
}

#[test]
fn s_only_starts_a_surround_right_after_an_operator() {
    let mut s = VimState::new();
    assert_eq!(
        last(&mut s, "d2s"),
        Action::Noop,
        "a count between d and s is no ds"
    );
    assert_eq!(s.edit.surround, None);
    assert_ne!(last(&mut s, "s"), Action::Noop, "plain s still substitutes");
    let mut s = VimState::new();
    feed(&mut s, "g~");
    assert_eq!(parse_normal(&mut s, k('s')), Action::Noop);
    assert_eq!(s.edit.surround, None, "g~ takes no surround");
    let mut s = VimState::new();
    feed(&mut s, "ysi");
    assert!(
        pre(&mut s, k('w')).is_none(),
        "the text object resolves first"
    );
    s.pending_operator = None;
    assert!(motion_key(&mut s, k('w'), 1).is_none());
    assert_eq!(s.edit.surround, None, "a stale ys is dropped");
}
