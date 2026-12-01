//! The shell block end to end on a real app: the DOC card, asking before
//! the first run, a real `/bin/sh` run streamed back into the block, the
//! BLOCKS pane, editing the command and the dependency gate.

use std::path::PathBuf;
use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use httui_core::db::init_db;
use ratatui::backend::TestBackend;
use ratatui::Terminal;
use tempfile::TempDir;
use tokio::sync::mpsc::UnboundedReceiver;

use crate::app::{App, AppView, ConfirmPayload, EditField};
use crate::buffer::block::ExecutionState;
use crate::buffer::shell_result::ShellView;
use crate::buffer::{Cursor, Segment};
use crate::config::{Config, EditorMode};
use crate::event::AppEvent;
use crate::input::scope::dispatch;
use crate::vault::ResolvedVault;

const NOTE: &str = "# ops\n\n```shell alias=hi cwd=.\necho \"hi {{NAME}}\"\necho warn >&2\n```\n\n```shell alias=bare\necho x\n```\n";

async fn app_on(note: &str) -> (App, UnboundedReceiver<AppEvent>, TempDir, TempDir) {
    let data = TempDir::new().unwrap();
    let vault = TempDir::new().unwrap();
    std::fs::write(vault.path().join("ops.md"), note).unwrap();
    std::fs::create_dir_all(vault.path().join("envs")).unwrap();
    std::fs::write(
        vault.path().join("envs/local.toml"),
        "[vars]\nNAME = \"ana\"\n",
    )
    .unwrap();
    let pool = init_db(data.path()).await.unwrap();
    let resolved = ResolvedVault {
        vault: vault.path().to_path_buf(),
    };
    let mut app = App::new(Config::default(), resolved, pool);
    app.environments_store
        .set_active_env(Some("local"))
        .await
        .unwrap();
    app.config.editor.mode = EditorMode::Vim;
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    app.event_sender = Some(tx);
    app.open_document(PathBuf::from("ops.md"), true).unwrap();
    (app, rx, data, vault)
}

fn block_indices(app: &App) -> Vec<usize> {
    app.document()
        .unwrap()
        .segments()
        .iter()
        .enumerate()
        .filter_map(|(i, s)| s.is_block().then_some(i))
        .collect()
}

fn cursor_on(app: &mut App, idx: usize) {
    app.document_mut().unwrap().set_cursor(Cursor::InBlock {
        segment_idx: idx,
        offset: 0,
    });
}

fn block(app: &App, idx: usize) -> crate::buffer::block::BlockNode {
    match &app.document().unwrap().segments()[idx] {
        Segment::Block(b) => b.clone(),
        _ => panic!("not a block"),
    }
}

fn key(code: KeyCode, mods: KeyModifiers) -> KeyEvent {
    KeyEvent::new(code, mods)
}

