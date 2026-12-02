//! Surround like mini.surround with `search_method = "cover_or_next"`:
//! `ys{motion}{char}` / `yss{char}` add, `ds{char}` deletes,
//! `cs{old}{new}` replaces, visual `S{char}` adds around the selection.
//!
//! Open brackets `(` `[` `{` `<` add their parts with an inner space
//! and, when deleting or replacing, take the whitespace inside along;
//! the closing ones add and take only the brackets. `b` is any bracket
//! pair (adds `()`), `q` any quote (adds `"`), `t` a tag, `f` a
//! function call, `?` a pair typed at two prompts; any other char is
//! its own left and right part. A count before `ys` / `S` repeats the
//! parts; before `ds` / `cs` it picks the n-th surrounding outwards.

pub(crate) mod lua_pat;
pub(crate) mod plan;
pub(crate) mod search;

use crate::input::types::EditTarget;
pub use plan::{Marks, Plan};
pub use search::{Found, InputSpec};

/// What the grammar reads after a surround key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keys {
    /// After `ys`: a motion or text object (`count` came before `ys`).
    AddMotion { count: usize },
    /// After `ds`: the surrounding to delete.
    Delete { count: usize },
    /// After `cs`: the surrounding to replace.
    Replace { count: usize },
    /// A [`Job`] waits for its surrounding.
    Char,
}

/// The surrounding a delete or a replace looks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Input {
    Id(char),
    /// `?`: the parts typed at the prompts.
    Custom(String, String),
}

impl Input {
    pub fn spec(&self) -> InputSpec {
        match self {
            Input::Id(c) => InputSpec::builtin(*c),
            Input::Custom(l, r) => InputSpec::custom(l, r),
        }
    }
}

/// A prompt question.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    Tag,
    Function,
    Left,
    Right,
}

impl Ask {
    pub fn label(self) -> &'static str {
        match self {
            Ask::Tag => "Tag",
            Ask::Function => "Function name",
            Ask::Left => "Left surrounding",
            Ask::Right => "Right surrounding",
        }
    }
}

/// The parts `id` adds, or the prompts that decide them.
pub enum Output {
    Parts(String, String),
    Asks(&'static [Ask]),
}

pub fn output(id: char) -> Output {
    let parts = |l: &str, r: &str| Output::Parts(l.to_string(), r.to_string());
    match id {
        '(' => parts("( ", " )"),
        '[' => parts("[ ", " ]"),
        '{' => parts("{ ", " }"),
        '<' => parts("< ", " >"),
        ')' | 'b' => parts("(", ")"),
        ']' => parts("[", "]"),
        '}' => parts("{", "}"),
        '>' => parts("<", ">"),
        'q' => parts("\"", "\""),
        't' => Output::Asks(&[Ask::Tag]),
        'f' => Output::Asks(&[Ask::Function]),
        '?' => Output::Asks(&[Ask::Left, Ask::Right]),
        c => Output::Parts(c.to_string(), c.to_string()),
    }
}

/// The parts `id` adds once its prompts are answered.
pub fn output_from(id: char, answers: &[String]) -> (String, String) {
    let answer = |i: usize| answers.get(i).cloned().unwrap_or_default();
    match id {
        't' => {
            let tag = answer(0);
            let name: String = tag.chars().take_while(|c| !c.is_whitespace()).collect();
            (format!("<{tag}>"), format!("</{name}>"))
        }
        'f' => (format!("{}(", answer(0)), ")".to_string()),
        _ => (answer(0), answer(1)),
    }
}

/// Where an add goes: the prose run, its marks, where undoing it
/// leaves the cursor, and the run's length when it was resolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AddAt {
    pub seg: usize,
    pub marks: Marks,
    pub undo: usize,
    pub len: usize,
}

/// A surround command waiting for its surrounding or prompt answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Job {
    /// `times` repeats the parts; `redo` is the `ys` target and its
    /// count (none for a visual `S`).
    Add {
        at: AddAt,
        times: usize,
        redo: Option<(EditTarget, usize)>,
    },
    /// `cursor` / `len`: the cursor and the run's length at the search.
    Replace {
        seg: usize,
        found: Found,
        input: Input,
        count: usize,
        cursor: usize,
        len: usize,
    },
    /// `ds?`: the prompts give the surrounding to delete.
    DeleteInput { count: usize },
    /// `cs?`: the prompts give the surrounding to replace.
    ReplaceInput { count: usize },
}

/// A job at its prompts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prompting {
    pub job: Job,
    pub id: char,
    pub answers: Vec<String>,
    pub asks: Vec<Ask>,
}

/// What `.` replays. As with mini.surround's cache, a command that got
/// as far as its motion or search is repeated even when it ended there
/// (`…Ask`: the replay waits for the missing surrounding again).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Redo {
    Add {
        target: EditTarget,
        count: usize,
        left: String,
        right: String,
    },
    /// `times`: a count for the parts, `None` = the count given to `.`.
    AddAsk {
        target: EditTarget,
        count: usize,
        times: Option<usize>,
    },
    Delete {
        input: Input,
        count: usize,
    },
    DeleteAsk {
        count: Option<usize>,
    },
    Replace {
        input: Input,
        count: usize,
        left: String,
        right: String,
    },
    ReplaceAsk {
        input: Input,
        count: usize,
    },
    ReplaceAskBoth {
        count: Option<usize>,
    },
}

impl Redo {
    /// `.` with a count: it becomes the target's count; a delete or
    /// replace keeps the count it was typed with.
    pub fn with_count(self, n: usize) -> Self {
        match self {
            Redo::Add {
                target,
                left,
                right,
                ..
            } => Redo::Add {
                target,
                count: n,
                left,
                right,
            },
            Redo::AddAsk { target, times, .. } => Redo::AddAsk {
                target,
                count: n,
                times: Some(times.unwrap_or(n)),
            },
            Redo::DeleteAsk { count } => Redo::DeleteAsk {
                count: Some(count.unwrap_or(n)),
            },
            Redo::ReplaceAskBoth { count } => Redo::ReplaceAskBoth {
                count: Some(count.unwrap_or(n)),
            },
            other => other,
        }
    }

    /// What is left once a visual `S` has dropped the cached parts.
    pub fn forget_parts(self) -> Self {
        match self {
            Redo::Add { target, count, .. } | Redo::AddAsk { target, count, .. } => Redo::AddAsk {
                target,
                count,
                times: None,
            },
            Redo::Delete { .. } | Redo::DeleteAsk { .. } => Redo::DeleteAsk { count: None },
            Redo::Replace { .. } | Redo::ReplaceAsk { .. } | Redo::ReplaceAskBoth { .. } => {
                Redo::ReplaceAskBoth { count: None }
            }
        }
    }
}

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;
