//! Forge (PR/MR/CI) Tauri commands.

use tauri::State;

use crate::commands::credentials::AppKeychain;
use crate::credentials::accounts::{self, parse_host};
use crate::credentials::keychain::SecretKind;
use crate::db::ConfigStore;
use crate::error::{AppError, AppResult};
use crate::forge::{
    build_provider, detect_provider, parse_slug, CiJob, CiRun, CiStatus, ForgeConfig,
    ForgeProvider, MergeMethod, PullRequest, ReviewComment,
};
use crate::git::dto::FileDiff;
use crate::git::{remote, RepoRegistry};

/// True when the repo's origin maps to a known forge — the UI shows/hides the
/// PR panel based on this.
#[tauri::command(async)]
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
    state: Option<String>,
) -> AppResult<Vec<PullRequest>> {
    let provider = provider_for(&registry, &config, &keychain, &path).await?;
    let state = state.unwrap_or_else(|| "open".into());
    Ok(provider.list_pull_requests_in(&state).await?)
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

/// Recent CI runs (GitHub Actions runs / GitLab pipelines), on `branch`
/// when given.
#[tauri::command]
pub async fn list_ci_runs(
    registry: State<'_, RepoRegistry>,
    config: State<'_, ConfigStore>,
    keychain: State<'_, AppKeychain>,
    path: String,
    branch: Option<String>,
) -> AppResult<Vec<CiRun>> {
    let provider = provider_for(&registry, &config, &keychain, &path).await?;
    Ok(provider.list_ci_runs(branch.as_deref()).await?)
}

#[tauri::command]
pub async fn list_ci_jobs(
    registry: State<'_, RepoRegistry>,
    config: State<'_, ConfigStore>,
    keychain: State<'_, AppKeychain>,
    path: String,
    run_id: String,
) -> AppResult<Vec<CiJob>> {
    let provider = provider_for(&registry, &config, &keychain, &path).await?;
    Ok(provider.list_ci_jobs(&run_id).await?)
}

#[tauri::command]
pub async fn get_ci_job_log(
    registry: State<'_, RepoRegistry>,
    config: State<'_, ConfigStore>,
    keychain: State<'_, AppKeychain>,
    path: String,
    job_id: String,
) -> AppResult<String> {
    let provider = provider_for(&registry, &config, &keychain, &path).await?;
    Ok(provider.get_ci_job_log(&job_id).await?)
}

#[tauri::command]
pub async fn rerun_ci_run(
    registry: State<'_, RepoRegistry>,
    config: State<'_, ConfigStore>,
    keychain: State<'_, AppKeychain>,
    path: String,
    run_id: String,
    failed_only: bool,
) -> AppResult<()> {
    let provider = provider_for(&registry, &config, &keychain, &path).await?;
    Ok(provider.rerun_ci_run(&run_id, failed_only).await?)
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
pub async fn get_pr_details(
    registry: State<'_, RepoRegistry>,
    config: State<'_, ConfigStore>,
    keychain: State<'_, AppKeychain>,
    path: String,
    number: u64,
) -> AppResult<crate::forge::PrDetails> {
    let provider = provider_for(&registry, &config, &keychain, &path).await?;
    Ok(provider.pr_details(number).await?)
}

#[tauri::command]
pub async fn resolve_pr_thread(
    registry: State<'_, RepoRegistry>,
    config: State<'_, ConfigStore>,
    keychain: State<'_, AppKeychain>,
    path: String,
    number: u64,
    thread_id: String,
    resolved: bool,
) -> AppResult<()> {
    let provider = provider_for(&registry, &config, &keychain, &path).await?;
    Ok(provider
        .resolve_thread(number, &thread_id, resolved)
        .await?)
}

#[tauri::command]
pub async fn reply_pr_thread(
    registry: State<'_, RepoRegistry>,
    config: State<'_, ConfigStore>,
    keychain: State<'_, AppKeychain>,
    path: String,
    number: u64,
    thread_id: String,
    body: String,
) -> AppResult<()> {
    let provider = provider_for(&registry, &config, &keychain, &path).await?;
    Ok(provider.reply_to_thread(number, &thread_id, &body).await?)
}

#[tauri::command]
pub async fn request_pr_review(
    registry: State<'_, RepoRegistry>,
    config: State<'_, ConfigStore>,
    keychain: State<'_, AppKeychain>,
    path: String,
    number: u64,
    reviewers: Vec<String>,
) -> AppResult<()> {
    let provider = provider_for(&registry, &config, &keychain, &path).await?;
    Ok(provider.request_review(number, &reviewers).await?)
}

#[tauri::command]
pub async fn rerun_pr_checks(
    registry: State<'_, RepoRegistry>,
    config: State<'_, ConfigStore>,
    keychain: State<'_, AppKeychain>,
    path: String,
    number: u64,
    head_ref: String,
) -> AppResult<()> {
    let provider = provider_for(&registry, &config, &keychain, &path).await?;
    Ok(provider.rerun_failed_checks(number, &head_ref).await?)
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
