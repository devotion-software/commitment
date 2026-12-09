//! Notification opt-in Tauri commands.

use tauri::{AppHandle, State};

use crate::db::ConfigStore;
use crate::error::AppResult;
use crate::notifications::{poller, NotifyKinds};

#[tauri::command]
pub async fn get_notification_optin(
    config: State<'_, ConfigStore>,
    path: String,
) -> AppResult<bool> {
    Ok(config.notification_optin(&path).await?)
}

#[tauri::command]
pub async fn set_notification_optin(
    config: State<'_, ConfigStore>,
    path: String,
    enabled: bool,
) -> AppResult<()> {
    config.set_notification_optin(&path, enabled).await?;
    Ok(())
}

#[tauri::command]
pub async fn get_notify_kinds(config: State<'_, ConfigStore>) -> AppResult<NotifyKinds> {
    Ok(config.notify_kinds().await?)
}

#[tauri::command]
pub async fn set_notify_kinds(config: State<'_, ConfigStore>, kinds: NotifyKinds) -> AppResult<()> {
    config.set_notify_kinds(&kinds).await?;
    Ok(())
}

/// Trigger an immediate background poll (used by a manual "check now" action).
#[tauri::command]
pub async fn poll_now(app: AppHandle) -> AppResult<()> {
    poller::poll_once(&app).await;
    Ok(())
}
