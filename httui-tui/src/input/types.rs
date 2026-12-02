// coverage:exclude file — legacy vim engine relocated by tui-V1/Fase1
// (behavior-identical, suite-proven); coverage tracked in
// docs-llm/tui-v2/vim-coverage-debt.md (2026-05-19), paid by dedicated épico.
//! Pure input vocabulary — motions, operators, text objects and the
//! line-edit action set. Mechanically moved out of `vim/parser.rs`
//! (tui-v2 vertical 1, fase 1 p1) with no logic change.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Motion {
    Left,
    Right,
    Up,
    Down,
    LineStart,
    FirstNonBlank,
    LineEnd,
    WordForward,
    WordBackward,
    WordEnd,
    DocStart,
    DocEnd,
    GotoLine(usize),
    HalfPageDown,
    HalfPageUp,
    /// `f<c>` — jump to the next occurrence of `<c>` on the current line.
    /// Inclusive: `df<c>` deletes through `<c>`.
    FindForward(char),
    /// `F<c>` — jump to the previous occurrence on the current line.
    FindBackward(char),
    /// `t<c>` — jump to the position immediately before the next `<c>`.
    /// Inclusive: `dt<c>` deletes up to but not including `<c>`.
    TillForward(char),
    /// `T<c>` — jump to the position immediately after the previous `<c>`.
    TillBackward(char),
    /// `'<m>` (linewise, first non-blank) / `` `<m> `` (exact) — jump
    /// to a mark. Resolved by the caller, which owns the marks.
    Mark {
        name: char,
        linewise: bool,
    },
    /// `W` / `B` / `E` / `gE` — `w` / `b` / `e` / `ge` over WORDs
    /// (runs of non-blank chars).
    BigWordForward,
    BigWordBackward,
    BigWordEnd,
    BigWordEndBackward,
    /// `ge` — back to the end of the previous word.
    WordEndBackward,
    /// `}` / `{` — next / previous paragraph boundary (blank line).
    ParagraphForward,
    ParagraphBackward,
    /// `)` / `(` — next / previous sentence start.
    SentenceForward,
    SentenceBackward,
    /// `%` — the bracket matching the first one at or after the
    /// cursor on its line.
    MatchPair,
    /// `{N}%` — the line N percent into the document.
    Percent,
    /// `H` / `M` / `L` — first / middle / last line on screen.
    ScreenTop,
    ScreenMiddle,
    ScreenBottom,
    /// `+` / `<CR>` and `-` — first non-blank `count` lines down / up.
    NextLineStart,
    PrevLineStart,
    /// `_` — first non-blank `count - 1` lines down.
    LineFirstNonBlank,
    /// `g_` — last non-blank char `count - 1` lines down.
    LastNonBlank,
    /// `|` — screen column `count`.
    Column,
    /// `<BS>` / `<Space>` — one char left / right, wrapping lines.
    LeftWrap,
    RightWrap,
    /// `n` / `N` as a motion (`dn`, `d/pat<CR>`): the next match of
    /// the last search, in its direction or reversed.
    SearchNext {
        reverse: bool,
    },
}

impl Motion {
    /// Reverse a find/till for `,` (repeat in opposite direction).
    /// Returns `None` for non-find motions.
    pub fn reverse_find(self) -> Option<Motion> {
        Some(match self {
            Motion::FindForward(c) => Motion::FindBackward(c),
            Motion::FindBackward(c) => Motion::FindForward(c),
            Motion::TillForward(c) => Motion::TillBackward(c),
            Motion::TillBackward(c) => Motion::TillForward(c),
            _ => return None,
        })
    }

