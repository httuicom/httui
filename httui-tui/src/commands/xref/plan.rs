//! Which blocks a run needs first, across notes. Within a note refs only
//! reach up, so a note on its own never cycles; a cross-note ref can lead
//! back, and the walk reports that loop by the (note, alias) hops it took.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::app::RunStep;
use crate::buffer::block::BlockNode;
use crate::buffer::Segment;
use crate::commands::db::{is_writing_query, prev_block_index, PREV_ALIAS};

use super::notes::{alias_not_found, find_alias};
use super::parse::parse;

const MAX_DEPENDENCY_DEPTH: usize = 50;

/// Hydrated segments of a note other than the one the run starts in.
pub(crate) type LoadNote<'a> = dyn FnMut(&Path) -> Result<Vec<Segment>, String> + 'a;

/// A block, by the note holding it (`None`: an unsaved buffer) and its
/// segment.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Node {
    note: Option<PathBuf>,
    idx: usize,
}

/// A dependency found in a block's refs.
struct Dep {
    node: Node,
    /// How the ref names it, for errors.
    alias: String,
}

/// The run of block `target` of the note `origin` (`segments`), its
/// unrun dependencies first, deepest first, each once. Dependencies in
/// another note come out as [`RunStep::Foreign`].
pub(crate) fn plan_run(
    origin: Option<&Path>,
    segments: &[Segment],
    target: usize,
    load: &mut LoadNote<'_>,
) -> Result<Vec<RunStep>, String> {
    let origin = origin.map(Path::to_path_buf);
    let mut planner = Planner {
        notes: HashMap::from([(origin.clone(), segments.to_vec())]),
        origin,
        load,
        out: Vec::new(),
        seen: HashSet::new(),
        stack: Vec::new(),
    };
    let target = Node {
        note: planner.origin.clone(),
        idx: target,
    };
    planner.walk(&target, 0)?;
    planner.out.push(RunStep::Local(target.idx));
    Ok(planner.out)
}

struct Planner<'l, 'a> {
    origin: Option<PathBuf>,
    notes: HashMap<Option<PathBuf>, Vec<Segment>>,
    load: &'l mut LoadNote<'a>,
    out: Vec<RunStep>,
    seen: HashSet<Node>,
    /// Blocks being walked, outermost first: a dependency already here
    /// closes a loop.
    stack: Vec<Node>,
}

impl Planner<'_, '_> {
    fn walk(&mut self, node: &Node, depth: usize) -> Result<(), String> {
        if depth > MAX_DEPENDENCY_DEPTH {
            return Err(format!(
                "dependency chain exceeds {MAX_DEPENDENCY_DEPTH} levels — break it up",
            ));
        }
        self.stack.push(node.clone());
        for dep in self.deps_of(node)? {
            self.visit(dep, depth)?;
        }
        self.stack.pop();
        Ok(())
    }

    fn visit(&mut self, dep: Dep, depth: usize) -> Result<(), String> {
        if let Some(at) = self.stack.iter().position(|n| *n == dep.node) {
            return Err(self.cycle(at, &dep.node));
        }
        if self.seen.contains(&dep.node) {
            return Ok(());
        }
        // A block with a saved result needs no run.
        let Some(block) = self.block(&dep.node).filter(|b| b.cached_result.is_none()) else {
            return Ok(());
        };
        let name = block.alias.clone().unwrap_or(dep.alias);
        let foreign = dep.node.note != self.origin;
        let place = match (&dep.node.note, foreign) {
            (Some(note), true) => format!(" in {}", note.display()),
            _ => String::new(),
        };
        if block.is_shell() {
            return Err(format!(
                "run `{name}`{place} first: shell blocks never run on their own"
            ));
        }
        let query = block.params.get("query").and_then(|v| v.as_str());
        if foreign && block.is_db() && query.is_some_and(is_writing_query) {
            return Err(format!(
                "run `{name}`{place} first: it writes to the database"
            ));
        }
        self.walk(&dep.node, depth + 1)?;
        if self.seen.insert(dep.node.clone()) {
            self.out.push(match dep.node.note {
                Some(note) if foreign => RunStep::Foreign { note, alias: name },
                _ => RunStep::Local(dep.node.idx),
            });
        }
        Ok(())
    }

    /// Every block `node`'s refs name, in the order its refs sort. A ref
    /// whose block can't be found is left for the resolver to report,
    /// except across notes: a missing note or alias fails the plan.
    fn deps_of(&mut self, node: &Node) -> Result<Vec<Dep>, String> {
        let Some(block) = self.block(node) else {
            return Ok(Vec::new());
        };
        let mut deps = Vec::new();
        for placeholder in httui_core::references::extract_placeholders(&block.params) {
            if let Some(cross) = parse(&placeholder) {
                let cross = cross?;
                let note = cross.note_path().to_path_buf();
                if node.note.as_deref() == Some(note.as_path()) {
                    return Err(cross.self_reference());
                }
                let segments = self.segments(&note)?;
                let idx = find_alias(segments, cross.alias)
                    .ok_or_else(|| alias_not_found(cross.alias, &note))?;
                deps.push(Dep {
                    node: Node {
                        note: Some(note),
                        idx,
                    },
                    alias: cross.alias.to_string(),
                });
                continue;
            }
            if !httui_core::references::is_block_reference(&placeholder) {
                continue;
            }
            let alias = httui_core::references::extract_alias(&placeholder)
                .unwrap_or_default()
                .trim();
            let segments = &self.notes[&node.note];
            let found = if alias == PREV_ALIAS {
                prev_block_index(segments, node.idx)
            } else {
                segments.iter().take(node.idx).position(
                    |s| matches!(s, Segment::Block(b) if !alias.is_empty() && b.alias.as_deref() == Some(alias)),
                )
            };
            if let Some(idx) = found {
                deps.push(Dep {
                    node: Node {
                        note: node.note.clone(),
                        idx,
                    },
                    alias: alias.to_string(),
                });
            }
        }
        Ok(deps)
    }

    fn segments(&mut self, note: &Path) -> Result<&[Segment], String> {
        let key = Some(note.to_path_buf());
        if !self.notes.contains_key(&key) {
            let loaded = (self.load)(note)?;
            self.notes.insert(key.clone(), loaded);
        }
        Ok(&self.notes[&key])
    }

    fn block(&self, node: &Node) -> Option<BlockNode> {
        match self.notes.get(&node.note)?.get(node.idx)? {
            Segment::Block(b) => Some(b.clone()),
            _ => None,
        }
    }

    /// `a.md/x → b.md/y → a.md/x`, from the stack entry `at` back to it.
    fn cycle(&self, at: usize, back: &Node) -> String {
        let hops: Vec<String> = self.stack[at..]
            .iter()
            .chain(std::iter::once(back))
            .map(|n| self.label(n))
            .collect();
        format!("circular reference: {}", hops.join(" → "))
    }

    /// Every hop of a loop was reached through an alias in a saved note.
    fn label(&self, node: &Node) -> String {
        let alias = self.block(node).and_then(|b| b.alias).unwrap_or_default();
        let note = node.note.as_deref().unwrap_or(Path::new(""));
        format!("{}/{alias}", note.display())
    }
}

#[cfg(test)]
#[path = "plan_tests.rs"]
mod tests;
