use super::*;
use crate::buffer::shell_result::ShellView;
use crate::config::Config;
use crate::vault::ResolvedVault;
use httui_core::db::init_db;
use httui_core::executor::shell::{ShellChunk, ShellResponse, ShellStream};
use serde_json::json;
use tempfile::TempDir;

async fn app_with(md: &str) -> (App, TempDir, TempDir) {
    let data = TempDir::new().unwrap();
    let vault = TempDir::new().unwrap();
    std::fs::write(vault.path().join("n.md"), md).unwrap();
    let pool = init_db(data.path()).await.unwrap();
    let resolved = ResolvedVault {
        vault: vault.path().to_path_buf(),
    };
    let mut app = App::new(Config::default(), resolved, pool);
    app.open_document(std::path::PathBuf::from("n.md"), true)
        .unwrap();
    (app, data, vault)
}

fn first_block(app: &App) -> usize {
    app.document()
        .unwrap()
        .segments()
        .iter()
        .position(|s| s.is_block())
        .unwrap()
}

fn block(app: &App, idx: usize) -> BlockNode {
    match &app.document().unwrap().segments()[idx] {
        Segment::Block(b) => b.clone(),
        _ => panic!("not a block"),
    }
}

fn response(exit: Option<i32>, timed_out: bool) -> ShellResponse {
    ShellResponse {
        exit_code: exit,
        stdout: "out".into(),
        stderr: String::new(),
        raw: "out".into(),
        duration_ms: 5,
        truncated: false,
        timed_out,
        format: "text".into(),
    }
}

fn start_fake_run(app: &mut App, idx: usize) {
    app.running_query = Some(RunningQuery {
        segment_idx: idx,
        cancel: CancellationToken::new(),
        started_at: Instant::now(),
        kind: RunningKind::Run,
        cache_key: None,
        doc_key: app.active_doc_key(),
        bytes_received: 0,
        http_cache_meta: None,
    });
}

#[test]
fn the_trust_key_follows_cwd_and_command() {
    assert_eq!(trust_key(".", "ls"), trust_key(".", "ls"));
    assert_ne!(trust_key(".", "ls"), trust_key("~", "ls"));
    assert_ne!(trust_key(".", "ls"), trust_key(".", "ls -la"));
}

