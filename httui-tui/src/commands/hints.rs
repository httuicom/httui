//! Block-run errors the user fixes with a chord name that chord, in the
//! active input profile: vim chords are fixed, standard ones come from
//! `[keymap]` so a remap shows up.
//!
//! The ref hint matches the resolver's message by its tail (shared via
//! `NOT_ALIAS_OR_ENV`) so `resolve_one_ref` stays a pure function of the
//! document and the variables.

use crate::app::App;
use crate::commands::db::NOT_ALIAS_OR_ENV;
use crate::config::EditorMode;

/// `vim` in vim mode, else the chord bound to the `[keymap]` action.
pub(crate) fn chord(app: &App, vim: &'static str, action: &'static str) -> String {
    if app.config.editor.mode == EditorMode::Vim {
        vim.to_string()
    } else {
        crate::ui::blocks_hints::bound_key(app, action)
    }
}

/// With no environment active every `{{KEY}}` misses, so a ref that
/// matched neither a block nor a variable points at the env picker.
/// Any other message passes through untouched.
pub(crate) fn missing_ref(app: &App, msg: String) -> String {
    if !msg.ends_with(NOT_ALIAS_OR_ENV) || has_active_env(app) {
        return msg;
    }
    let key = chord(app, "gE", "open_environment_picker");
    format!("{msg} — no environment is active ({key} picks one)")
}

/// A shell block runs nowhere until it has a `cwd=`.
pub(crate) fn missing_cwd(app: &App) -> String {
    let key = chord(app, "gs", "open_settings");
    format!("cwd= is required — set it in block settings ({key})")
}

/// Asks the store the run paths load variables from, so the hint agrees
/// with the lookup that just missed (`App::active_env_name` is a display
/// cache). A failed lookup counts as active: the hint never claims what
/// it can't tell.
fn has_active_env(app: &App) -> bool {
    let store = app.environments_store.clone();
    let active = tokio::task::block_in_place(|| {
        tokio::runtime::Handle::current().block_on(async move { store.active_env().await })
    });
    !matches!(active, Ok(None))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::vault::ResolvedVault;
    use httui_core::db::init_db;
    use tempfile::TempDir;

    const MISS: &str = "`BASE` is not a block alias above or an env var";

    async fn make_app(mode: EditorMode, active_env: bool) -> (App, TempDir, TempDir) {
        let data = TempDir::new().unwrap();
        let vault = TempDir::new().unwrap();
        std::fs::create_dir_all(vault.path().join("envs")).unwrap();
        std::fs::write(vault.path().join("envs/local.toml"), "[vars]\nX = \"1\"\n").unwrap();
        let pool = init_db(data.path()).await.unwrap();
        let resolved = ResolvedVault {
            vault: vault.path().to_path_buf(),
        };
        let mut app = App::new(Config::default(), resolved, pool);
        app.config.editor.mode = mode;
        if active_env {
            app.environments_store
                .set_active_env(Some("local"))
                .await
                .unwrap();
        }
        (app, data, vault)
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_missed_ref_without_an_active_env_names_the_picker_chord() {
        let (mut app, _d, _v) = make_app(EditorMode::Standard, false).await;
        assert_eq!(
            missing_ref(&app, MISS.into()),
            format!("{MISS} — no environment is active (Alt-E picks one)")
        );
        app.config
            .keymap
            .set("open_environment_picker", "ctrl+shift+e".into());
        assert!(missing_ref(&app, MISS.into()).ends_with("(Ctrl-Shift-E picks one)"));
        app.config.editor.mode = EditorMode::Vim;
        assert!(missing_ref(&app, MISS.into()).ends_with("(gE picks one)"));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_message_is_unchanged_with_an_active_env_or_another_error() {
        let (app, _d, _v) = make_app(EditorMode::Standard, true).await;
        assert_eq!(missing_ref(&app, MISS.into()), MISS);
        let (app, _d, _v) = make_app(EditorMode::Standard, false).await;
        let other = "block `a` hasn't run yet — execute it first";
        assert_eq!(missing_ref(&app, other.into()), other);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_cwd_hint_names_the_block_settings_chord() {
        let (mut app, _d, _v) = make_app(EditorMode::Vim, false).await;
        assert_eq!(
            missing_cwd(&app),
            "cwd= is required — set it in block settings (gs)"
        );
        app.config.editor.mode = EditorMode::Standard;
        assert!(missing_cwd(&app).ends_with("(Alt-,)"));
    }
}