    pub fn is_find(self) -> bool {
        matches!(
            self,
            Motion::FindForward(_)
                | Motion::FindBackward(_)
                | Motion::TillForward(_)
                | Motion::TillBackward(_)
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InsertPos {
    Current,
    After,
    LineStart,
    LineEnd,
    LineAbove,
    LineBelow,
}

/// Vim's motion classes. Determines how an operator turns the post-motion
/// cursor into a deletion range:
/// - `Exclusive`: range is `[min, max)` — `dw`, `d0`, `dh`, …
/// - `Inclusive`: range is `[min, max + 1)` — `d$`, `de`, `df<c>`, …
///   (`F` / `T` look backward and are exclusive, like vim)
/// - `Linewise`: operates on whole lines — `dj`, `dk`, `dG`, `dgg`, …
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MotionClass {
    Exclusive,
    Inclusive,
    Linewise,
}

impl Motion {
    pub fn class(self) -> MotionClass {
        match self {
            Motion::Left
            | Motion::Right
            | Motion::LineStart
            | Motion::FirstNonBlank
            | Motion::WordForward
            | Motion::WordBackward
            | Motion::BigWordForward
            | Motion::BigWordBackward
            | Motion::ParagraphForward
            | Motion::ParagraphBackward
            | Motion::SentenceForward
            | Motion::SentenceBackward
            | Motion::Column
            | Motion::LeftWrap
            | Motion::RightWrap
            | Motion::SearchNext { .. } => MotionClass::Exclusive,
            Motion::FindBackward(_) | Motion::TillBackward(_) => MotionClass::Exclusive,
            Motion::LineEnd
            | Motion::WordEnd
            | Motion::BigWordEnd
            | Motion::WordEndBackward
            | Motion::BigWordEndBackward
            | Motion::MatchPair
            | Motion::LastNonBlank
            | Motion::FindForward(_)
            | Motion::TillForward(_) => MotionClass::Inclusive,
            Motion::Mark { linewise: true, .. } => MotionClass::Linewise,
            Motion::Mark {
                linewise: false, ..
            } => MotionClass::Exclusive,
            Motion::Up
            | Motion::Down
            | Motion::HalfPageDown
            | Motion::HalfPageUp
            | Motion::DocStart
            | Motion::DocEnd
            | Motion::GotoLine(_)
            | Motion::Percent
            | Motion::ScreenTop
            | Motion::ScreenMiddle
            | Motion::ScreenBottom
            | Motion::NextLineStart
            | Motion::PrevLineStart
            | Motion::LineFirstNonBlank => MotionClass::Linewise,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operator {
    Delete,
    Change,
    Yank,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PastePos {
    /// `p` — after cursor (charwise) or below current line (linewise).
    After,
    /// `P` — at cursor (charwise) or above current line (linewise).
    Before,
}

/// Text-object kinds supported in round 3.
///
/// `around == true` matches `a<x>` (includes delimiters / trailing
/// whitespace); `around == false` matches `i<x>` (just the inner text).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextObject {
    /// `iw` / `aw` — run of word-class chars under the cursor.
    Word { around: bool },
    /// `i"` / `a"` / `i'` / `a'` / `` i` `` / `` a` `` — string between
    /// matching delimiters on the same line.
    Quote { delim: char, around: bool },
    /// `i(` / `a(` (also `b`), `i{` / `a{` (also `B`), `i[` / `a[`,
    /// `i<` / `a<` — text between balanced bracket pairs (nested).
    Pair {
        open: char,
        close: char,
        around: bool,
    },
    /// `iW` / `aW` — run of non-blank chars under the cursor.
    BigWord { around: bool },
    /// `is` / `as` — the sentence under the cursor.
    Sentence { around: bool },
    /// `ip` / `ap` — the paragraph (or blank-line run) under the
    /// cursor, linewise.
    Paragraph { around: bool },
    /// `it` / `at` — the innermost `<tag>…</tag>` around the cursor.
    Tag { around: bool },
    /// `gn` / `gN` — the match of the last search under or after
    /// (before) the cursor.
    SearchMatch { forward: bool },
}

/// Map `(around, target_char)` to a [`TextObject`]. The four target
/// chars per pair (open, close, alias) all resolve to the same object,
/// matching vim.
pub fn build_textobject(around: bool, target: char) -> Option<TextObject> {
    Some(match target {
        'w' => TextObject::Word { around },
        'W' => TextObject::BigWord { around },
        's' => TextObject::Sentence { around },
        'p' => TextObject::Paragraph { around },
        't' => TextObject::Tag { around },
        '"' | '\'' | '`' => TextObject::Quote {
            delim: target,
            around,
        },
        '(' | ')' | 'b' => TextObject::Pair {
            open: '(',
            close: ')',
            around,
        },
        '{' | '}' | 'B' => TextObject::Pair {
            open: '{',
            close: '}',
            around,
        },
        '[' | ']' => TextObject::Pair {
            open: '[',
            close: ']',
            around,
        },
        '<' | '>' => TextObject::Pair {
            open: '<',
            close: '>',
            around,
        },
        _ => return None,
    })
}

/// Edits that run outside the d / c / y operator engine. Each is one
/// undo step and one `.` repeat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditCmd {
    /// `J` (`spaces`) / `gJ` — join `count` lines (at least two).
    Join { spaces: bool },
    /// `r{char}` — replace `count` chars; `r<CR>` breaks the line.
    Replace(char),
    /// `~`, `g~`, `gu`, `gU`, `>`, `<` over a target.
    Transform(Transform, EditTarget),
    /// `Ctrl-A` / `Ctrl-X` — add / subtract `count` to the number at
    /// or after the cursor.
    Increment { down: bool },
    /// `R` — overwrite chars until `<Esc>`.
    EnterReplace,
    /// `ys` / `ds` / `cs` / visual `S`; see [`crate::vim::surround`].
    Surround(SurroundCmd),
}

/// A surround step the grammar parsed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurroundCmd {
    /// `ys` + a motion or text object and its count; the action's count
    /// is the one typed before `ys`.
    Target(EditTarget, usize),
    /// Visual `S`.
    Visual,
    /// `ds{char}`.
    Delete(char),
    /// `cs{char}`: find it; the new surrounding comes next.
    ReplaceFrom(char),
    /// The surrounding a waiting surround command reads.
    Char(char),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transform {
    ToggleCase,
    Lower,
    Upper,
    ShiftRight,
    ShiftLeft,
}

/// What a [`Transform`] covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditTarget {
    /// `count` chars from the cursor (`~`).
    Chars,
    /// `count` lines from the cursor (`g~~`, `>>`).
    Lines,
    Motion(Motion),
    TextObject(TextObject),
    /// The visual selection.
    Visual,
    /// A region the size of an earlier visual selection, from the
    /// cursor — how `.` repeats a visual edit.
    Region(Region),
}

/// Extent of a visual selection, replayed from the cursor by `.`:
/// `lines` lines; charwise, the last line ends `cols` chars after the
/// start column (one line) or at column `cols` (several lines).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Region {
    pub lines: usize,
    pub cols: usize,
    pub linewise: bool,
}

/// Where `zz` / `zt` / `zb` should park the cursor's line within
/// the pane's vertical viewport. Center is half the height; Top
/// hugs the topmost row; Bottom hugs the bottom row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollPos {
    Center,
    Top,
    Bottom,
}

/// Suffix command after the `Ctrl+W` window prefix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowCmd {
    /// `<C-w>v` — split focused pane vertically (side-by-side).
    SplitVertical,
    /// `<C-w>s` — split focused pane horizontally (top / bottom).
    SplitHorizontal,
    /// `<C-w>h` — focus the pane to the left.
    FocusLeft,
    /// `<C-w>l` — focus the pane to the right.
    FocusRight,
    /// `<C-w>k` — focus the pane above.
    FocusUp,
    /// `<C-w>j` — focus the pane below.
    FocusDown,
    /// `<C-w>w` / `<C-w><C-w>` — cycle focus through leaves.
    Cycle,
    /// `<C-w>c` / `<C-w>q` — close the focused pane (closes the tab when
    /// it was the only pane left).
    Close,
    /// `<C-w>=` — equalize all split ratios in the active tab.
    Equalize,
}

/// Abstract operations every line-edit prompt understands. Mapped to
/// concrete `Action` variants by the per-mode parser callbacks.
pub enum LineEditAction {
    Cancel,
    Execute,
    Char(char),
    Backspace,
    Delete,
    CursorLeft,
    CursorRight,
    CursorHome,
    CursorEnd,
}
