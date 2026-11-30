//! Line-edit prompt key decoders — the generic `parse_lineedit_prompt`
//! plus the per-prompt wrappers (cmdline / search / tree-prompt /
//! fence-edit / tree / quick-open). Mechanically moved out of
//! `vim/parser.rs` (tui-v2 vertical 1, fase 1 p3b) with no logic change.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::input::action::Action;
use crate::input::types::LineEditAction;

/// Generic LineEdit prompt key decoder. Each prompt mode maps the
/// abstract action set to its concrete `Action` variant.
pub(crate) fn parse_lineedit_prompt<F>(key: KeyEvent, mut emit: F) -> Action
where
    F: FnMut(LineEditAction) -> Action,
{
    let KeyEvent {
        code, modifiers, ..
    } = key;
    match (modifiers, code) {
        (_, KeyCode::Esc) => emit(LineEditAction::Cancel),
        (KeyModifiers::CONTROL, KeyCode::Char('c')) => emit(LineEditAction::Cancel),
        (_, KeyCode::Enter) => emit(LineEditAction::Execute),
        (_, KeyCode::Backspace) => emit(LineEditAction::Backspace),
        (_, KeyCode::Delete) => emit(LineEditAction::Delete),
        (_, KeyCode::Left) => emit(LineEditAction::CursorLeft),
        (_, KeyCode::Right) => emit(LineEditAction::CursorRight),
        (_, KeyCode::Home) => emit(LineEditAction::CursorHome),
        (_, KeyCode::End) => emit(LineEditAction::CursorEnd),
        (KeyModifiers::CONTROL, KeyCode::Char('a')) => emit(LineEditAction::CursorHome),
        (KeyModifiers::CONTROL, KeyCode::Char('e')) => emit(LineEditAction::CursorEnd),
        (KeyModifiers::CONTROL, KeyCode::Char('b')) => emit(LineEditAction::CursorLeft),
        (KeyModifiers::CONTROL, KeyCode::Char('f')) => emit(LineEditAction::CursorRight),
        (KeyModifiers::CONTROL, KeyCode::Char('d')) => emit(LineEditAction::Delete),
        _ => match crate::input::keynorm::typed_char(key) {
            Some(c) => emit(LineEditAction::Char(c)),
            None => Action::Noop,
        },
    }
}

/// Translate one key in command-line mode (the `:` prompt).
pub fn parse_cmdline(key: KeyEvent) -> Action {
    parse_lineedit_prompt(key, |op| match op {
        LineEditAction::Cancel => Action::CmdlineCancel,
        LineEditAction::Execute => Action::CmdlineExecute,
        LineEditAction::Char(c) => Action::CmdlineChar(c),
        LineEditAction::Backspace => Action::CmdlineBackspace,
        LineEditAction::Delete => Action::CmdlineDelete,
        LineEditAction::CursorLeft => Action::CmdlineCursorLeft,
        LineEditAction::CursorRight => Action::CmdlineCursorRight,
        LineEditAction::CursorHome => Action::CmdlineCursorHome,
        LineEditAction::CursorEnd => Action::CmdlineCursorEnd,
    })
}

/// Translate one key in search mode (the `/` or `?` prompt).
pub fn parse_search(key: KeyEvent) -> Action {
    parse_lineedit_prompt(key, |op| match op {
        LineEditAction::Cancel => Action::SearchCancel,
        LineEditAction::Execute => Action::SearchExecute,
        LineEditAction::Char(c) => Action::SearchChar(c),
        LineEditAction::Backspace => Action::SearchBackspace,
        LineEditAction::Delete => Action::SearchDelete,
        LineEditAction::CursorLeft => Action::SearchCursorLeft,
        LineEditAction::CursorRight => Action::SearchCursorRight,
        LineEditAction::CursorHome => Action::SearchCursorHome,
        LineEditAction::CursorEnd => Action::SearchCursorEnd,
    })
}

