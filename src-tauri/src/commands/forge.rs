//! Forge (PR/MR/CI) Tauri commands.

use tauri::State;

use crate::commands::credentials::AppKeychain;
use crate::credentials::accounts::{self, parse_host};
use crate::credentials::keychain::SecretKind;
use crate::db::ConfigStore;
use crate::error::{AppError, AppResult};
use crate::forge::{
    build_provider, detect_provider, parse_slug, CiStatus, ForgeConfig, ForgeProvider, MergeMethod,
    PullRequest, ReviewComment,
};
use crate::git::dto::FileDiff;
use crate::git::{remote, RepoRegistry};

/// True when the repo's origin maps to a known forge — the UI shows/hides the
/// PR panel based on this.
#[tauri::command]
pub fn has_forge(registry: State<RepoRegistry>, path: String) -> AppResult<bool> {
    let url = registry
        .with_repo(&path, |repo| Ok(remote::remote_url(repo, "origin")))
        .ok()
        .flatten();
    Ok(match url {
        Some(u) => detect_provider(&u) != crate::credentials::accounts::Provider::Generic,
        None => false,
    })
}

/// Build a provider for the repo's origin remote, resolving the token from a
/// linked account for that host.
async fn provider_for(
    registry: &RepoRegistry,
    config: &ConfigStore,
    keychain: &AppKeychain,
    path: &str,
) -> AppResult<Box<dyn ForgeProvider>> {
    let url = registry
        .with_repo(path, |repo| Ok(remote::remote_url(repo, "origin")))?
        .ok_or_else(|| AppError::new("NO_REMOTE", "repository has no 'origin' remote"))?;

    let provider = detect_provider(&url);
    if provider == crate::credentials::accounts::Provider::Generic {
        return Err(AppError::new(
            "NO_FORGE",
            "this remote is not a supported forge",
        ));
    }
    let slug =
        parse_slug(&url).ok_or_else(|| AppError::new("BAD_REMOTE", "cannot parse owner/repo"))?;
    let host = parse_host(&url).unwrap_or_default();

    // Find a linked account for this host and read its token.
    let list = config.list_accounts().await?;
    let account = accounts::resolve(&list, &url, None)
        .ok_or_else(|| AppError::new("NO_ACCOUNT", "no linked account for this forge"))?;
    let token = keychain
        .get(SecretKind::Token, &account.id)?
        .ok_or_else(|| AppError::new("NO_TOKEN", "no token stored for this account"))?;

    build_provider(ForgeConfig {
        provider,
        host,
        owner: slug.owner,
        repo: slug.repo,
        token,
    })
    .ok_or_else(|| AppError::new("NO_FORGE", "unsupported forge"))
}

#[tauri::command]
pub async fn list_pull_requests(
    registry: State<'_, RepoRegistry>,
    config: State<'_, ConfigStore>,
    keychain: State<'_, AppKeychain>,
    path: String,
) -> AppResult<Vec<PullRequest>> {
    let provider = provider_for(&registry, &config, &keychain, &path).await?;
    Ok(provider.list_pull_requests().await?)
}

#[tauri::command]
pub async fn get_pr_diff(
    registry: State<'_, RepoRegistry>,
    config: State<'_, ConfigStore>,
    keychain: State<'_, AppKeychain>,
    path: String,
    number: u64,
) -> AppResult<Vec<FileDiff>> {
    let provider = provider_for(&registry, &config, &keychain, &path).await?;
    Ok(provider.get_pr_diff(number).await?)
}

#[tauri::command]
pub async fn get_ci_status(
    registry: State<'_, RepoRegistry>,
    config: State<'_, ConfigStore>,
    keychain: State<'_, AppKeychain>,
    path: String,
    git_ref: String,
) -> AppResult<CiStatus> {
    let provider = provider_for(&registry, &config, &keychain, &path).await?;
    Ok(provider.get_ci_status(&git_ref).await?)
}

#[tauri::command]
pub async fn get_pr_comments(
    registry: State<'_, RepoRegistry>,
    config: State<'_, ConfigStore>,
    keychain: State<'_, AppKeychain>,
    path: String,
    number: u64,
) -> AppResult<Vec<ReviewComment>> {
    let provider = provider_for(&registry, &config, &keychain, &path).await?;
    Ok(provider.list_comments(number).await?)
}

#[tauri::command]
pub async fn get_pr_reviews(
    registry: State<'_, RepoRegistry>,
    config: State<'_, ConfigStore>,
    keychain: State<'_, AppKeychain>,
    path: String,
    number: u64,
) -> AppResult<Vec<crate::forge::Review>> {
    let provider = provider_for(&registry, &config, &keychain, &path).await?;
    Ok(provider.list_reviews(number).await?)
}

#[tauri::command]
pub async fn post_pr_comment(
    registry: State<'_, RepoRegistry>,
    config: State<'_, ConfigStore>,
    keychain: State<'_, AppKeychain>,
    path: String,
    number: u64,
    body: String,
) -> AppResult<()> {
    let provider = provider_for(&registry, &config, &keychain, &path).await?;
    provider.post_comment(number, &body).await?;
    Ok(())
}

#[tauri::command]
pub async fn merge_pr(
    registry: State<'_, RepoRegistry>,
    config: State<'_, ConfigStore>,
    keychain: State<'_, AppKeychain>,
    path: String,
    number: u64,
    method: String,
) -> AppResult<()> {
    let provider = provider_for(&registry, &config, &keychain, &path).await?;
    provider
        .merge_pr(number, MergeMethod::from_str(&method))
        .await?;
    Ok(())
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn create_pr(
    registry: State<'_, RepoRegistry>,
    config: State<'_, ConfigStore>,
    keychain: State<'_, AppKeychain>,
    path: String,
    title: String,
    body: String,
    source: String,
    target: String,
) -> AppResult<PullRequest> {
    let provider = provider_for(&registry, &config, &keychain, &path).await?;
    Ok(provider.create_pr(&title, &body, &source, &target).await?)
}
