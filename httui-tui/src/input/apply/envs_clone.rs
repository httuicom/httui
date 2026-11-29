//! Clone-env form: open, focus, checklist edits and submit.

use crate::app::form_input;
use crate::app::{App, CloneVarRow, EditSubMode, EnvCloneFormFocus, EnvCloneFormState, StatusKind};
use crate::input::action::Action;
use crate::vim::lineedit::LineEdit;
use httui_core::vault_config::SetVarInput;

pub(crate) fn apply_clone(app: &mut App, action: Action) {
    match action {
        Action::OpenEnvCloneForm => open_env_clone_form(app),
        Action::EnvCloneFormFocusToggle => {
            let sub_mode = app.form_field_sub_mode();
            with_clone_form(app, |f| {
                form_input::refocus(f, sub_mode, |f| {
                    f.focus = match f.focus {
                        EnvCloneFormFocus::Name => EnvCloneFormFocus::Vars,
                        EnvCloneFormFocus::Vars => EnvCloneFormFocus::Name,
                    }
                })
            });
            app.sync_form_vim_mode();
        }
        Action::EnvCloneFormMoveVarCursor(d) => with_clone_form(app, |f| {
            if f.vars.is_empty() {
                return;
            }
            let last = f.vars.len() as i64 - 1;
            f.selected_var = ((f.selected_var as i64 + d as i64).clamp(0, last)) as usize;
        }),
        Action::EnvCloneFormToggleVar => with_clone_form(app, |f| {
            if let Some(row) = f.vars.get_mut(f.selected_var) {
                row.checked = !row.checked;
            }
        }),
        Action::EnvCloneFormToggleAll => with_clone_form(app, |f| {
            let any_unchecked = f.vars.iter().any(|v| !v.checked);
            for row in &mut f.vars {
                row.checked = any_unchecked;
            }
        }),
        Action::EnvCloneFormSubmit => env_clone_form_submit(app),
        _ => {}
    }
}

pub(crate) fn with_clone_form(app: &mut App, f: impl FnOnce(&mut EnvCloneFormState)) {
    if let Some(crate::modal::Modal::EnvCloneForm(s)) = app.modal.as_mut() {
        f(s);
    }
}

/// Open the clone form for the env selected on the EnvsPage: target
/// name prefilled as `<source>-copy`, every source var checked.
fn open_env_clone_form(app: &mut App) {
    let source = if let Some(crate::modal::Modal::EnvsPage(s)) = app.modal.as_ref() {
        s.envs.get(s.selected_env).map(|e| e.name.clone())
    } else {
        None
    };
    let Some(source) = source else { return };
    let store = app.environments_store.clone();
    let vars = tokio::task::block_in_place(|| {
        tokio::runtime::Handle::current()
            .block_on(store.list_vars(&source))
            .unwrap_or_default()
    });
    let rows: Vec<CloneVarRow> = vars
        .into_iter()
        .map(|v| CloneVarRow {
            key: v.key,
            value: v.value,
            is_secret: v.is_secret,
            checked: true,
        })
        .collect();
    let default_name = format!("{source}-copy");
    let mut state = EnvCloneFormState {
        source,
        name: LineEdit::from_str(default_name),
        vars: rows,
        selected_var: 0,
        focus: EnvCloneFormFocus::Name,
        error: None,
        input: None,
    };
    form_input::open(&mut state, EditSubMode::Insert);
    app.modal = Some(crate::modal::Modal::EnvCloneForm(state));
    app.sync_form_vim_mode();
}

/// Cria env destino + bulk set_var apenas das vars marcadas.
/// Per-var failures acumulam e são reportadas no status; o env já foi
/// criado, então fechamos a modal mesmo no caso parcial.
fn env_clone_form_submit(app: &mut App) {
    with_clone_form(app, form_input::sync);
    let (name, source, picks) =
        if let Some(crate::modal::Modal::EnvCloneForm(s)) = app.modal.as_ref() {
            let picks: Vec<(String, String, bool)> = s
                .vars
                .iter()
                .filter(|v| v.checked)
                .map(|v| (v.key.clone(), v.value.clone(), v.is_secret))
                .collect();
            (s.name.as_str().trim().to_string(), s.source.clone(), picks)
        } else {
            return;
        };
    if name.is_empty() {
        if let Some(crate::modal::Modal::EnvCloneForm(s)) = app.modal.as_mut() {
            s.error = Some("name is required".into());
        }
        return;
    }
    if name == source {
        if let Some(crate::modal::Modal::EnvCloneForm(s)) = app.modal.as_mut() {
            s.error = Some("destination must differ from source".into());
        }
        return;
    }
    let store = app.environments_store.clone();
    let create_res = tokio::task::block_in_place(|| {
        tokio::runtime::Handle::current().block_on(store.create_env(&name))
    });
    if let Err(e) = create_res {
        if let Some(crate::modal::Modal::EnvCloneForm(s)) = app.modal.as_mut() {
            s.error = Some(e);
        }
        return;
    }
    let total = picks.len();
    let mut copied = 0usize;
    let mut failed: Vec<String> = Vec::new();
    for (key, value, is_secret) in picks {
        let input = SetVarInput {
            env_name: name.clone(),
            key: key.clone(),
            value,
            is_secret,
        };
        let r = tokio::task::block_in_place(|| {
            tokio::runtime::Handle::current().block_on(store.set_var(input))
        });
        match r {
            Ok(_) => copied += 1,
            Err(_) => failed.push(key),
        }
    }
    app.modal = None;
    let _ = super::envs_page::open_envs_page(app);
    super::envs_page::with_page_select_env(app, &name);
    super::envs_page::reload_vars_export(app);
    if failed.is_empty() {
        app.set_status(
            StatusKind::Info,
            format!("cloned \"{source}\" → \"{name}\" ({copied}/{total} vars)"),
        );
    } else {
        app.set_status(
            StatusKind::Error,
            format!(
                "cloned \"{name}\" but {} var(s) failed: {}",
                failed.len(),
                failed.join(", ")
            ),
        );
    }
}
