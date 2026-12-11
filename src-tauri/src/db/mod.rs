//! Local configuration & session store (SQLite via `sqlx`).
//!
//! Holds session-restore state (open tabs + active tab), the recently-opened
//! repositories list, and generic app settings. Credentials never live here —
//! those go in the OS keychain (M6). Uses runtime queries (not the compile-time
//! macros), so no `DATABASE_URL`/offline cache is required to build.

use serde::{Deserialize, Serialize};
use sqlx::sqlite::{SqlitePool, SqlitePoolOptions};
use std::path::PathBuf;

use crate::credentials::accounts::{Account, AuthType, Provider};
use crate::error::CommitmentError;

/// A single restored tab.
fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or_default()
}

/// How recently a repo must have been opened to send notifications without
/// being turned on for it: 30 days.
pub const NOTIFY_RECENT_SECS: i64 = 30 * 24 * 60 * 60;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionTab {
    pub path: String,
    pub name: String,
}

/// The persisted workspace session.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionState {
    pub tabs: Vec<SessionTab>,
    pub active_path: Option<String>,
}

/// An entry in the saved projects list (backed by `recent_repos`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentRepo {
    pub path: String,
    pub name: String,
    pub last_opened: i64,
    /// Folder this project belongs to, or `None` when ungrouped.
    pub group_id: Option<i64>,
    /// Manual ordering within its folder (ascending).
    pub sort_order: i64,
}

/// A user-defined folder that projects can be organised into.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectGroup {
    pub id: i64,
    pub name: String,
    pub sort_order: i64,
}

const SESSION_KEY: &str = "session";

/// Column tuple for a `linked_accounts` row.
type AccountRow = (
    String,
    String,
    String,
    String,
    Option<String>,
    Option<String>,
    String,
    i64,
    Option<String>,
);

/// Return the path to the local config database, creating its parent dir.
pub fn db_path() -> Result<PathBuf, CommitmentError> {
    let base = dirs::config_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("commitment");
    std::fs::create_dir_all(&dir).map_err(CommitmentError::Io)?;
    Ok(dir.join("config.sqlite"))
}

/// Managed config store — a cheaply-clonable handle around the SQLite pool.
#[derive(Clone)]
pub struct ConfigStore {
    pool: SqlitePool,
}

impl ConfigStore {
    /// Open the on-disk config database and initialise its schema.
    pub async fn init() -> Result<Self, CommitmentError> {
        let path = db_path()?;
        let url = format!("sqlite://{}?mode=rwc", path.display());
        Self::connect(&url).await
    }

    /// Connect to an arbitrary SQLite URL (used by tests with temp files).
    pub async fn connect(url: &str) -> Result<Self, CommitmentError> {
        let pool = SqlitePoolOptions::new()
            .max_connections(4)
            .connect(url)
            .await
            .map_err(map_sqlx)?;
        let store = Self { pool };
        store.init_schema().await?;
        Ok(store)
    }

