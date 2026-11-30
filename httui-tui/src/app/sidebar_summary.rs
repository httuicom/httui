//! What the sidebar's bottom panel lists: the vault's connections and
//! the active environment's variables. Snapshotted from the stores so
//! the renderer never touches disk; secret values are never read, only
//! their keys.

use super::App;
use httui_core::vault_config::{ConnectionsStore, EnvironmentsStore};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SidebarSummary {
    pub connections: Vec<SidebarConnection>,
    /// The active environment's variables, sorted by key. Empty when no
    /// environment is active.
    pub vars: Vec<SidebarVar>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidebarConnection {
    pub name: String,
    pub driver: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidebarVar {
    pub key: String,
    /// Empty for secrets.
    pub value: String,
    pub secret: bool,
}

impl App {
    /// Re-read the panel's connections and variables. Runs wherever the
    /// connection names or the active environment are refreshed, and
    /// when the Connections / Variables pages close.
    pub fn refresh_sidebar_summary(&mut self) {
        let conns = self.connections_store.clone();
        let envs = self.environments_store.clone();
        self.sidebar_summary = tokio::task::block_in_place(|| {
            tokio::runtime::Handle::current().block_on(load(&conns, &envs))
        });
    }
}

async fn load(conns: &ConnectionsStore, envs: &EnvironmentsStore) -> SidebarSummary {
    let connections = conns
        .list_public()
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|c| SidebarConnection {
            name: c.name,
            driver: c.driver,
        })
        .collect();
    let vars = match envs.active_env().await.ok().flatten() {
        Some(env) => envs
            .list_vars(&env)
            .await
            .unwrap_or_default()
            .into_iter()
            .map(|v| SidebarVar {
                key: v.key,
                value: v.value,
                secret: v.is_secret,
            })
            .collect(),
        None => Vec::new(),
    };
    SidebarSummary { connections, vars }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::vault::ResolvedVault;
    use httui_core::db::init_db;
    use tempfile::TempDir;

    async fn app_fixture() -> (App, TempDir, TempDir) {
        let data = TempDir::new().unwrap();
        let vault = TempDir::new().unwrap();
        std::fs::write(vault.path().join("note.md"), "body\n").unwrap();
        let pool = init_db(data.path()).await.unwrap();
        let resolved = ResolvedVault {
            vault: vault.path().to_path_buf(),
        };
        let app = App::new(Config::default(), resolved, pool);
        (app, data, vault)
    }

    async fn seed_connection(app: &App, name: &str, driver: &str) {
        use httui_core::vault_config::CreateConnectionInput;
        app.connections_store
            .create(CreateConnectionInput {
                name: name.into(),
                driver: driver.into(),
                host: Some("localhost".into()),
                port: Some(5432),
                database_name: Some("db".into()),
                username: Some("user".into()),
                password: None,
                ssl_mode: None,
                is_readonly: None,
                description: None,
            })
            .await
            .unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_empty_vault_lists_nothing() {
        let (mut app, _d, _v) = app_fixture().await;
        app.refresh_sidebar_summary();
        assert_eq!(app.sidebar_summary, SidebarSummary::default());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn lists_connections_and_the_active_envs_vars_with_secrets_masked() {
        let (mut app, _d, vault) = app_fixture().await;
        seed_connection(&app, "prod-db", "postgres").await;
        // Written by hand so the secret never reaches the keychain.
        std::fs::create_dir_all(vault.path().join("envs")).unwrap();
        std::fs::write(
            vault.path().join("envs/local.toml"),
            "[vars]\nBASE = \"http://localhost\"\n\n[secrets]\nTOKEN = \"{{keychain:x}}\"\n",
        )
        .unwrap();
        app.refresh_sidebar_summary();
        assert!(app.sidebar_summary.vars.is_empty(), "no active env yet");
        app.environments_store
            .set_active_env(Some("local"))
            .await
            .unwrap();
        app.refresh_active_env_name();
        assert_eq!(
            app.sidebar_summary.connections,
            vec![SidebarConnection {
                name: "prod-db".into(),
                driver: "postgres".into(),
            }]
        );
        assert_eq!(
            app.sidebar_summary.vars,
            vec![
                SidebarVar {
                    key: "BASE".into(),
                    value: "http://localhost".into(),
                    secret: false,
                },
                SidebarVar {
                    key: "TOKEN".into(),
                    value: String::new(),
                    secret: true,
                },
            ]
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_new_connection_shows_after_the_names_refresh() {
        let (mut app, _d, _v) = app_fixture().await;
        seed_connection(&app, "a", "mysql").await;
        app.refresh_connection_names();
        assert_eq!(app.sidebar_summary.connections.len(), 1);
    }
}
