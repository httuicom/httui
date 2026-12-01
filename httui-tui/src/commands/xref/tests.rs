//! Resolving refs into other notes: the same envelope rules as local
//! refs, against the blocks gathered from open buffers or disk.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use tempfile::TempDir;

use super::notes::NoteTargets;
use super::*;
use crate::app::App;
use crate::buffer::block::BlockNode;
use crate::buffer::{Document, Segment};
use crate::commands::db::{resolve_block_refs, resolve_one_ref};
use crate::commands::http::refs::resolve_text_refs;
use crate::config::Config;
use crate::pane::{Pane, TabState};
use crate::vault::ResolvedVault;

/// The first block of `md`, its result set to `result`.
fn block(md: &str, result: Option<Value>) -> BlockNode {
    let doc = Document::from_markdown(md).unwrap();
    let mut b = doc
        .segments()
        .iter()
        .find_map(|s| match s {
            Segment::Block(b) => Some(b.clone()),
            _ => None,
        })
        .unwrap();
    b.cached_result = result;
    b
}

fn targets() -> NoteTargets {
    let mut t = NoteTargets::default();
    t.insert(
        "notes/api/auth.md",
        "login",
        Ok(block(
            "```http alias=login\nPOST https://x/login\n```\n",
            Some(json!({ "status": 200, "body": { "token": "t-1" } })),
        )),
    );
    t.insert(
        "db.md",
        "q",
        Ok(block(
            "```db-sqlite alias=q connection=c\nSELECT 1\n```\n",
            Some(json!({
                "results": [{ "kind": "select", "columns": [], "rows": [{ "id": 9 }], "has_more": false }],
                "messages": [],
                "stats": { "elapsed_ms": 1 }
            })),
        )),
    );
    t.insert(
        "notes/ops/deploy.md",
        "build",
        Ok(block(
            "```shell alias=build cwd=.\nmake\n```\n",
            Some(json!({ "stdout": "ok\n", "exit_code": 0 })),
        )),
    );
    t.insert(
        "auth.md",
        "fresh",
        Ok(block("```http alias=fresh\nGET https://x\n```\n", None)),
    );
    t.insert(
        "gone.md",
        "a",
        Err("unknown note `gone.md` — no such note in the vault".into()),
    );
    t
}

const NOTE: &str = "```http alias=use\nGET https://x\n```\n";

/// Resolve `inner` from the only block of a note at `notes/a.md`.
fn resolve(inner: &str) -> Result<Value, String> {
    let doc = Document::from_markdown(NOTE).unwrap();
    let env = HashMap::new();
    let targets = targets();
    let scope = RefScope {
        segments: doc.segments(),
        current: 0,
        env_vars: &env,
        note: Some(Path::new("notes/a.md")),
        targets: &targets,
    };
    resolve_one_ref(&scope, inner)
}

#[test]
fn http_and_db_targets_read_through_response() {
    assert_eq!(
        resolve("notes/api/auth.md/login.response.body.token"),
        Ok(json!("t-1"))
    );
    assert_eq!(
        resolve(" notes/api/auth.md/login.response.status "),
        Ok(json!(200))
    );
    assert_eq!(
        resolve("notes/api/auth.md/login.body.token"),
        Err(
            "`{{notes/api/auth.md/login.body.token}}` needs `response`: \
             use `{{notes/api/auth.md/login.response.body.token}}`"
                .into()
        )
    );
    assert_eq!(resolve("db.md/q.response.id"), Ok(json!(9)));
    assert_eq!(resolve("db.md/q.response.0.rows.0.id"), Ok(json!(9)));
    assert!(resolve("notes/api/auth.md/login")
        .unwrap_err()
        .contains("non-scalar"));
}

#[test]
fn shell_targets_are_read_directly() {
    assert_eq!(
        resolve("notes/ops/deploy.md/build.stdout"),
        Ok(json!("ok\n"))
    );
    assert_eq!(resolve("notes/ops/deploy.md/build.exit_code"), Ok(json!(0)));
}

#[test]
fn missing_and_unrun_targets_say_where() {
    assert_eq!(
        resolve("gone.md/a.response.x"),
        Err("unknown note `gone.md` — no such note in the vault".into())
    );
    assert_eq!(
        resolve("other.md/x.response.y"),
        Err("unknown block alias `x` — other.md declares no alias=x".into())
    );
    assert_eq!(
        resolve("auth.md/fresh.response.status"),
        Err("block `fresh` in auth.md hasn't run yet — execute it first".into())
    );
    assert_eq!(
        resolve("a.md/$prev.body"),
        Err("`$prev` takes no note path".into())
    );
}

#[test]
fn a_ref_to_its_own_note_names_the_local_spelling() {
    assert_eq!(
        resolve("notes/a.md/use.response.status"),
        Err("`notes/a.md` points to this note — write `{{use.response.status}}`".into())
    );
}

#[test]
fn text_and_bind_substitution_resolve_cross_refs() {
    let doc = Document::from_markdown(NOTE).unwrap();
    let env = HashMap::new();
    let targets = targets();
    let scope = RefScope {
        segments: doc.segments(),
        current: 0,
        env_vars: &env,
        note: None,
        targets: &targets,
    };
    let text = resolve_text_refs(
        "Bearer {{notes/api/auth.md/login.response.body.token}}",
        &scope,
    );
    assert_eq!(text.as_deref(), Ok("Bearer t-1"));
    let (sql, binds) =
        resolve_block_refs(&scope, "SELECT {{notes/api/auth.md/login.response.status}}").unwrap();
    assert_eq!((sql.as_str(), binds), ("SELECT ?", vec![json!(200)]));
}

