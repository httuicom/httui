//! Planning a run's dependencies: within a note (above-only refs, as
//! before notes could name each other) and across notes.

use std::collections::HashMap;
use std::path::Path;

use super::*;
use crate::buffer::Document;

/// The local dependencies `plan_run` puts before `target`, for a note
/// that names no other.
fn local_deps(segments: &[Segment], target: usize) -> Result<Vec<usize>, String> {
    let mut load = |note: &Path| -> Result<Vec<Segment>, String> {
        Err(format!("unexpected load of {}", note.display()))
    };
    let mut steps = plan_run(None, segments, target, &mut load)?;
    assert_eq!(
        steps.pop(),
        Some(RunStep::Local(target)),
        "target runs last"
    );
    Ok(steps
        .into_iter()
        .map(|s| match s {
            RunStep::Local(i) => i,
            other => panic!("unexpected {other:?}"),
        })
        .collect())
}

fn doc_from(md: &str) -> Document {
    Document::from_markdown(md).expect("parse")
}

fn block_idxs(d: &Document) -> Vec<usize> {
    d.segments()
        .iter()
        .enumerate()
        .filter_map(|(i, s)| matches!(s, Segment::Block(_)).then_some(i))
        .collect()
}

fn set_cache(d: &mut Document, idx: usize, v: serde_json::Value) {
    if let Some(b) = d.block_at_mut(idx) {
        b.cached_result = Some(v);
    }
}

#[test]
fn collect_returns_empty_when_no_refs() {
    let md = "```http alias=a\nGET /x\n```\n";
    let d = doc_from(md);
    let idxs = block_idxs(&d);
    let deps = local_deps(d.segments(), idxs[0]).unwrap();
    assert!(deps.is_empty());
}

#[test]
fn collect_returns_dep_when_target_cites_uncached_upstream() {
    let md =
            "```http alias=a\nGET /upstream\n```\n\n```http alias=b\nGET /x?id={{a.response.body.id}}\n```\n";
    let d = doc_from(md);
    let idxs = block_idxs(&d);
    let deps = local_deps(d.segments(), idxs[1]).unwrap();
    assert_eq!(deps, vec![idxs[0]]);
}

#[test]
fn collect_skips_dep_already_cached() {
    // The dedup story: cached deps are not re-run.
    let md =
            "```http alias=a\nGET /upstream\n```\n\n```http alias=b\nGET /x?id={{a.response.body.id}}\n```\n";
    let mut d = doc_from(md);
    let idxs = block_idxs(&d);
    set_cache(&mut d, idxs[0], serde_json::json!({"body": {"id": 7}}));
    let deps = local_deps(d.segments(), idxs[1]).unwrap();
    assert!(deps.is_empty(), "cached dep must be skipped; got {deps:?}");
}

