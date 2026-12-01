//! Refs into other notes of the vault:
//! `{{notes/api/auth.md/login.response.body.token}}`.
//!
//! - `parse` splits the ref text into note, alias and path.
//! - `notes` reads a note the way a run sees it and gathers the blocks a
//!   block's refs name ([`NoteTargets`]) before resolution.
//! - `scope` is what the pure resolver reads ([`RefScope`]) and how the
//!   run paths build it ([`RefInputs`]).
//! - `plan` orders a run's unrun dependencies across notes.
//! - `run` runs another note's block headless and stores its result
//!   under that note, so the chain can go on.
//!
//! The value of a cross-note ref is the latest saved result of that
//! (note, alias), read like a local ref: `response` for HTTP and DB
//! blocks, the result itself for shell blocks.

mod notes;
mod parse;
mod plan;
mod run;
mod scope;

pub(crate) use notes::note_segments;
pub(crate) use parse::{parse, CrossRef};
pub(crate) use plan::plan_run;
pub use run::ForeignOutcome;
pub(crate) use run::{handle_foreign_result, start_foreign_run};
pub(crate) use scope::{RefInputs, RefScope};

/// Resolve a ref into another note against the targets gathered for the
/// scope.
pub(crate) fn resolve(
    scope: &RefScope<'_>,
    cross: &CrossRef<'_>,
) -> Result<serde_json::Value, String> {
    if scope.note == Some(cross.note_path()) {
        return Err(cross.self_reference());
    }
    let head = cross.head();
    let block = match scope.targets.get(cross.note_path(), cross.alias) {
        Some(Ok(block)) => block,
        Some(Err(msg)) => return Err(msg.clone()),
        None => return Err(notes::alias_not_found(cross.alias, cross.note_path())),
    };
    let cached = block.cached_result.as_ref().ok_or_else(|| {
        format!(
            "block `{}` in {} hasn't run yet — execute it first",
            cross.alias, cross.note
        )
    })?;
    crate::commands::db::resolve_named(block, cached, &head, &cross.path)
}

#[cfg(test)]
mod tests;
