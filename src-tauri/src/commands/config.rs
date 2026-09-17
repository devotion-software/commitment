//! Session / config / settings Tauri commands.

use tauri::State;

use crate::db::{ConfigStore, RecentRepo, SessionState};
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
