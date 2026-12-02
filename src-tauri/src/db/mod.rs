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

    /// Whether background monitoring is enabled for a repo (default off).
    pub async fn notification_optin(&self, repo_path: &str) -> Result<bool, CommitmentError> {
        Ok(self
            .get_setting(&Self::notify_key(repo_path))
            .await?
            .map(|v| v == "true")
            .unwrap_or(false))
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

    /// Paths of all repos with background monitoring enabled.
    pub async fn notification_repos(&self) -> Result<Vec<String>, CommitmentError> {
        let rows: Vec<(String,)> =
            sqlx::query_as("SELECT key FROM settings WHERE key LIKE 'notify:%' AND value = 'true'")
                .fetch_all(&self.pool)
                .await
                .map_err(map_sqlx)?;
        Ok(rows
            .into_iter()
            .filter_map(|(k,)| k.strip_prefix("notify:").map(str::to_string))
            .collect())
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
}
