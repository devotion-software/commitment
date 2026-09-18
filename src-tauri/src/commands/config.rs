//! Session / config / settings Tauri commands.

use tauri::State;

use crate::db::{ConfigStore, ProjectGroup, RecentRepo, SessionState};
use crate::error::AppResult;

#[tauri::command]
pub async fn load_session(config: State<'_, ConfigStore>) -> AppResult<SessionState> {
    Ok(config.load_session().await?)
}

#[tauri::command]
pub async fn save_session(config: State<'_, ConfigStore>, session: SessionState) -> AppResult<()> {
    config.save_session(&session).await?;
    Ok(())
}

#[tauri::command]
pub async fn list_recent_repos(
    config: State<'_, ConfigStore>,
    limit: Option<i64>,
) -> AppResult<Vec<RecentRepo>> {
    Ok(config.list_recent_repos(limit.unwrap_or(20)).await?)
}

#[tauri::command]
pub async fn remove_recent_repo(config: State<'_, ConfigStore>, path: String) -> AppResult<()> {
    config.remove_recent_repo(&path).await?;
    Ok(())
}

// ── Project folders ─────────────────────────────────────────────────────────

#[tauri::command]
pub async fn list_project_groups(config: State<'_, ConfigStore>) -> AppResult<Vec<ProjectGroup>> {
    Ok(config.list_groups().await?)
}

#[tauri::command]
pub async fn create_project_group(config: State<'_, ConfigStore>, name: String) -> AppResult<i64> {
    Ok(config.create_group(&name).await?)
}

#[tauri::command]
pub async fn rename_project_group(
    config: State<'_, ConfigStore>,
    id: i64,
    name: String,
) -> AppResult<()> {
    config.rename_group(id, &name).await?;
    Ok(())
}

#[tauri::command]
pub async fn delete_project_group(config: State<'_, ConfigStore>, id: i64) -> AppResult<()> {
    config.delete_group(id).await?;
    Ok(())
}

#[tauri::command]
pub async fn set_project_group_order(
    config: State<'_, ConfigStore>,
    id: i64,
    sort_order: i64,
) -> AppResult<()> {
    config.set_group_order(id, sort_order).await?;
    Ok(())
}

#[tauri::command]
pub async fn set_repo_group(
    config: State<'_, ConfigStore>,
    path: String,
    group_id: Option<i64>,
    sort_order: i64,
) -> AppResult<()> {
    config.set_repo_group(&path, group_id, sort_order).await?;
    Ok(())
}

#[tauri::command]
pub async fn get_setting(config: State<'_, ConfigStore>, key: String) -> AppResult<Option<String>> {
    Ok(config.get_setting(&key).await?)
}

#[tauri::command]
pub async fn set_setting(
    config: State<'_, ConfigStore>,
    key: String,
    value: String,
) -> AppResult<()> {
    config.set_setting(&key, &value).await?;
    Ok(())
}
