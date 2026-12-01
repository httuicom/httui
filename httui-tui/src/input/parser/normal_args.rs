//! The one-key argument of a normal-mode command: `"{reg}`, `m{mark}`,
//! `'{mark}` / `` `{mark} ``, `q{reg}`, `@{reg}` — and the swallowed
//! argument of commands httui does not implement (`r{char}`).

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::input::action::Action;
use crate::input::types::Motion;
use crate::vim::register::is_valid_name;
use crate::vim::state::{ArgCmd, VimState};

/// `cmd` was typed; `key` is its argument.
pub(super) fn resolve(state: &mut VimState, cmd: ArgCmd, key: KeyEvent) -> Action {
    let plain = !key
        .modifiers
        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SUPER);
    let c = match key.code {
        KeyCode::Char(c) if plain => c,
        _ => {
            state.reset_pending();
            return Action::Noop;
        }
    };
    match cmd {
        ArgCmd::Register if is_valid_name(c) => {
            state.register = Some(c);
            Action::Noop
        }
        ArgCmd::SetMark => {
            state.reset_pending();
            Action::SetMark(c)
        }
        ArgCmd::JumpMark { linewise } => {
            let motion = Motion::Mark { name: c, linewise };
            let count = state.take_count();
            match state.pending_operator.take() {
                Some((op, op_count)) => Action::OperatorMotion(op, motion, op_count.max(1)),
                None => Action::Motion(motion, count),
            }
        }
        ArgCmd::Record => {
            state.reset_pending();
            Action::RecordMacro(c)
        }
        ArgCmd::Play => {
            let count = state.take_count();
            state.reset_pending();
            Action::PlayMacro(c, count)
        }
        ArgCmd::Register | ArgCmd::Unsupported => {
            state.reset_pending();
            Action::Noop
        }
    }
}

/// A command key that takes an argument, outside operator-pending.
/// `count` is put back for the command the argument completes.
pub(super) fn begin(state: &mut VimState, c: char, count: usize) -> Option<Action> {
    let cmd = match c {
        '"' => ArgCmd::Register,
        'm' => ArgCmd::SetMark,
        '\'' => ArgCmd::JumpMark { linewise: true },
        '`' => ArgCmd::JumpMark { linewise: false },
        'q' if state.recording.is_some() => return Some(Action::StopRecording),
        'q' => ArgCmd::Record,
        '@' => ArgCmd::Play,
        'r' => ArgCmd::Unsupported,
        _ => return None,
    };
    state.pending_count = (count > 1).then_some(count);
    state.pending_arg = Some(cmd);
    Some(Action::Noop)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::types::Operator;

    fn k(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)
    }

    #[test]
    fn register_names_are_kept_and_invalid_ones_cancel() {
        let mut s = VimState::new();
        s.pending_count = Some(3);
        assert_eq!(resolve(&mut s, ArgCmd::Register, k('a')), Action::Noop);
        assert_eq!((s.register, s.pending_count), (Some('a'), Some(3)));
        let mut s = VimState::new();
        assert_eq!(resolve(&mut s, ArgCmd::Register, k('!')), Action::Noop);
        assert_eq!(s.register, None);
    }

    #[test]
    fn non_char_or_chord_arguments_cancel() {
        let mut s = VimState::new();
        s.pending_count = Some(2);
        let esc = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
        assert_eq!(resolve(&mut s, ArgCmd::SetMark, esc), Action::Noop);
        assert_eq!(s.pending_count, None);
        let ctrl = KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL);
        assert_eq!(resolve(&mut s, ArgCmd::Play, ctrl), Action::Noop);
    }

    #[test]
    fn each_command_builds_its_action() {
        let mut s = VimState::new();
        assert_eq!(
            resolve(&mut s, ArgCmd::SetMark, k('x')),
            Action::SetMark('x')
        );
        assert_eq!(
            resolve(&mut s, ArgCmd::Record, k('q')),
            Action::RecordMacro('q')
        );
        s.pending_count = Some(4);
        assert_eq!(
            resolve(&mut s, ArgCmd::Play, k('a')),
            Action::PlayMacro('a', 4)
        );
        assert_eq!(resolve(&mut s, ArgCmd::Unsupported, k('x')), Action::Noop);
        let jump = resolve(&mut s, ArgCmd::JumpMark { linewise: true }, k('a'));
        let mark = Motion::Mark {
            name: 'a',
            linewise: true,
        };
        assert_eq!(jump, Action::Motion(mark, 1));
        s.pending_operator = Some((Operator::Delete, 2));
        let op = resolve(&mut s, ArgCmd::JumpMark { linewise: true }, k('a'));
        assert_eq!(op, Action::OperatorMotion(Operator::Delete, mark, 2));
    }

    #[test]
    fn begin_arms_the_argument_and_q_stops_a_recording() {
        let mut s = VimState::new();
        assert_eq!(begin(&mut s, '@', 3), Some(Action::Noop));
        assert_eq!(
            (s.pending_arg, s.pending_count),
            (Some(ArgCmd::Play), Some(3))
        );
        assert_eq!(begin(&mut s, 'x', 1), None);
        s.recording = Some(('a', Vec::new()));
        assert_eq!(begin(&mut s, 'q', 1), Some(Action::StopRecording));
        s.recording = None;
        for (c, cmd) in [
            ('"', ArgCmd::Register),
            ('m', ArgCmd::SetMark),
            ('\'', ArgCmd::JumpMark { linewise: true }),
            ('`', ArgCmd::JumpMark { linewise: false }),
            ('q', ArgCmd::Record),
            ('r', ArgCmd::Unsupported),
        ] {
            begin(&mut s, c, 1);
            assert_eq!(s.pending_arg, Some(cmd), "{c}");
        }
    }
}