#[test]
fn the_summary_names_how_the_run_ended() {
    let s = |v: serde_json::Value| summary(&ShellView::of(&v));
    assert_eq!(s(json!({"exit_code": 0, "duration_ms": 9})), "exit 0 · 9ms");
    assert_eq!(
        s(json!({"timed_out": true, "duration_ms": 1})),
        "timed out · 1ms"
    );
    assert_eq!(s(json!({"cancelled": true})), "cancelled");
    assert_eq!(s(json!({})), "killed");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_empty_command_or_a_non_shell_block_does_nothing() {
    let (mut app, _d, _v) = app_with("```shell cwd=.\n\n```\n").await;
    let idx = first_block(&app);
    apply_run_shell_block(&mut app, idx);
    assert!(app.modal.is_none());
    assert_eq!(app.status_message.as_ref().unwrap().text, "empty command");
    let (mut app, _d, _v) = app_with("prose only\n").await;
    apply_run_shell_block(&mut app, 0);
    assert!(app.status_message.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_trusted_run_without_an_event_loop_reports_instead_of_hanging() {
    let (mut app, _d, _v) = app_with("```shell cwd=.\necho x\n```\n").await;
    let idx = first_block(&app);
    app.shell_trusted.insert(trust_key(".", "echo x"));
    apply_run_shell_block(&mut app, idx);
    assert!(app.running_query.is_none());
    assert!(app
        .status_message
        .as_ref()
        .unwrap()
        .text
        .contains("no event sender"));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unresolvable_ref_fails_the_block_before_spawning() {
    let (mut app, _d, _v) = app_with("```shell cwd=.\necho {{nope.output}}\n```\n").await;
    let idx = first_block(&app);
    app.shell_trusted
        .insert(trust_key(".", "echo {{nope.output}}"));
    apply_run_shell_block(&mut app, idx);
    assert!(matches!(block(&app, idx).state, ExecutionState::Error(_)));
    assert!(app.running_query.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_var_ref_without_an_active_env_names_the_env_picker() {
    let hint = "no environment is active (Alt-E picks one)";
    let (mut app, _d, _v) = app_with("```shell cwd=.\necho {{NAME}}\n```\n").await;
    let idx = first_block(&app);
    app.shell_trusted.insert(trust_key(".", "echo {{NAME}}"));
    apply_run_shell_block(&mut app, idx);
    let msg = app.status_message.as_ref().unwrap().text.clone();
    assert!(msg.starts_with("`NAME` is not"), "{msg}");
    assert!(msg.ends_with(hint), "{msg}");

    let (mut app, _d, _v) = app_with("```shell cwd={{ROOT}}\necho x\n```\n").await;
    let idx = first_block(&app);
    app.shell_trusted.insert(trust_key("{{ROOT}}", "echo x"));
    apply_run_shell_block(&mut app, idx);
    assert!(matches!(
        block(&app, idx).state,
        ExecutionState::Error(ref m) if m.starts_with("`ROOT` is not") && m.ends_with(hint)
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_missing_cwd_points_at_block_settings() {
    let (mut app, _d, _v) = app_with("```shell\necho x\n```\n").await;
    let idx = first_block(&app);
    apply_run_shell_block(&mut app, idx);
    assert!(app.modal.is_none(), "no prompt without a cwd");
    assert_eq!(
        block(&app, idx).state,
        ExecutionState::Error("cwd= is required — set it in block settings (Alt-,)".into())
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn confirm_and_cancel_ignore_other_prompts() {
    let (mut app, _d, _v) = app_with("```shell cwd=.\necho x\n```\n").await;
    app.modal = Some(crate::modal::Modal::ConfirmPrompt(
        crate::app::ConfirmPromptState {
            title: "other".into(),
            body: String::new(),
            on_confirm: crate::input::action::Action::ConfirmDbRun,
            on_cancel: crate::input::action::Action::CancelDbRun,
            payload: crate::app::ConfirmPayload::DbSegment(0),
        },
    ));
    apply_confirm_shell_run(&mut app);
    assert!(matches!(
        app.modal,
        Some(crate::modal::Modal::ConfirmPrompt(_))
    ));
    assert!(app.shell_trusted.is_empty());
    apply_cancel_shell_run(&mut app);
    assert!(app.modal.is_none());
    app.modal = Some(crate::modal::Modal::Help(Default::default()));
    apply_confirm_shell_run(&mut app);
    assert!(matches!(app.modal, Some(crate::modal::Modal::Help(_))));
}

#[tokio::test(flavor = "multi_thread")]
async fn results_fold_into_the_running_block() {
    let (mut app, _d, _v) = app_with("```shell cwd=.\necho x\n```\n").await;
    let idx = first_block(&app);

    // A chunk for a block that isn't running is dropped.
    let chunk = ShellChunk {
        stream: ShellStream::Stdout,
        text: "x".into(),
    };
    handle_shell_block_chunk(&mut app, idx, chunk.clone());
    assert!(block(&app, idx).cached_result.is_none());

    start_fake_run(&mut app, idx);
    handle_shell_block_chunk(&mut app, idx, chunk);
    let partial = block(&app, idx).cached_result.unwrap();
    assert_eq!(ShellView::of(&partial).stdout, "x");

    handle_shell_block_result(&mut app, idx, Ok(response(Some(0), false)));
    assert_eq!(block(&app, idx).state, ExecutionState::Success);
    assert!(app
        .status_message
        .as_ref()
        .unwrap()
        .text
        .starts_with("exit 0"));

    start_fake_run(&mut app, idx);
    handle_shell_block_result(&mut app, idx, Ok(response(None, true)));
    assert!(matches!(
        block(&app, idx).state,
        ExecutionState::Error(ref m) if m.starts_with("timed out")
    ));

    start_fake_run(&mut app, idx);
    handle_shell_block_result(&mut app, idx, Err("cwd not found: /x".into()));
    let b = block(&app, idx);
    assert!(b.cached_result.is_none());
    assert_eq!(b.state, ExecutionState::Error("cwd not found: /x".into()));
}

#[tokio::test(flavor = "multi_thread")]
async fn secrets_of_the_active_env_are_collected_for_masking() {
    let (app, _d, vault) = app_with("```shell cwd=.\necho x\n```\n").await;
    std::fs::create_dir_all(vault.path().join("envs")).unwrap();
    std::fs::write(
        vault.path().join("envs/local.toml"),
        "[vars]\nPLAIN = \"p\"\n\n[secrets]\nTOKEN = \"{{keychain:x}}\"\n",
    )
    .unwrap();
    app.environments_store
        .set_active_env(Some("local"))
        .await
        .unwrap();
    let mut env = HashMap::new();
    env.insert("PLAIN".to_string(), "p".to_string());
    env.insert("TOKEN".to_string(), "s3cret-value".to_string());
    assert_eq!(secret_values(&app, &env), vec!["s3cret-value".to_string()]);
}
