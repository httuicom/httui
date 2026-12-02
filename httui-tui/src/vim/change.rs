//! `.` repeat machinery. Tracks the last edit-producing command so the
//! dispatcher can replay it on demand.
//!
//! Insert sessions are captured as a literal string of typed chars
//! (newlines included). Backspaces during the session pop chars from
//! the buffer; backspaces past the start are not recorded — `.` after
//! `i<text><BS><BS>foo<Esc>` replays only the net inserted text.
//!
//! What lives here vs. in [`super::parser::Action`]: `Action` is the
//! immediate translation of a keystroke. `ChangeRecord` is the
//! aggregated, replay-friendly description of an entire change unit.

use crate::input::types::{EditCmd, Region};
use crate::vim::parser::{InsertPos, Motion, Operator, PastePos, TextObject};

/// One replayable edit. Constructed when a change command finishes
/// (operator returns, paste applies, or insert mode exits) and stashed
/// on [`super::state::VimState::last_change`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangeRecord {
    /// `dw`, `c$` (without insert), `y` are not recorded — yank doesn't
    /// modify. Delete-only operators land here.
    OperatorMotion(Operator, Motion, usize),
    OperatorLinewise(Operator, usize),
    OperatorTextObject(Operator, TextObject, usize),
    Paste(PastePos, usize),
    /// Plain insert session: `i…<Esc>`, `a…<Esc>`, `o…<Esc>`, etc.
    Insert {
        pos: InsertPos,
        typed: String,
        /// `3iab<Esc>` inserts `typed` three times.
        count: usize,
    },
    /// Change-then-insert: `cw…<Esc>`, `ci"…<Esc>`, `S…<Esc>`. Replays
    /// by re-applying the operator (which puts us in insert mode) and
    /// then re-typing the captured text.
    ChangeMotion {
        motion: Motion,
        op_count: usize,
        typed: String,
    },
    ChangeLinewise {
        op_count: usize,
        typed: String,
    },
    ChangeTextObject {
        textobj: TextObject,
        op_count: usize,
        typed: String,
    },
    /// `J`, `r`, `~`, `g~`, `>`, `Ctrl-A`, ... — replayed as is.
    Edit(EditCmd, usize),
    /// `R…<Esc>`: overwrite the typed text again.
    Replace(String),
    /// Visual `d` / `y`: the same extent from the cursor.
    VisualOperator(Operator, Region),
    /// Visual `c…<Esc>`.
    ChangeVisual {
        region: Region,
        typed: String,
    },
    /// `ys` / `ds` / `cs`.
    Surround(crate::vim::surround::Redo),
}

impl ChangeRecord {
    /// The same change with its count replaced — `.` with a count
    /// (`3x` then `5.` deletes five).
    pub fn with_count(self, n: usize) -> Self {
        match self {
            Self::OperatorMotion(op, m, _) => Self::OperatorMotion(op, m, n),
            Self::OperatorLinewise(op, _) => Self::OperatorLinewise(op, n),
            Self::OperatorTextObject(op, t, _) => Self::OperatorTextObject(op, t, n),
            Self::Paste(pos, _) => Self::Paste(pos, n),
            Self::Insert { pos, typed, .. } => Self::Insert {
                pos,
                typed,
                count: n,
            },
            Self::ChangeMotion { motion, typed, .. } => Self::ChangeMotion {
                motion,
                op_count: n,
                typed,
            },
            Self::ChangeLinewise { typed, .. } => Self::ChangeLinewise { op_count: n, typed },
            Self::ChangeTextObject { textobj, typed, .. } => Self::ChangeTextObject {
                textobj,
                op_count: n,
                typed,
            },
            Self::Edit(cmd, _) => Self::Edit(cmd, n),
            Self::Surround(redo) => Self::Surround(redo.with_count(n)),
            // `R` text and visual changes replay as recorded; a count
            // does not scale them.
            other @ (Self::Replace(_) | Self::VisualOperator(..) | Self::ChangeVisual { .. }) => {
                other
            }
        }
    }
}

