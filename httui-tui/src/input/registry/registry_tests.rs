use super::conflicts::all_conflicts;
use super::keymap::Keymap;
use super::seq::parse_seq;
use super::*;
use crate::input::types::{Motion, WindowCmd};

#[test]
fn ids_are_unique_and_snake_case() {
    let mut ids: Vec<&str> = entries().iter().map(|e| e.id).collect();
    for id in &ids {
        assert!(
            id.chars().all(|c| c.is_ascii_lowercase() || c == '_'),
            "{id} is not snake_case"
        );
    }
    let total = ids.len();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), total, "duplicate registry id");
}

#[test]
fn every_entry_is_labelled_described_and_bindable_somewhere() {
    for e in entries() {
        assert!(!e.label.is_empty() && !e.desc.is_empty(), "{}", e.id);
        assert!(!e.desc.contains('\n'), "{}: one-line description", e.id);
        assert!(e.std.is_some() || e.vim.is_some(), "{}: no profile", e.id);
        assert!(e.ctx != Ctx(0), "{}: no context", e.id);
    }
}

#[test]
fn every_default_binding_parses() {
    for e in entries() {
        for p in Profile::BOTH {
            for k in e.defaults(p).unwrap_or(&[]) {
                assert!(parse_seq(k).is_some(), "{}: `{k}` does not parse", e.id);
            }
        }
    }
}

#[test]
fn defaults_have_no_conflicts_in_either_profile() {
    let km = Keymap::defaults();
    for p in Profile::BOTH {
        let found: Vec<String> = all_conflicts(&km, p)
            .into_iter()
            .map(|(i, seq, c)| {
                format!(
                    "{} `{}` vs {}",
                    entries()[i].id,
                    seq::format_seq(&seq),
                    c.describe()
                )
            })
            .collect();
        assert!(found.is_empty(), "{p:?} default conflicts:\n{found:#?}");
    }
}

/// Every app command that had a hard-coded key before the registry.
#[test]
fn every_bindable_action_is_registered() {
    let must = [
        Action::RunBlock,
        Action::RerunLastBlock,
        Action::ExplainBlock,
        Action::OpenDbSettingsModal,
        Action::OpenBlockHistory,
        Action::OpenDbExportPicker,
        Action::CopyAsCurl,
        Action::OpenDbRowDetail,
        Action::JumpNextBlock,
        Action::JumpPrevBlock,
        Action::ResultSetNext,
        Action::ResultSetPrev,
        Action::OpenBlockTemplatePicker,
        Action::ShowRefPreview,
        Action::ToggleAppView,
        Action::BlockOtherView,
        Action::BlockOtherViewSplit,
        Action::BlocksTabNew,
        Action::BlocksTabClose,
        Action::BlocksRunFocused,
        Action::BlocksCancelRun,
        Action::BlocksPaneNextRegion,
        Action::BlocksPanePrevRegion,
        Action::BlocksPaneRowUp,
        Action::BlocksPaneRowDown,
        Action::BlocksPaneColLeft,
        Action::BlocksPaneColRight,
        Action::BlocksRegionEnterEdit,
        Action::BlocksRegionEnterEditInsert,
        Action::BlocksNextBlockMotion,
        Action::BlocksPrevBlockMotion,
        Action::BlocksResponseNextTab,
        Action::BlocksResponsePrevTab,
        Action::BlocksSaveDraft,
        Action::BlocksTableInsertRow,
        Action::BlocksTableDeleteRow,
        Action::BlocksTableToggleEnabled,
        Action::BlocksRegionCancelEdit,
        Action::TabNext,
        Action::TabPrev,
        Action::OpenTabPicker,
        Action::TreeToggle,
        Action::EnterQuickOpen,
        Action::OpenContentSearch,
        Action::OpenEnvironmentPicker,
        Action::OpenConnectionsPage,
        Action::OpenEnvsPage,
        Action::GitPanelToggle,
        Action::WriteFile,
        Action::WriteAll,
        Action::OpenHelp,
        Action::OpenSettings,
        Action::OpenVaultPicker,
        Action::ToggleEditorMode,
        Action::TriggerCompletion,
        Action::Motion(Motion::Up, 1),
        Action::SelectExtend(Motion::LineEnd),
        Action::Copy,
        Action::Undo,
        Action::Window(WindowCmd::SplitVertical),
        Action::Window(WindowCmd::SplitHorizontal),
        Action::Window(WindowCmd::FocusLeft),
        Action::Window(WindowCmd::FocusRight),
        Action::Window(WindowCmd::FocusUp),
        Action::Window(WindowCmd::FocusDown),
        Action::Window(WindowCmd::Cycle),
        Action::Window(WindowCmd::Close),
        Action::Window(WindowCmd::Equalize),
    ];
    for action in must {
        assert!(
            entries().iter().any(|e| e.action == action),
            "{action:?} has no registry entry"
        );
    }
}

