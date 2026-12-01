//! Binding conflicts: two bindings of one profile that can be live in
//! the same context and where one is the other or a prefix of it (a
//! prefix makes the longer binding unreachable, or the shorter one wait
//! forever). A BLOCKS-context binding over an editor binding is not a
//! conflict — the BLOCKS pane's keys win by design while it has focus.

use super::keymap::Keymap;
use super::seq::{parse_seq, Seq};
use super::{builtins, entries, Builtin, Ctx, Entry, Profile};

/// What a binding collides with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Other {
    /// Index into [`entries`].
    Entry(usize),
    /// Index into [`builtins`].
    Builtin(usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflict {
    pub other: Other,
    /// The other side's binding.
    pub seq: Seq,
}

impl Conflict {
    /// `Label (keys)` of the other side, for the Settings detail panel.
    pub fn describe(&self) -> String {
        let keys = super::seq::format_seq(&self.seq);
        match self.other {
            Other::Entry(i) => format!("{} ({keys})", entries()[i].label),
            Other::Builtin(i) => format!("built-in {} ({keys})", builtins()[i].label),
        }
    }
}

/// One side is the other or a prefix of it.
pub fn related(a: &[super::seq::Key], b: &[super::seq::Key]) -> bool {
    let n = a.len().min(b.len());
    a[..n] == b[..n]
}

/// The binding reaches the file tree: listed there, or a `global`
/// entry's command-key binding.
fn in_tree(entry: &Entry, seq: &Seq) -> bool {
    entry.ctx.intersects(Ctx::TREE) || (entry.global && seq[0].is_command())
}

/// Contexts other than the file tree, where entries meet directly.
const NON_TREE: u8 = Ctx::ALL.0 & !Ctx::TREE.0;

fn overlap(a: &Entry, sa: &Seq, b: &Entry, sb: &Seq) -> bool {
    (a.ctx.0 & b.ctx.0 & NON_TREE) != 0 || (in_tree(a, sa) && in_tree(b, sb))
}

fn overlap_builtin(entry: &Entry, seq: &Seq, builtin: &Builtin) -> bool {
    (entry.ctx.0 & builtin.ctx.0 & NON_TREE) != 0
        || (builtin.ctx.intersects(Ctx::TREE) && in_tree(entry, seq))
}

/// Conflicts of `seq` placed on entry `idx` in `profile`, against the
/// keymap's other bindings and the built-in keys.
pub fn conflicts_for(keymap: &Keymap, profile: Profile, idx: usize, seq: &Seq) -> Vec<Conflict> {
    let entry = &entries()[idx];
    let mut out = Vec::new();
    for b in keymap.bound(profile) {
        let other = &entries()[b.entry];
        if b.entry == idx || other.action == entry.action {
            continue;
        }
        if related(seq, &b.seq) && overlap(entry, seq, other, &b.seq) {
            out.push(Conflict {
                other: Other::Entry(b.entry),
                seq: b.seq.clone(),
            });
        }
    }
    for (bi, builtin) in builtins().iter().enumerate() {
        for key in builtin.keys(profile) {
            let Some(bseq) = parse_seq(key) else {
                continue;
            };
            if related(seq, &bseq) && overlap_builtin(entry, seq, builtin) {
                out.push(Conflict {
                    other: Other::Builtin(bi),
                    seq: bseq,
                });
            }
        }
    }
    out
}

/// Every conflicting pair in `keymap` for `profile`, each reported from
/// both sides: `(entry index, its binding, conflict)`.
pub fn all_conflicts(keymap: &Keymap, profile: Profile) -> Vec<(usize, Seq, Conflict)> {
    keymap
        .bound(profile)
        .iter()
        .flat_map(|b| {
            conflicts_for(keymap, profile, b.entry, &b.seq)
                .into_iter()
                .map(move |c| (b.entry, b.seq.clone(), c))
        })
        .collect()
}

/// One line per conflicting pair of `profile`, for the startup warning
/// about a hand-edited config.
pub fn conflict_warnings(keymap: &Keymap, profile: Profile) -> Vec<String> {
    let section = match profile {
        Profile::Standard => "keymap",
        Profile::Vim => "keymap.vim",
    };
    let mut seen: Vec<(Other, Other)> = Vec::new();
    let mut out = Vec::new();
    for (idx, seq, c) in all_conflicts(keymap, profile) {
        let me = Other::Entry(idx);
        if seen.contains(&(c.other, me)) {
            continue;
        }
        seen.push((me, c.other));
        out.push(format!(
            "{section}: `{}` of {} conflicts with {}",
            super::seq::format_seq(&seq),
            entries()[idx].label,
            c.describe()
        ));
    }
    out
}

#[cfg(test)]
#[path = "conflicts_tests.rs"]
mod tests;