    async fn init_schema(&self) -> Result<(), CommitmentError> {
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS settings (
                key   TEXT PRIMARY KEY,
                value TEXT NOT NULL
            )",
        )
        .execute(&self.pool)
        .await
        .map_err(map_sqlx)?;

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS recent_repos (
                path        TEXT PRIMARY KEY,
                name        TEXT NOT NULL,
                last_opened INTEGER NOT NULL
            )",
        )
        .execute(&self.pool)
        .await
        .map_err(map_sqlx)?;

        // User-defined folders projects can be organised into.
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS project_groups (
                id         INTEGER PRIMARY KEY AUTOINCREMENT,
                name       TEXT NOT NULL,
                sort_order INTEGER NOT NULL DEFAULT 0
            )",
        )
        .execute(&self.pool)
        .await
        .map_err(map_sqlx)?;

        // Grouping columns on recent_repos — added idempotently so databases
        // created before folders existed migrate forward on next launch.
        self.add_column_if_missing("recent_repos", "group_id", "INTEGER")
            .await?;
        self.add_column_if_missing("recent_repos", "sort_order", "INTEGER NOT NULL DEFAULT 0")
            .await?;

        // Linked forge accounts — metadata only; tokens live in the keychain.
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS linked_accounts (
                id           TEXT PRIMARY KEY,
                provider     TEXT NOT NULL,
                host         TEXT NOT NULL,
                username     TEXT NOT NULL,
                display_name TEXT,
                auth_type    TEXT NOT NULL,
                created_at   INTEGER NOT NULL
            )",
        )
        .execute(&self.pool)
        .await
        .map_err(map_sqlx)?;

        // Email column — added idempotently so accounts linked before commit
        // identities existed migrate forward on next launch.
        self.add_column_if_missing("linked_accounts", "email", "TEXT")
            .await?;
        // Account type ("Work", "Personal"), set by the user.
        self.add_column_if_missing("linked_accounts", "label", "TEXT")
            .await?;
        Ok(())
    }

    /// Add `column` to `table` unless it already exists. SQLite has no
    /// `ADD COLUMN IF NOT EXISTS`, so we inspect `PRAGMA table_info` first.
    async fn add_column_if_missing(
        &self,
        table: &str,
        column: &str,
        decl: &str,
    ) -> Result<(), CommitmentError> {
        let cols: Vec<(i64, String, String, i64, Option<String>, i64)> =
            sqlx::query_as(&format!("PRAGMA table_info({table})"))
                .fetch_all(&self.pool)
                .await
                .map_err(map_sqlx)?;
        if cols.iter().any(|c| c.1 == column) {
            return Ok(());
        }
        sqlx::query(&format!("ALTER TABLE {table} ADD COLUMN {column} {decl}"))
            .execute(&self.pool)
            .await
            .map_err(map_sqlx)?;
        Ok(())
    }

    // ── Project folders ───────────────────────────────────────────────────────

    /// Create a folder, appending it after existing folders. Returns its id.
    pub async fn create_group(&self, name: &str) -> Result<i64, CommitmentError> {
        let row: (i64,) =
            sqlx::query_as("INSERT INTO project_groups (name, sort_order) VALUES (?, (SELECT COALESCE(MAX(sort_order), -1) + 1 FROM project_groups)) RETURNING id")
                .bind(name)
                .fetch_one(&self.pool)
                .await
                .map_err(map_sqlx)?;
        Ok(row.0)
    }

    pub async fn list_groups(&self) -> Result<Vec<ProjectGroup>, CommitmentError> {
        let rows: Vec<(i64, String, i64)> = sqlx::query_as(
            "SELECT id, name, sort_order FROM project_groups ORDER BY sort_order ASC, id ASC",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(map_sqlx)?;
        Ok(rows
            .into_iter()
            .map(|(id, name, sort_order)| ProjectGroup {
                id,
                name,
                sort_order,
            })
            .collect())
    }

    pub async fn rename_group(&self, id: i64, name: &str) -> Result<(), CommitmentError> {
        sqlx::query("UPDATE project_groups SET name = ? WHERE id = ?")
            .bind(name)
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(map_sqlx)?;
        Ok(())
    }

    /// Delete a folder; its member projects fall back to ungrouped.
    pub async fn delete_group(&self, id: i64) -> Result<(), CommitmentError> {
        sqlx::query("UPDATE recent_repos SET group_id = NULL WHERE group_id = ?")
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(map_sqlx)?;
        sqlx::query("DELETE FROM project_groups WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(map_sqlx)?;
        Ok(())
    }

    pub async fn set_group_order(&self, id: i64, sort_order: i64) -> Result<(), CommitmentError> {
        sqlx::query("UPDATE project_groups SET sort_order = ? WHERE id = ?")
            .bind(sort_order)
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(map_sqlx)?;
        Ok(())
    }

    /// Move a project into a folder (`None` = ungrouped) and set its position.
    pub async fn set_repo_group(
        &self,
        path: &str,
        group_id: Option<i64>,
        sort_order: i64,
    ) -> Result<(), CommitmentError> {
        sqlx::query("UPDATE recent_repos SET group_id = ?, sort_order = ? WHERE path = ?")
            .bind(group_id)
            .bind(sort_order)
            .bind(path)
            .execute(&self.pool)
            .await
            .map_err(map_sqlx)?;
        Ok(())
    }

    // ── Linked accounts ───────────────────────────────────────────────────────

    pub async fn add_account(&self, account: &Account) -> Result<(), CommitmentError> {
        sqlx::query(
            "INSERT INTO linked_accounts
                (id, provider, host, username, display_name, email, auth_type, created_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET
                provider = excluded.provider,
                host = excluded.host,
                username = excluded.username,
                display_name = excluded.display_name,
                email = excluded.email,
                auth_type = excluded.auth_type",
        )
        .bind(&account.id)
        .bind(account.provider.as_str())
        .bind(&account.host)
        .bind(&account.username)
        .bind(&account.display_name)
        .bind(&account.email)
        .bind(account.auth_type.as_str())
        .bind(account.created_at)
        .execute(&self.pool)
        .await
        .map_err(map_sqlx)?;
        Ok(())
    }

    pub async fn list_accounts(&self) -> Result<Vec<Account>, CommitmentError> {
        let rows: Vec<AccountRow> = sqlx::query_as(
            "SELECT id, provider, host, username, display_name, email, auth_type, created_at, label
                 FROM linked_accounts ORDER BY created_at ASC",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(map_sqlx)?;
        Ok(rows
            .into_iter()
            .map(
                |(
                    id,
                    provider,
                    host,
                    username,
                    display_name,
                    email,
                    auth_type,
                    created_at,
                    label,
                )| {
                    Account {
                        id,
                        provider: Provider::from_str(&provider),
                        host,
                        username,
                        display_name,
                        email,
                        auth_type: AuthType::from_str(&auth_type),
                        created_at,
                        label,
                    }
                },
            )
            .collect())
    }

    pub async fn set_account_label(
        &self,
        id: &str,
        label: Option<&str>,
    ) -> Result<(), CommitmentError> {
        sqlx::query("UPDATE linked_accounts SET label = ? WHERE id = ?")
            .bind(label)
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(map_sqlx)?;
        Ok(())
    }

    pub async fn remove_account(&self, id: &str) -> Result<(), CommitmentError> {
        sqlx::query("DELETE FROM linked_accounts WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(map_sqlx)?;
        Ok(())
    }

    // ── Secret-detection rule config (per repo) ───────────────────────────────

    fn secrets_key(repo_path: &str) -> String {
        format!("secrets_disabled:{repo_path}")
    }

    /// Rule ids disabled for a repo.
    pub async fn disabled_secret_rules(
        &self,
        repo_path: &str,
    ) -> Result<Vec<String>, CommitmentError> {
        match self.get_setting(&Self::secrets_key(repo_path)).await? {
            Some(json) => Ok(serde_json::from_str(&json).unwrap_or_default()),
            None => Ok(Vec::new()),
        }
    }

    /// Persist the disabled-rule set for a repo.
    pub async fn set_disabled_secret_rules(
        &self,
        repo_path: &str,
        rule_ids: &[String],
    ) -> Result<(), CommitmentError> {
        let json = serde_json::to_string(rule_ids)?;
        self.set_setting(&Self::secrets_key(repo_path), &json).await
    }

    // ── Background notification opt-in (per repo) ─────────────────────────────

    fn notify_key(repo_path: &str) -> String {
        format!("notify:{repo_path}")
    }

    /// Whether a repo sends notifications. On unless turned off for it.
    /// Whether `repo_path` sends notifications: as set for it, else whether
    /// it was opened recently (see [`Self::notification_repos`]).
    pub async fn notification_optin(&self, repo_path: &str) -> Result<bool, CommitmentError> {
        if let Some(v) = self.get_setting(&Self::notify_key(repo_path)).await? {
            return Ok(v != "false");
        }
        let opened: Option<(i64,)> =
            sqlx::query_as("SELECT last_opened FROM recent_repos WHERE path = ?")
                .bind(repo_path)
                .fetch_optional(&self.pool)
                .await
                .map_err(map_sqlx)?;
        Ok(opened.is_none_or(|(t,)| t >= now_secs() - NOTIFY_RECENT_SECS))
    }

    pub async fn set_notification_optin(
        &self,
        repo_path: &str,
        enabled: bool,
    ) -> Result<(), CommitmentError> {
        self.set_setting(
            &Self::notify_key(repo_path),
            if enabled { "true" } else { "false" },
        )
        .await
    }

    /// Paths of the saved repos that send notifications: the ones opened in
    /// the last [`NOTIFY_RECENT_SECS`] and the ones turned on by hand, but not
    /// ones turned off. (Every repo ever opened, fetched every two minutes,
    /// is a lot of traffic for repos nobody is working in.)
    pub async fn notification_repos(&self) -> Result<Vec<String>, CommitmentError> {
        let set: Vec<(String, String)> =
            sqlx::query_as("SELECT key, value FROM settings WHERE key LIKE 'notify:%'")
                .fetch_all(&self.pool)
                .await
                .map_err(map_sqlx)?;
        let choice: std::collections::HashMap<String, bool> = set
            .into_iter()
            .filter_map(|(k, v)| Some((k.strip_prefix("notify:")?.to_string(), v == "true")))
            .collect();
        let cutoff = now_secs() - NOTIFY_RECENT_SECS;
        Ok(self
            .list_recent_repos(i64::MAX)
            .await?
            .into_iter()
            .filter(|r| {
                choice
                    .get(&r.path)
                    .copied()
                    .unwrap_or(r.last_opened >= cutoff)
            })
            .map(|r| r.path)
            .collect())
    }

    /// Which kinds of notification are on.
    pub async fn notify_kinds(&self) -> Result<crate::notifications::NotifyKinds, CommitmentError> {
        Ok(self
            .get_setting("notify-kinds")
            .await?
            .and_then(|v| serde_json::from_str(&v).ok())
            .unwrap_or_default())
    }

    pub async fn set_notify_kinds(
        &self,
        kinds: &crate::notifications::NotifyKinds,
    ) -> Result<(), CommitmentError> {
        self.set_setting("notify-kinds", &serde_json::to_string(kinds)?)
            .await
    }

    // ── Per-repository account ────────────────────────────────────────────────

    /// The linked account chosen for a repository (the commit box's "Commit
    /// as"), used for its forge requests and HTTPS sign-in when several
    /// accounts share its host. None: the oldest for the host.
    pub async fn repo_account(&self, path: &str) -> Option<String> {
        self.get_setting(&repo_account_key(path))
            .await
            .ok()
            .flatten()
            .filter(|id| !id.is_empty())
    }

    // ── Generic settings ──────────────────────────────────────────────────────

    pub async fn get_setting(&self, key: &str) -> Result<Option<String>, CommitmentError> {
        let row: Option<(String,)> = sqlx::query_as("SELECT value FROM settings WHERE key = ?")
            .bind(key)
            .fetch_optional(&self.pool)
            .await
            .map_err(map_sqlx)?;
        Ok(row.map(|r| r.0))
    }

    pub async fn set_setting(&self, key: &str, value: &str) -> Result<(), CommitmentError> {
        sqlx::query(
            "INSERT INTO settings (key, value) VALUES (?, ?)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        )
        .bind(key)
        .bind(value)
        .execute(&self.pool)
        .await
        .map_err(map_sqlx)?;
        Ok(())
    }

    // ── Session restore ───────────────────────────────────────────────────────

    pub async fn save_session(&self, session: &SessionState) -> Result<(), CommitmentError> {
        let json = serde_json::to_string(session)?;
        self.set_setting(SESSION_KEY, &json).await
    }

    pub async fn load_session(&self) -> Result<SessionState, CommitmentError> {
        match self.get_setting(SESSION_KEY).await? {
            Some(json) => Ok(serde_json::from_str(&json).unwrap_or_default()),
            None => Ok(SessionState::default()),
        }
    }

    // ── Recent repositories ───────────────────────────────────────────────────

    pub async fn add_recent_repo(
        &self,
        path: &str,
        name: &str,
        when: i64,
    ) -> Result<(), CommitmentError> {
        sqlx::query(
            "INSERT INTO recent_repos (path, name, last_opened) VALUES (?, ?, ?)
             ON CONFLICT(path) DO UPDATE SET name = excluded.name, last_opened = excluded.last_opened",
        )
        .bind(path)
        .bind(name)
        .bind(when)
        .execute(&self.pool)
        .await
        .map_err(map_sqlx)?;
        Ok(())
    }

    pub async fn list_recent_repos(&self, limit: i64) -> Result<Vec<RecentRepo>, CommitmentError> {
        let rows: Vec<(String, String, i64, Option<i64>, i64)> = sqlx::query_as(
            "SELECT path, name, last_opened, group_id, sort_order FROM recent_repos \
             ORDER BY last_opened DESC LIMIT ?",
        )
        .bind(limit)
        .fetch_all(&self.pool)
        .await
        .map_err(map_sqlx)?;
        Ok(rows
            .into_iter()
            .map(
                |(path, name, last_opened, group_id, sort_order)| RecentRepo {
                    path,
                    name,
                    last_opened,
                    group_id,
                    sort_order,
                },
            )
            .collect())
    }

    pub async fn remove_recent_repo(&self, path: &str) -> Result<(), CommitmentError> {
        sqlx::query("DELETE FROM recent_repos WHERE path = ?")
            .bind(path)
            .execute(&self.pool)
            .await
            .map_err(map_sqlx)?;
        Ok(())
    }
}

fn map_sqlx(e: sqlx::Error) -> CommitmentError {
    CommitmentError::Db(e.to_string())
}

/// The settings key for [`ConfigStore::repo_account`] (the frontend writes it).
pub fn repo_account_key(path: &str) -> String {
    format!("repo_account:{path}")
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn temp_store() -> (tempfile::TempDir, ConfigStore) {
        let tmp = tempfile::tempdir().unwrap();
        let db = tmp.path().join("config.sqlite");
        let url = format!("sqlite://{}?mode=rwc", db.display());
        let store = ConfigStore::connect(&url).await.unwrap();
        (tmp, store)
    }

    #[tokio::test]
    async fn a_repositorys_account_is_read_from_its_setting() {
        let (_tmp, store) = temp_store().await;
        assert_eq!(store.repo_account("/r").await, None);
        store
            .set_setting(&repo_account_key("/r"), "acct-2")
            .await
            .unwrap();
        assert_eq!(store.repo_account("/r").await.as_deref(), Some("acct-2"));
        // Cleared (the git-config identity chosen): no preference.
        store
            .set_setting(&repo_account_key("/r"), "")
            .await
            .unwrap();
        assert_eq!(store.repo_account("/r").await, None);
    }

    #[tokio::test]
    async fn settings_roundtrip() {
        let (_tmp, store) = temp_store().await;
        assert_eq!(store.get_setting("theme").await.unwrap(), None);
        store.set_setting("theme", "dark").await.unwrap();
        assert_eq!(
            store.get_setting("theme").await.unwrap().as_deref(),
            Some("dark")
        );
        // Upsert overwrites.
        store.set_setting("theme", "light").await.unwrap();
        assert_eq!(
            store.get_setting("theme").await.unwrap().as_deref(),
            Some("light")
        );
    }

    #[tokio::test]
    async fn session_roundtrip_defaults_when_absent() {
        let (_tmp, store) = temp_store().await;
        assert_eq!(store.load_session().await.unwrap(), SessionState::default());

        let session = SessionState {
            tabs: vec![
                SessionTab {
                    path: "/a".into(),
                    name: "a".into(),
                },
                SessionTab {
                    path: "/b".into(),
                    name: "b".into(),
                },
            ],
            active_path: Some("/b".into()),
        };
        store.save_session(&session).await.unwrap();
        assert_eq!(store.load_session().await.unwrap(), session);
    }

    #[tokio::test]
    async fn recent_repos_ordered_by_recency_and_deduped() {
        let (_tmp, store) = temp_store().await;
        store.add_recent_repo("/a", "a", 100).await.unwrap();
        store.add_recent_repo("/b", "b", 200).await.unwrap();
        // Re-opening /a bumps it to the top.
        store.add_recent_repo("/a", "a", 300).await.unwrap();

        let recents = store.list_recent_repos(10).await.unwrap();
        assert_eq!(recents.len(), 2);
        assert_eq!(recents[0].path, "/a");
        assert_eq!(recents[0].last_opened, 300);
        assert_eq!(recents[1].path, "/b");

        store.remove_recent_repo("/a").await.unwrap();
        let recents = store.list_recent_repos(10).await.unwrap();
        assert_eq!(recents.len(), 1);
        assert_eq!(recents[0].path, "/b");
    }

    #[tokio::test]
    async fn project_groups_crud_and_membership() {
        let (_tmp, store) = temp_store().await;
        store.add_recent_repo("/a", "a", 100).await.unwrap();

        let work = store.create_group("Work").await.unwrap();
        let personal = store.create_group("Personal").await.unwrap();
        let groups = store.list_groups().await.unwrap();
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].name, "Work");
        assert_eq!(groups[1].name, "Personal");

        // Assign /a to Work.
        store.set_repo_group("/a", Some(work), 0).await.unwrap();
        let repo = &store.list_recent_repos(10).await.unwrap()[0];
        assert_eq!(repo.group_id, Some(work));

        // Rename and reorder.
        store.rename_group(work, "Job").await.unwrap();
        store.set_group_order(work, 5).await.unwrap();
        let groups = store.list_groups().await.unwrap();
        // Personal (0) now sorts before Job (5).
        assert_eq!(groups[0].name, "Personal");
        assert_eq!(groups[1].name, "Job");

        // Deleting a folder ungroups its members.
        store.delete_group(work).await.unwrap();
        assert_eq!(store.list_groups().await.unwrap().len(), 1);
        let repo = &store.list_recent_repos(10).await.unwrap()[0];
        assert_eq!(repo.group_id, None);
        // Untouched folder survives.
        assert_eq!(store.list_groups().await.unwrap()[0].id, personal);
    }

    #[tokio::test]
    async fn recent_repos_respects_limit() {
        let (_tmp, store) = temp_store().await;
        for i in 0..5 {
            store
                .add_recent_repo(&format!("/r{i}"), &format!("r{i}"), i)
                .await
                .unwrap();
        }
        assert_eq!(store.list_recent_repos(3).await.unwrap().len(), 3);
    }
    fn account(id: &str, provider: Provider, created_at: i64) -> Account {
        Account {
            id: id.into(),
            provider,
            host: "github.com".into(),
            username: format!("user-{id}"),
            display_name: Some(format!("User {id}")),
            email: Some(format!("{id}@example.com")),
            auth_type: AuthType::Oauth,
            created_at,
            label: None,
        }
    }

    #[tokio::test]
    async fn accounts_roundtrip_in_link_order() {
        let (_tmp, store) = temp_store().await;
        assert!(store.list_accounts().await.unwrap().is_empty());
        let later = Account {
            host: "gitlab.example.com".into(),
            display_name: None,
            email: None,
            auth_type: AuthType::Pat,
            ..account("b", Provider::Gitlab, 200)
        };
        let earlier = Account {
            auth_type: AuthType::Ssh,
            ..account("a", Provider::Bitbucket, 100)
        };
        store.add_account(&later).await.unwrap();
        store.add_account(&earlier).await.unwrap();
        // Oldest first, every field (including the optional ones) intact.
        assert_eq!(store.list_accounts().await.unwrap(), vec![earlier, later]);
    }

    #[tokio::test]
    async fn relinking_an_account_updates_it_but_keeps_its_label_and_age() {
        let (_tmp, store) = temp_store().await;
        let a = account("a", Provider::Github, 100);
        store.add_account(&a).await.unwrap();
        store.set_account_label("a", Some("Work")).await.unwrap();

        let relinked = Account {
            username: "renamed".into(),
            email: Some("new@example.com".into()),
            auth_type: AuthType::Pat,
            created_at: 999,
            label: Some("ignored".into()),
            ..a.clone()
        };
        store.add_account(&relinked).await.unwrap();
        let list = store.list_accounts().await.unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].username, "renamed");
        assert_eq!(list[0].email.as_deref(), Some("new@example.com"));
        assert_eq!(list[0].auth_type, AuthType::Pat);
        // The user's label and the original link time survive a re-link.
        assert_eq!(list[0].label.as_deref(), Some("Work"));
        assert_eq!(list[0].created_at, 100);

        // Clearing the label.
        store.set_account_label("a", None).await.unwrap();
        assert_eq!(store.list_accounts().await.unwrap()[0].label, None);
    }

    #[tokio::test]
    async fn removing_an_account_leaves_the_others() {
        let (_tmp, store) = temp_store().await;
        store
            .add_account(&account("a", Provider::Github, 1))
            .await
            .unwrap();
        store
            .add_account(&account("b", Provider::Github, 2))
            .await
            .unwrap();
        store.remove_account("a").await.unwrap();
        // Removing one that isn't there is harmless.
        store.remove_account("nope").await.unwrap();
        let ids: Vec<_> = store
            .list_accounts()
            .await
            .unwrap()
            .into_iter()
            .map(|a| a.id)
            .collect();
        assert_eq!(ids, vec!["b"]);
    }

    #[tokio::test]
    async fn unknown_provider_and_auth_type_read_back_as_fallbacks() {
        let (_tmp, store) = temp_store().await;
        sqlx::query(
            "INSERT INTO linked_accounts (id, provider, host, username, auth_type, created_at)
             VALUES ('x', 'gitea', 'git.example.com', 'me', 'kerberos', 5)",
        )
        .execute(&store.pool)
        .await
        .unwrap();
        let a = &store.list_accounts().await.unwrap()[0];
        assert_eq!(a.provider, Provider::Generic);
        assert_eq!(a.auth_type, AuthType::Pat);
        assert_eq!(
            (a.display_name.as_deref(), a.email.as_deref()),
            (None, None)
        );
    }

    #[tokio::test]
    async fn secret_rules_are_per_repo() {
        let (_tmp, store) = temp_store().await;
        assert!(store.disabled_secret_rules("/a").await.unwrap().is_empty());
        let rules = vec!["aws-key".to_string(), "jwt".to_string()];
        store.set_disabled_secret_rules("/a", &rules).await.unwrap();
        assert_eq!(store.disabled_secret_rules("/a").await.unwrap(), rules);
        assert!(store.disabled_secret_rules("/b").await.unwrap().is_empty());
        // Re-enabling everything.
        store.set_disabled_secret_rules("/a", &[]).await.unwrap();
        assert!(store.disabled_secret_rules("/a").await.unwrap().is_empty());
        // A corrupt value reads as nothing disabled rather than an error.
        store
            .set_setting("secrets_disabled:/c", "not json")
            .await
            .unwrap();
        assert!(store.disabled_secret_rules("/c").await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn notifications_are_on_unless_turned_off() {
        let (_tmp, store) = temp_store().await;
        assert!(store.notification_optin("/a").await.unwrap());
        store.set_notification_optin("/a", false).await.unwrap();
        assert!(!store.notification_optin("/a").await.unwrap());
        store.set_notification_optin("/a", true).await.unwrap();
        assert!(store.notification_optin("/a").await.unwrap());
        // Anything but "false" counts as on.
        store.set_setting("notify:/b", "garbage").await.unwrap();
        assert!(store.notification_optin("/b").await.unwrap());
    }

    #[tokio::test]
    async fn notification_repos_are_the_saved_ones_not_turned_off() {
        let (_tmp, store) = temp_store().await;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;
        // Opened long ago but turned on by hand.
        store.add_recent_repo("/a", "a", 1).await.unwrap();
        store.add_recent_repo("/b", "b", now - 2).await.unwrap();
        store.add_recent_repo("/c_d", "c", now - 1).await.unwrap();
        // Opened long ago: left out.
        store.add_recent_repo("/old", "old", 5).await.unwrap();
        store.set_notification_optin("/b", false).await.unwrap();
        store.set_notification_optin("/a", true).await.unwrap();
        // Turned off for a repo that isn't saved: no effect.
        store.set_notification_optin("/gone", false).await.unwrap();
        // Other settings that start alike don't count.
        store.set_setting("notify-kinds", "false").await.unwrap();
        assert_eq!(
            store.notification_repos().await.unwrap(),
            vec!["/c_d".to_string(), "/a".to_string()]
        );
    }

    #[tokio::test]
    async fn a_repos_switch_defaults_to_whether_it_was_opened_recently() {
        let (_tmp, store) = temp_store().await;
        store
            .add_recent_repo("/new", "new", now_secs())
            .await
            .unwrap();
        store.add_recent_repo("/old", "old", 5).await.unwrap();
        assert!(store.notification_optin("/new").await.unwrap());
        assert!(!store.notification_optin("/old").await.unwrap());
        store.set_notification_optin("/old", true).await.unwrap();
        assert!(store.notification_optin("/old").await.unwrap());
    }

    #[tokio::test]
    async fn notify_kinds_default_roundtrip_and_survive_corruption() {
        use crate::notifications::NotifyKinds;
        let (_tmp, store) = temp_store().await;
        assert_eq!(store.notify_kinds().await.unwrap(), NotifyKinds::default());
        let kinds = NotifyKinds {
            ci_failed: false,
            ci_passed: true,
            new_commits: false,
            comments: false,
            new_pr: true,
            pr_closed: true,
        };
        store.set_notify_kinds(&kinds).await.unwrap();
        assert_eq!(store.notify_kinds().await.unwrap(), kinds);
        // A kind missing from what's saved takes its default.
        store
            .set_setting("notify-kinds", r#"{"ciPassed":true}"#)
            .await
            .unwrap();
        assert_eq!(
            store.notify_kinds().await.unwrap(),
            NotifyKinds {
                ci_passed: true,
                ..NotifyKinds::default()
            }
        );
        store.set_setting("notify-kinds", "{oops").await.unwrap();
        assert_eq!(store.notify_kinds().await.unwrap(), NotifyKinds::default());
    }

    #[tokio::test]
    async fn a_corrupt_session_restores_as_empty() {
        let (_tmp, store) = temp_store().await;
        store.set_setting(SESSION_KEY, "[1, 2").await.unwrap();
        assert_eq!(store.load_session().await.unwrap(), SessionState::default());
    }

    #[tokio::test]
    async fn new_groups_go_after_existing_ones() {
        let (_tmp, store) = temp_store().await;
        let a = store.create_group("A").await.unwrap();
        store.set_group_order(a, 10).await.unwrap();
        let b = store.create_group("B").await.unwrap();
        let groups = store.list_groups().await.unwrap();
        assert_eq!(
            groups,
            vec![
                ProjectGroup {
                    id: a,
                    name: "A".into(),
                    sort_order: 10
                },
                ProjectGroup {
                    id: b,
                    name: "B".into(),
                    sort_order: 11
                },
            ]
        );
    }

    #[tokio::test]
    async fn reopening_a_database_keeps_its_data() {
        let tmp = tempfile::tempdir().unwrap();
        let url = format!(
            "sqlite://{}?mode=rwc",
            tmp.path().join("config.sqlite").display()
        );
        {
            let store = ConfigStore::connect(&url).await.unwrap();
            store.add_recent_repo("/a", "a", 1).await.unwrap();
            let g = store.create_group("G").await.unwrap();
            store.set_repo_group("/a", Some(g), 3).await.unwrap();
            store.pool.close().await;
        }
        // The schema set-up runs again on an existing database.
        let store = ConfigStore::connect(&url).await.unwrap();
        let repo = &store.list_recent_repos(10).await.unwrap()[0];
        assert_eq!((repo.path.as_str(), repo.sort_order), ("/a", 3));
        assert!(repo.group_id.is_some());
    }

    #[tokio::test]
    async fn migrates_a_database_from_before_folders_and_emails() {
        let tmp = tempfile::tempdir().unwrap();
        let url = format!(
            "sqlite://{}?mode=rwc",
            tmp.path().join("old.sqlite").display()
        );
        {
            let pool = SqlitePoolOptions::new().connect(&url).await.unwrap();
            for sql in [
                "CREATE TABLE recent_repos (path TEXT PRIMARY KEY, name TEXT NOT NULL, last_opened INTEGER NOT NULL)",
                "INSERT INTO recent_repos VALUES ('/old', 'old', 7)",
                "CREATE TABLE linked_accounts (id TEXT PRIMARY KEY, provider TEXT NOT NULL, host TEXT NOT NULL, username TEXT NOT NULL, display_name TEXT, auth_type TEXT NOT NULL, created_at INTEGER NOT NULL)",
                "INSERT INTO linked_accounts VALUES ('acc', 'github', 'github.com', 'me', NULL, 'oauth', 1)",
            ] {
                sqlx::query(sql).execute(&pool).await.unwrap();
            }
            pool.close().await;
        }
        let store = ConfigStore::connect(&url).await.unwrap();
        assert_eq!(
            store.list_recent_repos(10).await.unwrap(),
            vec![RecentRepo {
                path: "/old".into(),
                name: "old".into(),
                last_opened: 7,
                group_id: None,
                sort_order: 0,
            }]
        );
        let acc = &store.list_accounts().await.unwrap()[0];
        assert_eq!((acc.email.as_deref(), acc.label.as_deref()), (None, None));
        // The new columns are usable.
        store
            .set_account_label("acc", Some("Personal"))
            .await
            .unwrap();
        store.set_repo_group("/old", None, 4).await.unwrap();
        assert_eq!(store.list_recent_repos(1).await.unwrap()[0].sort_order, 4);
    }

    #[tokio::test]
    async fn connecting_to_an_unopenable_database_is_a_db_error() {
        let tmp = tempfile::tempdir().unwrap();
        // Read-only mode on a file that doesn't exist can't be opened.
        let url = format!(
            "sqlite://{}?mode=ro",
            tmp.path().join("missing.sqlite").display()
        );
        assert!(matches!(
            ConfigStore::connect(&url).await,
            Err(CommitmentError::Db(_))
        ));
    }

    #[tokio::test]
    async fn an_in_memory_store_works() {
        // One connection, so every query sees the same in-memory database.
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        let store = ConfigStore { pool };
        store.init_schema().await.unwrap();
        // Idempotent.
        store.init_schema().await.unwrap();
        store.add_recent_repo("/m", "m", 1).await.unwrap();
        assert_eq!(store.list_recent_repos(5).await.unwrap().len(), 1);
    }
}
