//! Secret-detection Tauri commands.

use std::collections::HashSet;

use tauri::State;

use crate::db::ConfigStore;
use crate::error::AppResult;
use crate::git::RepoRegistry;
use crate::secrets::all_rule_infos;
use crate::secrets::rules::RuleInfo;
use crate::secrets::scanner::{scan_staged, SecretFinding};

/// List all detection rules (for the settings UI).
#[tauri::command(async)]
pub fn list_secret_rules() -> AppResult<Vec<RuleInfo>> {
    Ok(all_rule_infos())
}

/// Rule ids currently disabled for a repo.
#[tauri::command]
pub async fn get_disabled_secret_rules(
    config: State<'_, ConfigStore>,
    path: String,
) -> AppResult<Vec<String>> {
    Ok(config.disabled_secret_rules(&path).await?)
}

/// Set the disabled-rule set for a repo.
#[tauri::command]
pub async fn set_disabled_secret_rules(
    config: State<'_, ConfigStore>,
    path: String,
    rule_ids: Vec<String>,
) -> AppResult<()> {
    config.set_disabled_secret_rules(&path, &rule_ids).await?;
    Ok(())
}

/// Scan the staged changes for likely secrets, honouring the repo's disabled
/// rules. Called by the commit UI before creating a commit.
#[tauri::command]
pub async fn scan_staged_secrets(
    registry: State<'_, RepoRegistry>,
    config: State<'_, ConfigStore>,
    path: String,
) -> AppResult<Vec<SecretFinding>> {
    let disabled: HashSet<String> = config
        .disabled_secret_rules(&path)
        .await?
        .into_iter()
        .collect();
    // On a blocking thread, off the lock: the whole staged diff, through
    // every rule.
    Ok(registry
        .detached(&path, move |repo| scan_staged(repo, &disabled))
        .await?)
}