#[test]
fn every_vim_g_chord_and_app_key_has_a_vim_binding() {
    for (id, key) in [
        ("tab_next", "g t"),
        ("tab_prev", "g T"),
        ("open_export_picker", "g x"),
        ("block_settings", "g s"),
        ("open_block_history", "g h"),
        ("open_environment_picker", "alt+e"),
        ("open_connections_page", "g C"),
        ("open_envs_page", "g V"),
        ("block_other_view", "g o"),
        ("block_other_view_split", "g O"),
        ("open_help", "g ?"),
        ("jump_next_block", "g ]"),
        ("jump_prev_block", "g ["),
        ("result_set_next", "g )"),
        ("result_set_prev", "g ("),
        ("open_block_template_picker", "alt+n"),
        ("rerun_last_block", "g r"),
        ("open_tab_picker", "g b"),
        ("save_all", "g W"),
        ("show_ref_preview", "K"),
        ("run_block", "alt+r"),
        ("open_db_row_detail", "enter"),
        ("blocks_next_block", "]"),
    ] {
        let e = find(id).unwrap_or_else(|| panic!("{id} missing"));
        assert!(
            e.vim.unwrap_or(&[]).contains(&key),
            "{id} should default to `{key}` in vim"
        );
    }
}

#[test]
fn categories_and_builtins_are_complete() {
    for e in entries() {
        assert!(Category::ALL.contains(&e.category), "{}", e.id);
    }
    for b in builtins() {
        assert!(Category::ALL.contains(&b.category), "{}", b.label);
        assert!(!b.why.is_empty() && !b.desc.is_empty(), "{}", b.label);
        assert!(
            !b.std.is_empty() || !b.vim.is_empty(),
            "{} lists no key",
            b.label
        );
    }
    for c in Category::ALL {
        assert!(!c.label().is_empty());
    }
}

#[test]
fn lookups_by_id_and_profile_helpers() {
    assert_eq!(find("run_block").map(|e| e.action), Some(Action::RunBlock));
    assert!(find("nope").is_none());
    assert_eq!(index_of("nope"), None);
    let i = index_of("run_block").unwrap();
    assert_eq!(entries()[i].id, "run_block");
    assert_eq!(Profile::from(EditorMode::Vim), Profile::Vim);
    assert_eq!(Profile::from(EditorMode::Standard), Profile::Standard);
    assert!(!find("move_up").unwrap().available(Profile::Vim));
    assert!(find("move_up").unwrap().available(Profile::Standard));
    let toggle = find("toggle_editor_mode").unwrap();
    assert_eq!(toggle.storage, Storage::EditorToggle);
    assert!(Ctx::ALL.intersects(Ctx::TREE));
    assert!(!Ctx::NAV.intersects(Ctx::EDIT));
    assert_eq!(Ctx::NAV.union(Ctx::EDIT), Ctx(10));
}

#[test]
fn entry_builders_compose_at_runtime() {
    let e = Entry::new("x", "X", "does x", Category::App, Ctx::EDITOR, Action::Noop)
        .std(&["alt+x"])
        .vim(&["g x"])
        .global()
        .insert_only()
        .stored(Storage::EditorToggle);
    assert!(e.global && e.insert_only);
    assert_eq!(e.storage, Storage::EditorToggle);
    assert_eq!(e.defaults(Profile::Standard), Some(&["alt+x"][..]));
    assert_eq!(e.defaults(Profile::Vim), Some(&["g x"][..]));
    let both = Entry::new("y", "Y", "does y", Category::App, Ctx::NAV, Action::Noop).both(&["y"]);
    assert_eq!(both.std, both.vim);
    assert!(!both.global && both.storage == Storage::Keymap);
    assert_eq!(Profile::Standard.label(), "Standard");
    assert_eq!(Profile::Vim.label(), "Vim");
    assert_eq!(Profile::Vim.other(), Profile::Standard);
    assert_eq!(Profile::Standard.other(), Profile::Vim);
    assert_eq!(
        Ctx::NAV.union(Ctx::TREE).labels(),
        vec!["BLOCKS nav", "file tree"]
    );
    assert_eq!(Ctx::ALL.labels().len(), 5);
}