/// Translate one key inside the in-tree prompt (`a`/`r`/`d` shortcuts).
/// Mirrors `parse_cmdline` shape but emits tree-prompt-specific actions.
/// Supports cursor navigation: arrows, Home/End, Delete, plus the
/// emacs-style Ctrl-A/E/B/F/D shortcuts most TUI prompts honor.
pub fn parse_tree_prompt(key: KeyEvent) -> Action {
    let KeyEvent {
        code, modifiers, ..
    } = key;
    match (modifiers, code) {
        (_, KeyCode::Esc) => Action::TreePromptCancel,
        (KeyModifiers::CONTROL, KeyCode::Char('c')) => Action::TreePromptCancel,
        (_, KeyCode::Enter) => Action::TreePromptExecute,
        (_, KeyCode::Backspace) => Action::TreePromptBackspace,
        (_, KeyCode::Delete) => Action::TreePromptDelete,
        (_, KeyCode::Left) => Action::TreePromptCursorLeft,
        (_, KeyCode::Right) => Action::TreePromptCursorRight,
        (_, KeyCode::Home) => Action::TreePromptCursorHome,
        (_, KeyCode::End) => Action::TreePromptCursorEnd,
        (KeyModifiers::CONTROL, KeyCode::Char('a')) => Action::TreePromptCursorHome,
        (KeyModifiers::CONTROL, KeyCode::Char('e')) => Action::TreePromptCursorEnd,
        (KeyModifiers::CONTROL, KeyCode::Char('b')) => Action::TreePromptCursorLeft,
        (KeyModifiers::CONTROL, KeyCode::Char('f')) => Action::TreePromptCursorRight,
        (KeyModifiers::CONTROL, KeyCode::Char('d')) => Action::TreePromptDelete,
        _ => match crate::input::keynorm::typed_char(key) {
            Some(c) => Action::TreePromptChar(c),
            None => Action::Noop,
        },
    }
}

/// Translate one key while the file-tree sidebar is focused. The
/// keymap mirrors vim's netrw / nerdtree:
///
/// - `j`/`k` (or arrows) move the selection
/// - `gg`/`G` jump to first/last entry
/// - `Enter` or `l` opens a file or expands a folder
/// - `h` collapses
/// - `R` refreshes
/// - `Tab` returns focus to the editor (sidebar stays visible)
/// - `Esc` or `Ctrl+E` does the same
pub fn parse_tree(key: KeyEvent) -> Action {
    let KeyEvent {
        code, modifiers, ..
    } = key;
    match (modifiers, code) {
        (_, KeyCode::Esc) => Action::FocusSwap,
        (KeyModifiers::CONTROL, KeyCode::Char('c')) => Action::FocusSwap,
        (KeyModifiers::CONTROL, KeyCode::Char('e')) => Action::TreeToggle,
        (_, KeyCode::Tab) => Action::FocusSwap,
        (_, KeyCode::Char('j')) | (_, KeyCode::Down) => Action::TreeSelectNext,
        (_, KeyCode::Char('k')) | (_, KeyCode::Up) => Action::TreeSelectPrev,
        (_, KeyCode::Char('G')) => Action::TreeSelectLast,
        (_, KeyCode::Char('g')) => Action::TreeSelectFirst,
        (KeyModifiers::CONTROL, KeyCode::Enter) => Action::TreeActivateNewTab,
        (_, KeyCode::Char('l')) | (_, KeyCode::Right) | (_, KeyCode::Enter) => Action::TreeActivate,
        (_, KeyCode::Char('h')) | (_, KeyCode::Left) => Action::TreeCollapse,
        (_, KeyCode::Char('R')) => Action::TreeRefresh,
        (_, KeyCode::Char('a')) => Action::TreeCreate,
        (_, KeyCode::Char('r')) => Action::TreeRename,
        (_, KeyCode::Char('d')) | (_, KeyCode::Char('D')) => Action::TreeDelete,
        _ => Action::Noop,
    }
}