fn screen(app: &mut App, w: u16, h: u16) -> String {
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    terminal.draw(|f| crate::ui::render(f, app)).unwrap();
    let buf = terminal.backend().buffer().clone();
    (0..h)
        .map(|y| {
            (0..w)
                .map(|x| buf[(x, y)].symbol().to_string())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Feed the run's events back into the app until the result lands.
async fn drain_run(app: &mut App, rx: &mut UnboundedReceiver<AppEvent>) {
    loop {
        let ev = tokio::time::timeout(Duration::from_secs(10), rx.recv())
            .await
            .expect("run finished in time")
            .expect("channel open");
        match ev {
            AppEvent::ShellBlockChunk { segment_idx, chunk } => {
                crate::commands::shell::handle_shell_block_chunk(app, segment_idx, chunk)
            }
            AppEvent::ShellBlockResult {
                segment_idx,
                outcome,
            } => {
                crate::commands::shell::handle_shell_block_result(app, segment_idx, outcome);
                return;
            }
            _ => {}
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_doc_card_names_the_block_and_flags_a_missing_cwd() {
    let (mut app, _rx, _d, _v) = app_on(NOTE).await;
    let text = screen(&mut app, 120, 30);
    assert!(text.contains("SH"), "{text}");
    assert!(text.contains("hi"), "{text}");
    assert!(text.contains("cwd= required"), "{text}");
    assert!(text.contains("press `r` to run"), "{text}");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_doc_card_hints_the_run_chord_of_the_input_profile() {
    let (mut app, _rx, _d, _v) = app_on(NOTE).await;
    app.config.editor.mode = EditorMode::Standard;
    let text = screen(&mut app, 120, 30);
    assert!(text.contains("press `Alt-R` to run"), "{text}");
    assert!(text.contains("Alt-R run"), "{text}");
    assert!(!text.contains("`r`") && !text.contains(" r run"), "{text}");
    app.config.keymap.set("run_block", "ctrl+e".into());
    app.keymap = crate::input::registry::keymap::Keymap::from_config(&app.config);
    let text = screen(&mut app, 120, 30);
    assert!(text.contains("press `Ctrl-E` to run"), "{text}");
}

#[tokio::test(flavor = "multi_thread")]
async fn cmd_enter_runs_the_block_in_both_profiles() {
    for mode in [EditorMode::Standard, EditorMode::Vim] {
        let (mut app, _rx, _d, _v) = app_on(NOTE).await;
        app.config.editor.mode = mode;
        let idx = block_indices(&app)[0];
        cursor_on(&mut app, idx);
        dispatch(&mut app, key(KeyCode::Enter, KeyModifiers::SUPER));
        assert!(
            matches!(app.modal, Some(crate::modal::Modal::ConfirmPrompt(_))),
            "{mode:?}: {:?}",
            app.modal
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_card_hints_cmd_enter_once_the_terminal_reports_cmd() {
    let (mut app, _rx, _d, _v) = app_on(NOTE).await;
    app.config.editor.mode = EditorMode::Standard;
    app.cmd_keys = true;
    let text = screen(&mut app, 120, 30);
    assert!(text.contains("press `Cmd-Enter` to run"), "{text}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_run_prompt_over_the_block_leaves_its_card_whole() {
    let (mut app, _rx, _d, _v) = app_on(NOTE).await;
    let idx = block_indices(&app)[0];
    cursor_on(&mut app, idx);
    // Down to the card's bottom border; the prompt opens below it.
    let card_rows = |text: &str| -> Vec<String> {
        let lines: Vec<String> = text.lines().map(str::to_string).collect();
        let end = lines.iter().position(|l| l.starts_with('╰')).unwrap();
        lines[..=end].to_vec()
    };
    let before = card_rows(&screen(&mut app, 120, 50));
    dispatch(&mut app, key(KeyCode::Char('r'), KeyModifiers::ALT));
    assert!(matches!(
        app.modal,
        Some(crate::modal::Modal::ConfirmPrompt(_))
    ));
    let under = card_rows(&screen(&mut app, 120, 50));
    assert_eq!(under, before, "same card with the prompt open");
    assert!(
        under.iter().any(|l| l.contains("```shell alias=hi cwd=.")),
        "{under:#?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn running_asks_first_then_streams_the_output_into_the_block() {
    let (mut app, mut rx, _d, _v) = app_on(NOTE).await;
    let idx = block_indices(&app)[0];
    cursor_on(&mut app, idx);
    dispatch(&mut app, key(KeyCode::Char('r'), KeyModifiers::ALT));
    let Some(crate::modal::Modal::ConfirmPrompt(prompt)) = app.modal.as_ref() else {
        panic!("expected the run prompt, got {:?}", app.modal);
    };
    assert!(matches!(prompt.payload, ConfirmPayload::ShellSegment(i) if i == idx));
    assert!(
        prompt.body.contains("echo \"hi {{NAME}}\" …"),
        "{}",
        prompt.body
    );
    dispatch(&mut app, key(KeyCode::Char('y'), KeyModifiers::NONE));
    assert!(app.modal.is_none());
    assert_eq!(block(&app, idx).state, ExecutionState::Running);
    assert!(app.running_query.is_some());
    drain_run(&mut app, &mut rx).await;

    let b = block(&app, idx);
    assert_eq!(b.state, ExecutionState::Success);
    let result = b.cached_result.clone().unwrap();
    let view = ShellView::of(&result);
    assert_eq!(
        view.stdout, "hi ana\n",
        "env ref resolved through the environment"
    );
    assert_eq!(view.stderr, "warn\n");
    assert!(app.running_query.is_none());
    let text = screen(&mut app, 120, 30);
    assert!(text.contains("Output") && text.contains("Stderr"), "{text}");
    assert!(text.contains("hi ana"), "{text}");
    assert!(text.contains("exit 0"), "{text}");

    // Trusted now: the second run goes straight through.
    dispatch(&mut app, key(KeyCode::Char('r'), KeyModifiers::ALT));
    assert!(app.modal.is_none());
    drain_run(&mut app, &mut rx).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn declining_the_prompt_or_lacking_a_cwd_does_not_run() {
    let (mut app, _rx, _d, _v) = app_on(NOTE).await;
    let blocks = block_indices(&app);
    cursor_on(&mut app, blocks[0]);
    dispatch(&mut app, key(KeyCode::Char('r'), KeyModifiers::ALT));
    dispatch(&mut app, key(KeyCode::Char('n'), KeyModifiers::NONE));
    assert!(app.modal.is_none());
    assert!(app.running_query.is_none());
    assert_eq!(block(&app, blocks[0]).state, ExecutionState::Idle);

    cursor_on(&mut app, blocks[1]);
    dispatch(&mut app, key(KeyCode::Char('r'), KeyModifiers::ALT));
    assert!(app.modal.is_none(), "no prompt without a cwd");
    assert_eq!(
        block(&app, blocks[1]).state,
        ExecutionState::Error("cwd= is required — set it in block settings (gs)".into()),
        "the vim profile names its own block-settings chord"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failing_command_keeps_its_output_and_reads_failed() {
    let note = "```shell alias=boom cwd=.\necho oops >&2; exit 3\n```\n";
    let (mut app, mut rx, _d, _v) = app_on(note).await;
    let idx = block_indices(&app)[0];
    cursor_on(&mut app, idx);
    let b = block(&app, idx);
    let key_ = crate::commands::shell::trust_key(".", b.params["command"].as_str().unwrap());
    app.shell_trusted.insert(key_);
    crate::commands::refs::start_run_chain(&mut app, idx);
    drain_run(&mut app, &mut rx).await;
    let b = block(&app, idx);
    assert!(matches!(b.state, ExecutionState::Error(ref m) if m.starts_with("exit 3")));
    let result = b.cached_result.unwrap();
    assert_eq!(ShellView::of(&result).stderr, "oops\n");
    let text = screen(&mut app, 100, 24);
    assert!(text.contains("failed") && text.contains("exit 3"), "{text}");
}

#[tokio::test(flavor = "multi_thread")]
async fn cancelling_keeps_what_was_printed() {
    let note = "```shell alias=slow cwd=.\necho started; sleep 30\n```\n";
    let (mut app, mut rx, _d, _v) = app_on(note).await;
    let idx = block_indices(&app)[0];
    cursor_on(&mut app, idx);
    app.shell_trusted.insert(crate::commands::shell::trust_key(
        ".",
        "echo started; sleep 30",
    ));
    crate::commands::refs::start_run_chain(&mut app, idx);
    // Wait for the first chunk, then cancel.
    match tokio::time::timeout(Duration::from_secs(10), rx.recv())
        .await
        .unwrap()
        .unwrap()
    {
        AppEvent::ShellBlockChunk { segment_idx, chunk } => {
            crate::commands::shell::handle_shell_block_chunk(&mut app, segment_idx, chunk);
        }
        other => panic!("unexpected {other:?}"),
    }
    let partial = block(&app, idx).cached_result.unwrap();
    assert!(ShellView::of(&partial).running);
    crate::commands::db::cancel_running_query(&mut app);
    drain_run(&mut app, &mut rx).await;
    let b = block(&app, idx);
    let result = b.cached_result.unwrap();
    let view = ShellView::of(&result);
    assert!(view.cancelled && !view.running);
    assert_eq!(view.stdout, "started\n");
    assert_eq!(b.state, ExecutionState::Error("cancelled".into()));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_shell_dependency_never_runs_on_its_own() {
    let note = "```shell alias=tok cwd=.\necho t\n```\n\n```http alias=call\nGET https://x.test/{{tok.stdout}}\n```\n";
    let (mut app, _rx, _d, _v) = app_on(note).await;
    let blocks = block_indices(&app);
    crate::commands::refs::start_run_chain(&mut app, blocks[1]);
    assert!(app.running_query.is_none());
    let status = app
        .status_message
        .as_ref()
        .map(|s| s.text.clone())
        .unwrap_or_default();
    assert!(status.contains("run `tok` first"), "{status}");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_blocks_pane_shows_command_and_output_and_edits_the_command() {
    let (mut app, mut rx, _d, _v) = app_on(NOTE).await;
    let idx = block_indices(&app)[0];
    cursor_on(&mut app, idx);
    for c in "go".chars() {
        dispatch(&mut app, key(KeyCode::Char(c), KeyModifiers::NONE));
    }
    assert_eq!(app.view(), AppView::Blocks);
    let text = screen(&mut app, 160, 30);
    assert!(
        text.contains("Command") && text.contains("Output"),
        "{text}"
    );
    assert!(text.contains("SH"), "{text}");

    app.active_pane_mut().unwrap().block_region = 1;
    assert_eq!(
        crate::input::apply::blocks_view::field_for_focus(&app),
        Some(EditField::ShellCommand)
    );
    app.active_pane_mut().unwrap().block_region = 2;
    assert_eq!(
        crate::input::apply::blocks_view::field_for_focus(&app),
        None
    );

    let b = block(&app, idx);
    app.shell_trusted.insert(crate::commands::shell::trust_key(
        ".",
        b.params["command"].as_str().unwrap(),
    ));
    crate::commands::refs::start_run_chain(&mut app, idx);
    drain_run(&mut app, &mut rx).await;
    let text = screen(&mut app, 160, 30);
    assert!(text.contains("hi ana"), "{text}");
    assert!(text.contains("Stderr 1"), "{text}");
    assert!(text.contains("exit 0"), "{text}");
}

#[tokio::test(flavor = "multi_thread")]
async fn n_in_the_sidebar_picks_a_type_and_opens_the_new_block() {
    let (mut app, _rx, _d, vault) = app_on(NOTE).await;
    let idx = block_indices(&app)[0];
    cursor_on(&mut app, idx);
    for c in "go".chars() {
        dispatch(&mut app, key(KeyCode::Char(c), KeyModifiers::NONE));
    }
    app.tree.expanded.insert("ops.md".into());
    let vault_path = app.vault_path.clone();
    app.tree.refresh(&vault_path);
    let row = app
        .tree
        .entries
        .iter()
        .position(|n| n.block.as_ref().is_some_and(|m| m.label == "hi"))
        .expect("hi row");
    app.tree.selected = row;
    app.vim.mode = crate::vim::mode::Mode::Tree;

    crate::input::apply::blocks_view::apply_blocks_view(
        &mut app,
        crate::input::action::Action::BlocksTreeNewBlock,
    );
    let Some(crate::modal::Modal::BlockTemplatePicker(state)) = app.modal.as_mut() else {
        panic!("picker expected, got {:?}", app.modal);
    };
    assert_eq!(state.target.as_ref().unwrap().rel_path, "ops.md");
    state.selected = 2;
    assert!(screen(&mut app, 120, 30).contains("New block in ops.md"));
    crate::input::apply::pickers::apply_confirm_block_template_picker(&mut app);

    let text = std::fs::read_to_string(vault.path().join("ops.md")).unwrap();
    let blocks = httui_core::blocks::parse_blocks(&text);
    let aliases: Vec<_> = blocks.iter().filter_map(|b| b.alias.as_deref()).collect();
    assert_eq!(aliases, vec!["hi", "cmd1", "bare"], "right after `hi`");
    assert_eq!(blocks[1].params["cwd"], ".");
    let pane = app.active_pane().unwrap();
    let sel = pane.block_selected.expect("new block open in the pane");
    let ws = app.blocks_workspace.as_ref().unwrap();
    let opened = &ws.index.files[sel.file_idx].blocks[sel.block_idx];
    assert_eq!(opened.alias.as_deref(), Some("cmd1"));
    assert!(app
        .status_message
        .as_ref()
        .unwrap()
        .text
        .contains("new Shell block: cmd1"));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_run_confirm_opens_by_the_block_in_the_focused_split() {
    let (mut app, _rx, _d, _v) = app_on(NOTE).await;
    let ctrl_w = |app: &mut App, c: char| {
        dispatch(app, key(KeyCode::Char('w'), KeyModifiers::CONTROL));
        dispatch(app, key(KeyCode::Char(c), KeyModifiers::NONE));
    };
    let (w, h) = (200u16, 40u16);
    let confirm_at = |app: &mut App| {
        let rows: Vec<String> = screen(app, w, h).lines().map(str::to_string).collect();
        let y = rows
            .iter()
            .position(|r| r.contains("Run shell command?"))
            .unwrap_or_else(|| panic!("no confirm:\n{}", rows.join("\n")));
        (y, rows[y].find("Run shell command?").unwrap())
    };
    // DOC, split right: the confirm sits in the right pane by the block.
    ctrl_w(&mut app, 'v');
    ctrl_w(&mut app, 'l');
    let first = block_indices(&app)[0];
    cursor_on(&mut app, first);
    dispatch(&mut app, key(KeyCode::Char('r'), KeyModifiers::NONE));
    assert!(matches!(
        app.modal,
        Some(crate::modal::Modal::ConfirmPrompt(_))
    ));
    let (_, right) = confirm_at(&mut app);
    dispatch(&mut app, key(KeyCode::Esc, KeyModifiers::NONE));
    ctrl_w(&mut app, 'h');
    cursor_on(&mut app, first);
    dispatch(&mut app, key(KeyCode::Char('r'), KeyModifiers::NONE));
    let (_, left) = confirm_at(&mut app);
    assert!(right > left + (w as usize) / 4, "right {right} left {left}");
    dispatch(&mut app, key(KeyCode::Esc, KeyModifiers::NONE));

    // BLOCKS: right under the block header.
    for c in "go".chars() {
        dispatch(&mut app, key(KeyCode::Char(c), KeyModifiers::NONE));
    }
    assert_eq!(app.view(), AppView::Blocks);
    dispatch(&mut app, key(KeyCode::Char('r'), KeyModifiers::NONE));
    let rows: Vec<String> = screen(&mut app, w, h).lines().map(str::to_string).collect();
    let (y, _) = confirm_at(&mut app);
    let header = rows
        .iter()
        .position(|r| r.contains("hi") && r.contains("SH") && r.contains("▶ Run"))
        .unwrap_or_else(|| panic!("no header:\n{}", rows.join("\n")));
    assert_eq!(y, header + 1, "{}", rows.join("\n"));
}

#[tokio::test(flavor = "multi_thread")]
async fn confirming_the_run_with_y_or_enter_runs_in_every_mode() {
    // (profile, where `r` is pressed, confirm key). A run from inside
    // the command's EDIT buffer used to ask and then do nothing.
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum From {
        Doc,
        BlocksNav,
        BlocksEdit,
    }
    let cases = [
        (EditorMode::Vim, From::BlocksEdit, KeyCode::Char('y')),
        (EditorMode::Vim, From::BlocksEdit, KeyCode::Enter),
        (EditorMode::Vim, From::BlocksNav, KeyCode::Char('y')),
        (EditorMode::Vim, From::Doc, KeyCode::Enter),
        (EditorMode::Standard, From::BlocksEdit, KeyCode::Char('y')),
        (EditorMode::Standard, From::BlocksNav, KeyCode::Enter),
        (EditorMode::Standard, From::Doc, KeyCode::Char('y')),
    ];
    for (mode, from, confirm) in cases {
        let case = format!("{mode:?} {from:?} {confirm:?}");
        let (mut app, mut rx, _d, _v) = app_on(NOTE).await;
        app.config.editor.mode = mode;
        let idx = block_indices(&app)[0];
        cursor_on(&mut app, idx);
        let alt_r = key(KeyCode::Char('r'), KeyModifiers::ALT);
        if from == From::Doc {
            dispatch(&mut app, alt_r);
        } else {
            if mode == EditorMode::Vim {
                for c in "go".chars() {
                    dispatch(&mut app, key(KeyCode::Char(c), KeyModifiers::NONE));
                }
            } else {
                dispatch(&mut app, key(KeyCode::Char('o'), KeyModifiers::ALT));
            }
            assert_eq!(app.view(), AppView::Blocks, "{case}");
            if from == From::BlocksEdit {
                // Region 1 is the command; Enter opens its buffer.
                dispatch(&mut app, key(KeyCode::Down, KeyModifiers::NONE));
                dispatch(&mut app, key(KeyCode::Enter, KeyModifiers::NONE));
                assert!(
                    app.active_pane().unwrap().block_edit.is_some(),
                    "{case}: not editing"
                );
            }
            let run = match (mode, from) {
                (EditorMode::Standard, From::BlocksEdit) => alt_r,
                _ => key(KeyCode::Char('r'), KeyModifiers::NONE),
            };
            dispatch(&mut app, run);
        }
        assert!(
            matches!(app.modal, Some(crate::modal::Modal::ConfirmPrompt(_))),
            "{case}: no prompt"
        );
        dispatch(&mut app, key(confirm, KeyModifiers::NONE));
        assert!(app.modal.is_none(), "{case}");
        tokio::time::timeout(Duration::from_secs(10), drain_run(&mut app, &mut rx))
            .await
            .unwrap_or_else(|_| panic!("{case}: never ran"));
        if from == From::BlocksEdit {
            assert!(
                app.active_pane().unwrap().block_edit.is_some(),
                "{case}: the buffer stays open"
            );
        }
    }
}
