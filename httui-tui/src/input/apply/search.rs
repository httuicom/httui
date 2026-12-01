//! `/` `?` prompt execution (patterns, offsets, a pending operator),
//! `n` / `N`, and `*` / `#` / `g*` / `g#`.

use crate::app::{App, StatusKind};
use crate::input::action::Action;
use crate::input::types::Motion;
use crate::vim::motions::class::{class, is_keyword};
use crate::vim::motions::flat::Flat;
use crate::vim::search::{self, Offset};

/// `<CR>` in the search prompt. An empty pattern reuses the last one
/// (`//e` with a new offset). With an operator handed to the prompt
/// (`d/pat`), the search is that operator's motion.
pub(crate) fn execute_prompt(app: &mut App, raw: &str, forward: bool) {
    let (pattern, offset) = search::split_query(raw, if forward { '/' } else { '?' });
    let pattern = if pattern.is_empty() {
        match app.vim.last_search.clone() {
            Some(p) => p,
            None => {
                app.vim.edit.search_operator = None;
                return;
            }
        }
    } else {
        pattern
    };
    app.vim.search_highlight = true;
    app.vim.last_search = Some(pattern.clone());
    app.vim.last_search_forward = forward;
    app.vim.edit.search_offset = offset;
    if let Some((op, count)) = app.vim.edit.search_operator.take() {
        let motion = Motion::SearchNext { reverse: false };
        crate::input::dispatch::apply_action(app, Action::OperatorMotion(op, motion, count), true);
        return;
    }
    jump(app, &pattern, forward, offset, None);
}

/// `n` (`reverse == false`) / `N`.
pub(crate) fn repeat(app: &mut App, reverse: bool) {
    let Some(pattern) = app.vim.last_search.clone() else {
        app.set_status(StatusKind::Error, "no previous search");
        app.vim.failed = true;
        return;
    };
    app.vim.search_highlight = true;
    let forward = app.vim.last_search_forward != reverse;
    let offset = app.vim.edit.search_offset;
    jump(app, &pattern, forward, offset, None);
}

/// `*` / `#` search the keyword under or after the cursor as a whole
/// word (`whole`), `g*` / `g#` as plain text. The search starts from
/// the word's start, so it moves to the next / previous occurrence.
pub(crate) fn search_word(app: &mut App, forward: bool, whole: bool) {
    let Some(doc) = app.document() else {
        return;
    };
    let Some(pos) = Flat::pos_of(doc) else {
        return;
    };
    let f = Flat::new(doc);
    let Some((start, word)) = word_at(&f, pos) else {
        app.set_status(StatusKind::Error, "E348: No string under cursor");
        app.vim.failed = true;
        return;
    };
    let keyword = word.chars().all(is_keyword);
    let escaped = escape(&word);
    let pattern = if whole && keyword {
        format!("\\<{escaped}\\>")
    } else {
        escaped
    };
    app.vim.search_highlight = true;
    app.vim.last_search = Some(pattern.clone());
    app.vim.last_search_forward = forward;
    app.vim.edit.search_offset = Offset::None;
    jump(app, &pattern, forward, Offset::None, Some(start));
}

/// Jump to the next match from the cursor, or from `from` (a flat
/// position) when given, leaving the start behind for `''`.
fn jump(app: &mut App, pattern: &str, forward: bool, offset: Offset, from: Option<usize>) {
    let target = app.document().and_then(|doc| {
        let pos = from.or_else(|| Flat::pos_of(doc))?;
        let f = Flat::new(doc);
        let to = search::find_from(&f, pos, pattern, forward, offset)?;
        Some(Flat::cursor(doc, f.clamp(to)))
    });
    match target {
        Some(cursor) => {
            super::marks_macros::record_jump(app);
            if let Some(doc) = app.document_mut() {
                doc.set_cursor(cursor);
            }
            app.refresh_viewport_for_cursor();
        }
        None => {
            app.set_status(
                StatusKind::Error,
                format!("E486: Pattern not found: {pattern}"),
            );
            app.vim.failed = true;
        }
    }
}

/// The keyword under or after `pos` on its line, else the run of
/// same-class non-blank chars there: its start and text.
fn word_at(f: &Flat, pos: usize) -> Option<(usize, String)> {
    let line = f.line_of(pos);
    let end = f.line_end(line);
    let run = |test: &dyn Fn(char) -> bool| -> Option<(usize, String)> {
        let first = (pos..end).find(|&p| test(f.chars[p]))?;
        let mut start = first;
        while start > f.line_start(line) && test(f.chars[start - 1]) {
            start -= 1;
        }
        let stop = (first..end).find(|&p| !test(f.chars[p])).unwrap_or(end);
        Some((start, f.chars[start..stop].iter().collect()))
    };
    run(&is_keyword).or_else(|| {
        let first = (pos..end).find(|&p| class(f.chars[p], false) != 0)?;
        let cls = class(f.chars[first], false);
        run(&|c: char| class(c, false) == cls)
    })
}

/// `word` with the chars a vim pattern treats specially escaped.
fn escape(word: &str) -> String {
    word.chars()
        .flat_map(|c| {
            let special = matches!(c, '\\' | '/' | '.' | '*' | '$' | '^' | '~' | '[' | ']');
            special.then_some('\\').into_iter().chain([c])
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_at_prefers_keywords() {
        let f = Flat::from_text("  foo.bar(x)\n-- ;;");
        assert_eq!(word_at(&f, 0), Some((2, "foo".into())));
        assert_eq!(word_at(&f, 5), Some((6, "bar".into())));
        assert_eq!(word_at(&f, 7), Some((6, "bar".into())));
        assert_eq!(word_at(&f, 13), Some((13, "--".into())));
        assert_eq!(word_at(&f, 11), Some((11, ")".into())));
        assert_eq!(word_at(&Flat::from_text("a  "), 1), None);
    }

    #[test]
    fn escape_specials() {
        assert_eq!(escape("a.b*c"), "a\\.b\\*c");
        assert_eq!(escape("plain"), "plain");
    }
}