/// Translate one key inside the quick-open modal. Bindings split across
/// list navigation (Up/Down, Ctrl-P/N/K/J) and the inline LineEdit
/// (Left/Right/Home/End/Delete, Ctrl-A/E/B/F/D).
pub fn parse_quickopen(key: KeyEvent) -> Action {
    let KeyEvent {
        code, modifiers, ..
    } = key;
    // List-navigation shortcuts win first — they shadow some of the
    // LineEdit bindings (e.g. Ctrl-N stays "next item", not "delete").
    let list_nav = match (modifiers, code) {
        (_, KeyCode::Up) => Some(Action::QuickOpenSelectPrev),
        (_, KeyCode::Down) => Some(Action::QuickOpenSelectNext),
        (KeyModifiers::CONTROL, KeyCode::Char('p')) => Some(Action::QuickOpenSelectPrev),
        (KeyModifiers::CONTROL, KeyCode::Char('n')) => Some(Action::QuickOpenSelectNext),
        (KeyModifiers::CONTROL, KeyCode::Char('k')) => Some(Action::QuickOpenSelectPrev),
        (KeyModifiers::CONTROL, KeyCode::Char('j')) => Some(Action::QuickOpenSelectNext),
        _ => None,
    };
    if let Some(action) = list_nav {
        return action;
    }
    parse_lineedit_prompt(key, |op| match op {
        LineEditAction::Cancel => Action::QuickOpenCancel,
        LineEditAction::Execute => Action::QuickOpenExecute,
        LineEditAction::Char(c) => Action::QuickOpenChar(c),
        LineEditAction::Backspace => Action::QuickOpenBackspace,
        LineEditAction::Delete => Action::QuickOpenDelete,
        LineEditAction::CursorLeft => Action::QuickOpenCursorLeft,
        LineEditAction::CursorRight => Action::QuickOpenCursorRight,
        LineEditAction::CursorHome => Action::QuickOpenCursorHome,
        LineEditAction::CursorEnd => Action::QuickOpenCursorEnd,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn ctrl(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
    }

    fn with(c: char, mods: KeyModifiers) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), mods)
    }

    /// The keys of the shared line-edit grammar, paired with the
    /// abstract op each one decodes to (see [`decode`]).
    fn grammar() -> Vec<(KeyEvent, &'static str)> {
        vec![
            (k(KeyCode::Esc), "cancel"),
            (ctrl('c'), "cancel"),
            (k(KeyCode::Enter), "execute"),
            (k(KeyCode::Backspace), "backspace"),
            (k(KeyCode::Delete), "delete"),
            (ctrl('d'), "delete"),
            (k(KeyCode::Left), "left"),
            (ctrl('b'), "left"),
            (k(KeyCode::Right), "right"),
            (ctrl('f'), "right"),
            (k(KeyCode::Home), "home"),
            (ctrl('a'), "home"),
            (k(KeyCode::End), "end"),
            (ctrl('e'), "end"),
            (k(KeyCode::Char('x')), "char x"),
            (with('X', KeyModifiers::SHIFT), "char X"),
        ]
    }

    fn decode(key: KeyEvent) -> Option<String> {
        let mut got = None;
        parse_lineedit_prompt(key, |op| {
            got = Some(match op {
                LineEditAction::Cancel => "cancel".to_string(),
                LineEditAction::Execute => "execute".to_string(),
                LineEditAction::Char(c) => format!("char {c}"),
                LineEditAction::Backspace => "backspace".to_string(),
                LineEditAction::Delete => "delete".to_string(),
                LineEditAction::CursorLeft => "left".to_string(),
                LineEditAction::CursorRight => "right".to_string(),
                LineEditAction::CursorHome => "home".to_string(),
                LineEditAction::CursorEnd => "end".to_string(),
            });
            Action::Noop
        });
        got
    }

    #[test]
    fn generic_prompt_decodes_every_grammar_key() {
        for (key, op) in grammar() {
            assert_eq!(decode(key).as_deref(), Some(op), "{key:?}");
        }
        assert_eq!(decode(k(KeyCode::F(5))), None);
        assert_eq!(decode(ctrl('z')), None);
    }

    #[test]
    fn chord_chars_are_never_typed_into_a_prompt() {
        for mods in [
            KeyModifiers::ALT,
            KeyModifiers::ALT | KeyModifiers::SHIFT,
            KeyModifiers::SUPER,
        ] {
            let key = with('q', mods);
            assert_eq!(decode(key), None, "{mods:?}");
            assert_eq!(parse_cmdline(key), Action::Noop);
            assert_eq!(parse_search(key), Action::Noop);
            assert_eq!(parse_quickopen(key), Action::Noop);
            assert_eq!(parse_tree_prompt(key), Action::Noop);
        }
    }

    #[test]
    fn cmdline_search_and_quickopen_map_every_op() {
        let cmd = [
            Action::CmdlineCancel,
            Action::CmdlineCancel,
            Action::CmdlineExecute,
            Action::CmdlineBackspace,
            Action::CmdlineDelete,
            Action::CmdlineDelete,
            Action::CmdlineCursorLeft,
            Action::CmdlineCursorLeft,
            Action::CmdlineCursorRight,
            Action::CmdlineCursorRight,
            Action::CmdlineCursorHome,
            Action::CmdlineCursorHome,
            Action::CmdlineCursorEnd,
            Action::CmdlineCursorEnd,
            Action::CmdlineChar('x'),
            Action::CmdlineChar('X'),
        ];
        let search = [
            Action::SearchCancel,
            Action::SearchCancel,
            Action::SearchExecute,
            Action::SearchBackspace,
            Action::SearchDelete,
            Action::SearchDelete,
            Action::SearchCursorLeft,
            Action::SearchCursorLeft,
            Action::SearchCursorRight,
            Action::SearchCursorRight,
            Action::SearchCursorHome,
            Action::SearchCursorHome,
            Action::SearchCursorEnd,
            Action::SearchCursorEnd,
            Action::SearchChar('x'),
            Action::SearchChar('X'),
        ];
        let quick = [
            Action::QuickOpenCancel,
            Action::QuickOpenCancel,
            Action::QuickOpenExecute,
            Action::QuickOpenBackspace,
            Action::QuickOpenDelete,
            Action::QuickOpenDelete,
            Action::QuickOpenCursorLeft,
            Action::QuickOpenCursorLeft,
            Action::QuickOpenCursorRight,
            Action::QuickOpenCursorRight,
            Action::QuickOpenCursorHome,
            Action::QuickOpenCursorHome,
            Action::QuickOpenCursorEnd,
            Action::QuickOpenCursorEnd,
            Action::QuickOpenChar('x'),
            Action::QuickOpenChar('X'),
        ];
        for (i, (key, _)) in grammar().into_iter().enumerate() {
            assert_eq!(parse_cmdline(key), cmd[i], "{key:?}");
            assert_eq!(parse_search(key), search[i], "{key:?}");
            assert_eq!(parse_quickopen(key), quick[i], "{key:?}");
        }
    }

    #[test]
    fn quickopen_list_navigation_wins_over_line_editing() {
        assert_eq!(parse_quickopen(k(KeyCode::Up)), Action::QuickOpenSelectPrev);
        assert_eq!(
            parse_quickopen(k(KeyCode::Down)),
            Action::QuickOpenSelectNext
        );
        assert_eq!(parse_quickopen(ctrl('p')), Action::QuickOpenSelectPrev);
        assert_eq!(parse_quickopen(ctrl('n')), Action::QuickOpenSelectNext);
        assert_eq!(parse_quickopen(ctrl('k')), Action::QuickOpenSelectPrev);
        assert_eq!(parse_quickopen(ctrl('j')), Action::QuickOpenSelectNext);
    }

    #[test]
    fn tree_prompt_decodes_every_key() {
        let cases = [
            (k(KeyCode::Esc), Action::TreePromptCancel),
            (ctrl('c'), Action::TreePromptCancel),
            (k(KeyCode::Enter), Action::TreePromptExecute),
            (k(KeyCode::Backspace), Action::TreePromptBackspace),
            (k(KeyCode::Delete), Action::TreePromptDelete),
            (ctrl('d'), Action::TreePromptDelete),
            (k(KeyCode::Left), Action::TreePromptCursorLeft),
            (ctrl('b'), Action::TreePromptCursorLeft),
            (k(KeyCode::Right), Action::TreePromptCursorRight),
            (ctrl('f'), Action::TreePromptCursorRight),
            (k(KeyCode::Home), Action::TreePromptCursorHome),
            (ctrl('a'), Action::TreePromptCursorHome),
            (k(KeyCode::End), Action::TreePromptCursorEnd),
            (ctrl('e'), Action::TreePromptCursorEnd),
            (k(KeyCode::Char('n')), Action::TreePromptChar('n')),
            (with('N', KeyModifiers::SHIFT), Action::TreePromptChar('N')),
            (ctrl('z'), Action::Noop),
        ];
        for (key, want) in cases {
            assert_eq!(parse_tree_prompt(key), want, "{key:?}");
        }
    }

    #[test]
    fn tree_decodes_navigation_and_file_ops() {
        let cases = [
            (k(KeyCode::Esc), Action::FocusSwap),
            (ctrl('c'), Action::FocusSwap),
            (ctrl('e'), Action::TreeToggle),
            (k(KeyCode::Tab), Action::FocusSwap),
            (k(KeyCode::Down), Action::TreeSelectNext),
            (k(KeyCode::Up), Action::TreeSelectPrev),
            (
                KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL),
                Action::TreeActivateNewTab,
            ),
            (k(KeyCode::Right), Action::TreeActivate),
            (k(KeyCode::Left), Action::TreeCollapse),
            (k(KeyCode::F(2)), Action::Noop),
        ];
        for (key, want) in cases {
            assert_eq!(parse_tree(key), want, "{key:?}");
        }
    }
}