#[test]
fn collect_orders_transitive_deps_deepest_first() {
    // C cites B; B cites A. Running C should run A then B.
    let md = "\
```http alias=a
GET /a
```

```http alias=b
GET /b?x={{a.response.body.x}}
```

```http alias=c
GET /c?y={{b.response.body.y}}
```
";
    let d = doc_from(md);
    let idxs = block_idxs(&d);
    let deps = local_deps(d.segments(), idxs[2]).unwrap();
    assert_eq!(deps, vec![idxs[0], idxs[1]]);
}

#[test]
fn collect_dedups_shared_dep_for_diamond() {
    // D cites both B and C; both B and C cite A. A must appear
    // exactly once in D's chain.
    let md = "\
```http alias=a
GET /a
```

```http alias=b
GET /b?x={{a.response.body.x}}
```

```http alias=c
GET /c?x={{a.response.body.x}}
```

```http alias=d
GET /d?b={{b.response.body.y}}&c={{c.response.body.y}}
```
";
    let d = doc_from(md);
    let idxs = block_idxs(&d);
    let deps = local_deps(d.segments(), idxs[3]).unwrap();
    let a_count = deps.iter().filter(|i| **i == idxs[0]).count();
    assert_eq!(
        a_count, 1,
        "A must run once even for diamond; deps={deps:?}"
    );
    // A must come before both B and C.
    let a_pos = deps.iter().position(|i| *i == idxs[0]).unwrap();
    let b_pos = deps.iter().position(|i| *i == idxs[1]).unwrap();
    let c_pos = deps.iter().position(|i| *i == idxs[2]).unwrap();
    assert!(a_pos < b_pos && a_pos < c_pos);
}

#[test]
fn collect_ignores_env_var_placeholders() {
    let md = "```http alias=a\nGET /x?t={{API_TOKEN}}\n```\n";
    let d = doc_from(md);
    let idxs = block_idxs(&d);
    let deps = local_deps(d.segments(), idxs[0]).unwrap();
    assert!(deps.is_empty());
}

#[test]
fn collect_returns_empty_for_non_block_segment() {
    let md = "plain prose only\n";
    let d = doc_from(md);
    let deps = local_deps(d.segments(), 0).unwrap();
    assert!(deps.is_empty());
}

#[test]
fn collect_returns_empty_for_out_of_range_idx() {
    let md = "```http alias=a\nGET /x\n```\n";
    let d = doc_from(md);
    let deps = local_deps(d.segments(), 999).unwrap();
    assert!(deps.is_empty());
}

#[test]
fn collect_skips_dep_with_no_matching_alias() {
    let md = "```http alias=a\nGET /x?t={{ghost.response.id}}\n```\n";
    let d = doc_from(md);
    let idxs = block_idxs(&d);
    let deps = local_deps(d.segments(), idxs[0]).unwrap();
    assert!(deps.is_empty());
}

#[test]
fn prev_runs_the_closest_aliased_block_above_first() {
    let md = "\
```http alias=a
GET /a
```

```http
GET /anonymous
```

```http alias=b
GET /b?x={{$prev.body.id}}
```
";
    let d = doc_from(md);
    let idxs = block_idxs(&d);
    let deps = local_deps(d.segments(), idxs[2]).unwrap();
    assert_eq!(deps, vec![idxs[0]], "the anonymous block is skipped");
    assert!(local_deps(d.segments(), idxs[0]).unwrap().is_empty());
}

#[test]
fn prev_on_an_unrun_shell_block_names_its_alias() {
    let md =
        "```shell alias=sh cwd=.\necho 1\n```\n\n```http alias=b\nGET /b?x={{$prev.stdout}}\n```\n";
    let d = doc_from(md);
    let idxs = block_idxs(&d);
    let err = local_deps(d.segments(), idxs[1]).unwrap_err();
    assert!(err.contains("run `sh` first"), "{err}");
}

/// `md`'s segments with the blocks whose alias is in `ran` holding a
/// result.
fn note(md: &str, ran: &[&str]) -> Vec<Segment> {
    let mut d = doc_from(md);
    for idx in block_idxs(&d) {
        let alias = d.block_at(idx).and_then(|b| b.alias.clone());
        if alias.is_some_and(|a| ran.contains(&a.as_str())) {
            set_cache(&mut d, idx, serde_json::json!({ "status": 200 }));
        }
    }
    d.segments().to_vec()
}

fn idx_of(segments: &[Segment], alias: &str) -> usize {
    segments
        .iter()
        .position(|s| matches!(s, Segment::Block(b) if b.alias.as_deref() == Some(alias)))
        .unwrap()
}

/// Plan the run of `target` in `main.md` (`origin`), the vault holding
/// `others`; the plan and the notes loaded, in order.
fn plan(
    origin: &[Segment],
    target: &str,
    others: &[(&str, Vec<Segment>)],
) -> (Result<Vec<RunStep>, String>, Vec<String>) {
    let vault: HashMap<&str, &Vec<Segment>> = others.iter().map(|(p, s)| (*p, s)).collect();
    let mut loaded = Vec::new();
    let mut load = |path: &Path| {
        let key = path.to_string_lossy().into_owned();
        loaded.push(key.clone());
        vault
            .get(key.as_str())
            .map(|s| (*s).clone())
            .ok_or_else(|| format!("unknown note `{key}` — no such note in the vault"))
    };
    let target = idx_of(origin, target);
    let out = plan_run(Some(Path::new("main.md")), origin, target, &mut load);
    (out, loaded)
}

fn foreign(note: &str, alias: &str) -> RunStep {
    RunStep::Foreign {
        note: note.into(),
        alias: alias.into(),
    }
}

const USE_LOGIN: &str = "```http alias=use\nGET /me?t={{auth.md/login.response.body.token}}\n```\n";

#[test]
fn an_unrun_block_of_another_note_runs_first() {
    let main = note(USE_LOGIN, &[]);
    let auth = note("```http alias=login\nPOST /login\n```\n", &[]);
    let (out, loaded) = plan(&main, "use", &[("auth.md", auth.clone())]);
    assert_eq!(
        out.unwrap(),
        vec![
            foreign("auth.md", "login"),
            RunStep::Local(idx_of(&main, "use"))
        ]
    );
    assert_eq!(loaded, vec!["auth.md"]);

    let ran = note("```http alias=login\nPOST /login\n```\n", &["login"]);
    let (out, _) = plan(&main, "use", &[("auth.md", ran)]);
    assert_eq!(
        out.unwrap(),
        vec![RunStep::Local(idx_of(&main, "use"))],
        "a saved result needs no run"
    );
}

#[test]
fn a_foreign_block_brings_its_own_dependencies_deepest_first() {
    let main = note(USE_LOGIN, &[]);
    let auth = note(
        "```http alias=token\nGET /t\n```\n\n```http alias=login\nPOST /login?t={{token.response.body.t}}&u={{env.md/base.response.u}}\n```\n",
        &[],
    );
    let env = note("```http alias=base\nGET /base\n```\n", &[]);
    let (out, loaded) = plan(&main, "use", &[("auth.md", auth), ("env.md", env)]);
    assert_eq!(
        out.unwrap(),
        vec![
            foreign("env.md", "base"),
            foreign("auth.md", "token"),
            foreign("auth.md", "login"),
            RunStep::Local(idx_of(&main, "use")),
        ]
    );
    assert_eq!(loaded, vec!["auth.md", "env.md"], "each note loads once");
}

#[test]
fn a_dependency_shared_across_notes_runs_once() {
    let main = note(
        "```http alias=use\nGET /x?a={{a.md/x.response.v}}&b={{b.md/y.response.v}}\n```\n",
        &[],
    );
    let a = note("```http alias=x\nGET /x\n```\n", &[]);
    let b = note(
        "```http alias=y\nGET /y?x={{a.md/x.response.v}}\n```\n",
        &[],
    );
    let (out, _) = plan(&main, "use", &[("a.md", a), ("b.md", b)]);
    assert_eq!(
        out.unwrap(),
        vec![
            foreign("a.md", "x"),
            foreign("b.md", "y"),
            RunStep::Local(idx_of(&main, "use")),
        ]
    );
}

#[test]
fn a_ref_back_into_the_running_note_runs_there() {
    let main = note(
        "```http alias=seed\nGET /seed\n```\n\n```http alias=use\nGET /x?y={{b.md/y.response.v}}\n```\n",
        &[],
    );
    let b = note(
        "```http alias=y\nGET /y?s={{main.md/seed.response.id}}\n```\n",
        &[],
    );
    let (out, _) = plan(&main, "use", &[("b.md", b)]);
    assert_eq!(
        out.unwrap(),
        vec![
            RunStep::Local(idx_of(&main, "seed")),
            foreign("b.md", "y"),
            RunStep::Local(idx_of(&main, "use")),
        ]
    );
}

#[test]
fn a_loop_across_notes_names_its_hops() {
    let main = note(
        "```http alias=x\nGET /x?v={{b.md/y.response.v}}\n```\n",
        &["x"],
    );
    let b = note(
        "```http alias=y\nGET /y?v={{main.md/x.response.v}}\n```\n",
        &[],
    );
    let (out, _) = plan(&main, "x", &[("b.md", b)]);
    assert_eq!(
        out.unwrap_err(),
        "circular reference: main.md/x → b.md/y → main.md/x"
    );

    let main = note(USE_LOGIN, &[]);
    let auth = note(
        "```http alias=login\nPOST /l?c={{c.md/z.response.v}}\n```\n",
        &[],
    );
    let c = note(
        "```http alias=z\nGET /z?l={{auth.md/login.response.v}}\n```\n",
        &[],
    );
    let (out, _) = plan(&main, "use", &[("auth.md", auth), ("c.md", c)]);
    assert_eq!(
        out.unwrap_err(),
        "circular reference: auth.md/login → c.md/z → auth.md/login"
    );
}

#[test]
fn blocks_the_chain_never_runs_for_you_say_so() {
    let main = note(
        "```http alias=use\nGET /x?o={{ops.md/build.stdout}}\n```\n",
        &[],
    );
    let ops = note("```shell alias=build cwd=.\nmake\n```\n", &[]);
    let (out, _) = plan(&main, "use", &[("ops.md", ops)]);
    assert_eq!(
        out.unwrap_err(),
        "run `build` in ops.md first: shell blocks never run on their own"
    );

    let main = note(
        "```http alias=use\nGET /x?s={{db.md/seed.response.id}}\n```\n",
        &[],
    );
    let db = note(
        "```db-sqlite alias=seed connection=c\nINSERT INTO t VALUES (1)\n```\n",
        &[],
    );
    let (out, _) = plan(&main, "use", &[("db.md", db)]);
    assert_eq!(
        out.unwrap_err(),
        "run `seed` in db.md first: it writes to the database"
    );
    let read = note("```db-sqlite alias=seed connection=c\nSELECT 1\n```\n", &[]);
    let (out, _) = plan(&main, "use", &[("db.md", read)]);
    assert_eq!(out.unwrap()[0], foreign("db.md", "seed"));
}

#[test]
fn missing_notes_aliases_and_self_refs_fail_the_plan() {
    let main = note(USE_LOGIN, &[]);
    let (out, _) = plan(&main, "use", &[]);
    assert_eq!(
        out.unwrap_err(),
        "unknown note `auth.md` — no such note in the vault"
    );

    let other = note("```http alias=other\nGET /o\n```\n", &[]);
    let (out, _) = plan(&main, "use", &[("auth.md", other)]);
    assert_eq!(
        out.unwrap_err(),
        "unknown block alias `login` — auth.md declares no alias=login"
    );

    let own = note(
        "```http alias=use\nGET /x?s={{main.md/use.response.status}}\n```\n",
        &[],
    );
    let (out, _) = plan(&own, "use", &[]);
    assert_eq!(
        out.unwrap_err(),
        "`main.md` points to this note — write `{{use.response.status}}`"
    );

    let main = note(
        "```http alias=use\nGET /x?p={{a.md/$prev.body}}\n```\n",
        &[],
    );
    let (out, _) = plan(&main, "use", &[]);
    assert_eq!(out.unwrap_err(), "`$prev` takes no note path");
}

#[test]
fn an_unsaved_buffer_still_reaches_into_notes() {
    let main = note(USE_LOGIN, &[]);
    let auth = note("```http alias=login\nPOST /login\n```\n", &[]);
    let mut load = |_: &Path| Ok(auth.clone());
    let target = idx_of(&main, "use");
    let out = plan_run(None, &main, target, &mut load).unwrap();
    assert_eq!(
        out,
        vec![foreign("auth.md", "login"), RunStep::Local(target)]
    );
}