/// Live capture of the current insert session. The dispatcher pushes
/// chars / pops on backspace as the user types; on `<Esc>` the result
/// becomes part of the new [`ChangeRecord`].
#[derive(Debug, Clone, Default)]
pub struct InsertSession {
    pub pos: Option<InsertPos>,
    /// `Some` when the insert was triggered by a change operator;
    /// determines which `ChangeRecord` variant to emit on exit.
    pub origin_op: Option<ChangeOrigin>,
    pub typed: String,
    /// Repeats of the typed text on `<Esc>` (`3iZ<Esc>` → `ZZZ`).
    pub count: usize,
    /// The session opened by inserting the line's indent; leaving with
    /// nothing typed takes that indent back out, like vim.
    pub auto_indent: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangeOrigin {
    Motion {
        motion: Motion,
        op_count: usize,
    },
    Linewise {
        op_count: usize,
    },
    TextObject {
        textobj: TextObject,
        op_count: usize,
    },
    Visual {
        region: Region,
    },
}

impl InsertSession {
    pub fn start_plain(&mut self, pos: InsertPos) {
        self.start_counted(pos, 1);
    }

    pub fn start_counted(&mut self, pos: InsertPos, count: usize) {
        self.pos = Some(pos);
        self.origin_op = None;
        self.typed.clear();
        self.count = count.max(1);
        self.auto_indent = false;
    }

    pub fn start_change(&mut self, origin: ChangeOrigin) {
        self.pos = None;
        self.origin_op = Some(origin);
        self.typed.clear();
        self.count = 1;
        self.auto_indent = false;
    }

    pub fn push_char(&mut self, c: char) {
        self.typed.push(c);
    }

    pub fn push_newline(&mut self) {
        self.typed.push('\n');
    }

    pub fn pop_char(&mut self) {
        self.typed.pop();
    }

    pub fn finish(&mut self) -> Option<ChangeRecord> {
        let typed = std::mem::take(&mut self.typed);
        if let Some(origin) = self.origin_op.take() {
            self.pos = None;
            return Some(match origin {
                ChangeOrigin::Motion { motion, op_count } => ChangeRecord::ChangeMotion {
                    motion,
                    op_count,
                    typed,
                },
                ChangeOrigin::Linewise { op_count } => {
                    ChangeRecord::ChangeLinewise { op_count, typed }
                }
                ChangeOrigin::TextObject { textobj, op_count } => ChangeRecord::ChangeTextObject {
                    textobj,
                    op_count,
                    typed,
                },
                ChangeOrigin::Visual { region } => ChangeRecord::ChangeVisual { region, typed },
            });
        }
        let pos = self.pos.take()?;
        Some(ChangeRecord::Insert {
            pos,
            typed,
            count: self.count.max(1),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn with_count_replaces_every_records_count() {
        let m = Motion::WordForward;
        let t = TextObject::Word { around: false };
        let typed = String::from("x");
        let cases = [
            ChangeRecord::OperatorMotion(Operator::Delete, m, 1),
            ChangeRecord::OperatorLinewise(Operator::Delete, 1),
            ChangeRecord::OperatorTextObject(Operator::Delete, t, 1),
            ChangeRecord::Paste(PastePos::After, 1),
            ChangeRecord::Insert {
                pos: InsertPos::Current,
                typed: typed.clone(),
                count: 1,
            },
            ChangeRecord::ChangeMotion {
                motion: m,
                op_count: 1,
                typed: typed.clone(),
            },
            ChangeRecord::ChangeLinewise {
                op_count: 1,
                typed: typed.clone(),
            },
            ChangeRecord::ChangeTextObject {
                textobj: t,
                op_count: 1,
                typed,
            },
        ];
        for record in cases {
            let five = format!("{:?}", record.clone().with_count(5));
            assert!(five.contains('5'), "{five}");
        }
    }

    #[test]
    fn insert_session_records_its_count() {
        let mut s = InsertSession::default();
        s.start_counted(InsertPos::LineBelow, 3);
        s.push_char('a');
        s.push_newline();
        s.pop_char();
        assert_eq!(
            s.finish(),
            Some(ChangeRecord::Insert {
                pos: InsertPos::LineBelow,
                typed: "a".into(),
                count: 3,
            })
        );
        s.start_change(ChangeOrigin::Linewise { op_count: 2 });
        assert_eq!(
            s.finish(),
            Some(ChangeRecord::ChangeLinewise {
                op_count: 2,
                typed: String::new(),
            })
        );
        assert_eq!(s.finish(), None);
    }
}