async fn app_in(vault: &TempDir) -> (App, TempDir) {
    let data = TempDir::new().unwrap();
    let pool = httui_core::db::init_db(data.path()).await.unwrap();
    let resolved = ResolvedVault {
        vault: vault.path().to_path_buf(),
    };
    let mut app = App::new(Config::default(), resolved, pool);
    app.tabs.tabs.clear();
    (app, data)
}

fn open(app: &mut App, rel: &str, md: &str) {
    let doc = Document::from_markdown(md).unwrap();
    app.tabs
        .tabs
        .push(TabState::new(Pane::new(doc, PathBuf::from(rel))));
}

const AUTH: &str = "```http alias=login\nPOST https://x/login\n```\n";
const MAIN: &str = "```http alias=me\nGET https://x/me?t={{auth.md/login.response.body.token}}&b={{ops.md/build.stdout}}&s={{main.md/me.response.status}}&g={{gone.md/a.b}}&n={{auth.md/nope.c}}\n```\n";

/// `auth.md` on disk with a saved result; `ops.md` open with an unsaved
/// block run in memory; `main.md` focused.
async fn vault_app() -> (App, TempDir, TempDir) {
    let vault = TempDir::new().unwrap();
    std::fs::write(vault.path().join("auth.md"), AUTH).unwrap();
    std::fs::write(vault.path().join("ops.md"), "on disk\n").unwrap();
    std::fs::write(vault.path().join("main.md"), MAIN).unwrap();
    let (mut app, data) = app_in(&vault).await;
    httui_core::block_results::save_block_result_with_alias(
        app.pool_manager.app_pool(),
        "auth.md",
        "an-older-hash",
        Some("login"),
        "success",
        r#"{"status":200,"body":{"token":"saved"}}"#,
        1,
        None,
    )
    .await
    .unwrap();
    open(
        &mut app,
        "ops.md",
        "```shell alias=build cwd=.\nmake\n```\n",
    );
    let ops = app.tabs.tabs[0]
        .active_leaf_mut()
        .document
        .as_mut()
        .unwrap();
    let idx = first_block(ops.segments());
    ops.block_at_mut(idx).unwrap().cached_result = Some(json!({ "stdout": "built\n" }));
    open(&mut app, "main.md", MAIN);
    app.tabs.active = 1;
    (app, vault, data)
}

fn first_block(segments: &[Segment]) -> usize {
    segments
        .iter()
        .position(|s| matches!(s, Segment::Block(_)))
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn targets_come_from_open_buffers_then_disk() {
    let (app, _v, _d) = vault_app().await;
    let doc = app.document().unwrap();
    let idx = first_block(doc.segments());
    let params = doc.block_at(idx).unwrap().params.clone();
    let t = NoteTargets::gather(&app, Some(Path::new("main.md")), &params, &HashMap::new());
    let login = t
        .get(Path::new("auth.md"), "login")
        .unwrap()
        .as_ref()
        .unwrap();
    assert_eq!(
        login.cached_result.as_ref().unwrap()["body"]["token"],
        "saved"
    );
    let build = t
        .get(Path::new("ops.md"), "build")
        .unwrap()
        .as_ref()
        .unwrap();
    assert_eq!(build.cached_result.as_ref().unwrap()["stdout"], "built\n");
    assert!(
        t.get(Path::new("main.md"), "me").is_none(),
        "own note skipped"
    );
    assert_eq!(
        t.get(Path::new("gone.md"), "a")
            .unwrap()
            .as_ref()
            .unwrap_err(),
        "unknown note `gone.md` — no such note in the vault"
    );
    assert_eq!(
        t.get(Path::new("auth.md"), "nope")
            .unwrap()
            .as_ref()
            .unwrap_err(),
        "unknown block alias `nope` — auth.md declares no alias=nope"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_run_resolves_against_the_saved_result_of_another_note() {
    let (app, _v, _d) = vault_app().await;
    let idx = first_block(app.document().unwrap().segments());
    let inputs = RefInputs::for_active(&app, idx);
    assert_eq!(inputs.note.as_deref(), Some(Path::new("main.md")));
    let scope = inputs.scope(idx);
    assert_eq!(
        resolve_one_ref(&scope, "auth.md/login.response.body.token"),
        Ok(json!("saved"))
    );
    assert_eq!(
        resolve_one_ref(&scope, "ops.md/build.stdout"),
        Ok(json!("built\n"))
    );
    assert!(resolve_one_ref(&scope, "main.md/me.response.status")
        .unwrap_err()
        .contains("points to this note"));
    // A segment that's not a block gathers nothing.
    let prose = RefInputs::for_note(&app, None, Vec::new(), 3, HashMap::new());
    assert!(prose.targets.get(Path::new("auth.md"), "login").is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn only_a_readable_file_is_a_note() {
    let vault = TempDir::new().unwrap();
    std::fs::create_dir(vault.path().join("dir.md")).unwrap();
    std::fs::write(vault.path().join("bad.md"), [0xff, 0xfe, 0x00]).unwrap();
    let (app, _d) = app_in(&vault).await;
    let none = HashMap::new();
    let err = note_segments(&app, Path::new("dir.md"), &none).unwrap_err();
    assert_eq!(err, "unknown note `dir.md` — no such note in the vault");
    let err = note_segments(&app, Path::new("bad.md"), &none).unwrap_err();
    assert!(err.starts_with("note `bad.md`: "), "{err}");
}
