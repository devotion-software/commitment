//! Forge (PR/MR/CI) Tauri commands.

use tauri::State;

use crate::commands::credentials::AppKeychain;
use crate::credentials::accounts::{self, parse_host};
use crate::db::ConfigStore;
use crate::error::{AppError, AppResult};
use crate::forge::{
    build_provider, detect_provider, detect_provider_with, parse_slug, CiJob, CiRun, CiStatus,
    ForgeConfig, ForgeProvider, MergeMethod, PullRequest, PullRequestPage, ReviewComment,
};
use crate::git::dto::FileDiff;
use crate::git::{remote, RepoRegistry};

/// True when the repo's origin maps to a known forge — the UI shows/hides the
/// PR panel based on this.
#[tauri::command(async)]
pub async fn has_forge(
    registry: State<'_, RepoRegistry>,
    config: State<'_, ConfigStore>,
    path: String,
) -> AppResult<bool> {
    let url = registry
        .with_repo(&path, |repo| Ok(remote::remote_url(repo, "origin")))
        .ok()
        .flatten();
    let Some(u) = url else { return Ok(false) };
    if detect_provider(&u) != crate::credentials::accounts::Provider::Generic {
        return Ok(true);
    }
    let list = config.list_accounts().await.unwrap_or_default();
    Ok(detect_provider_with(&list, &u) != crate::credentials::accounts::Provider::Generic)
}

/// Build a provider for the repo's origin remote, resolving the token from a
/// linked account for that host.
async fn provider_for(
    registry: &RepoRegistry,
    config: &ConfigStore,
    keychain: &AppKeychain,
    path: &str,
) -> AppResult<Box<dyn ForgeProvider>> {
    // Off the lock (a long rebase or fetch can hold it), on a blocking thread.
    let url = registry
        .detached(path, |repo| Ok(remote::remote_url(repo, "origin")))
        .await?
        .ok_or_else(|| AppError::new("NO_REMOTE", "repository has no 'origin' remote"))?;

    let list = config.list_accounts().await?;
    let provider = detect_provider_with(&list, &url);
    if provider == crate::credentials::accounts::Provider::Generic {
        return Err(AppError::new(
            "NO_FORGE",
            "this remote is not a supported forge",
        ));
    }
    let slug =
        parse_slug(&url).ok_or_else(|| AppError::new("BAD_REMOTE", "cannot parse owner/repo"))?;

    // Find a linked account for this host and read its token.
    let preferred = config.repo_account(path).await;
    let account = accounts::resolve(&list, &url, preferred.as_deref())
        .ok_or_else(|| AppError::new("NO_ACCOUNT", "no linked account for this forge"))?;
    let token = crate::credentials::tokens::access_token(keychain, account)
        .await?
        .ok_or_else(|| AppError::new("NO_TOKEN", "no token stored for this account"))?;

    // The account's host: it keeps a port or plain http the remote doesn't say.
    build_provider(ForgeConfig {
        provider,
        host: account.host.clone(),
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

/// One page of merged / closed pull requests, maybe searched; `cursor` is the
/// previous page's `next`.
#[tauri::command]
pub async fn list_pull_request_page(
    registry: State<'_, RepoRegistry>,
    config: State<'_, ConfigStore>,
    keychain: State<'_, AppKeychain>,
    path: String,
    state: String,
    query: Option<String>,
    cursor: Option<String>,
) -> AppResult<PullRequestPage> {
    let provider = provider_for(&registry, &config, &keychain, &path).await?;
    Ok(provider
        .list_pull_request_page(&state, query.as_deref().unwrap_or(""), cursor.as_deref())
        .await?)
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

/// An image from a pull request's comments, signed in where the forge needs
/// it, as a `data:` URL.
#[tauri::command]
pub async fn fetch_forge_image(
    registry: State<'_, RepoRegistry>,
    config: State<'_, ConfigStore>,
    keychain: State<'_, AppKeychain>,
    path: String,
    url: String,
) -> AppResult<crate::forge::FetchedImage> {
    let provider = provider_for(&registry, &config, &keychain, &path).await?;
    Ok(provider.fetch_image(&url).await?)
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

/// Approve, request changes or comment, as a review.
#[tauri::command]
pub async fn submit_review(
    registry: State<'_, RepoRegistry>,
    config: State<'_, ConfigStore>,
    keychain: State<'_, AppKeychain>,
    path: String,
    number: u64,
    verdict: crate::forge::ReviewVerdict,
    body: String,
) -> AppResult<()> {
    let provider = provider_for(&registry, &config, &keychain, &path).await?;
    provider.submit_review(number, verdict, &body).await?;
    Ok(())
}

/// Close a pull request without merging, or reopen it.
#[tauri::command]
pub async fn set_pr_open(
    registry: State<'_, RepoRegistry>,
    config: State<'_, ConfigStore>,
    keychain: State<'_, AppKeychain>,
    path: String,
    number: u64,
    open: bool,
) -> AppResult<()> {
    let provider = provider_for(&registry, &config, &keychain, &path).await?;
    provider.set_open(number, open).await?;
    Ok(())
}

/// Take a pull request out of draft.
#[tauri::command]
pub async fn mark_pr_ready(
    registry: State<'_, RepoRegistry>,
    config: State<'_, ConfigStore>,
    keychain: State<'_, AppKeychain>,
    path: String,
    number: u64,
) -> AppResult<()> {
    let provider = provider_for(&registry, &config, &keychain, &path).await?;
    provider.mark_ready(number).await?;
    Ok(())
}

/// Merge a pull request by itself once its checks pass, or stop that.
#[tauri::command]
pub async fn set_pr_auto_merge(
    registry: State<'_, RepoRegistry>,
    config: State<'_, ConfigStore>,
    keychain: State<'_, AppKeychain>,
    path: String,
    number: u64,
    method: String,
    on: bool,
) -> AppResult<()> {
    let provider = provider_for(&registry, &config, &keychain, &path).await?;
    provider
        .set_auto_merge(number, MergeMethod::from_str(&method), on)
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
    draft: Option<bool>,
) -> AppResult<PullRequest> {
    let provider = provider_for(&registry, &config, &keychain, &path).await?;
    Ok(provider
        .create_pr(&title, &body, &source, &target, draft.unwrap_or(false))
        .await?)
}

/// One of your pull requests, from any saved repository.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MyPullRequest {
    /// The saved repository it was found through.
    pub repo_path: String,
    pub repo_name: String,
    /// "author" (yours) or "reviewer" (your review was asked for).
    pub role: String,
    pub pr: PullRequest,
    /// Its checks (yours only — someone else's are theirs to watch).
    pub ci: Option<CiStatus>,
}

/// A repository whose pull requests couldn't be read, and why.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MyPullRequestsProblem {
    pub repo_path: String,
    pub repo_name: String,
    pub message: String,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MyPullRequests {
    pub items: Vec<MyPullRequest>,
    pub problems: Vec<MyPullRequestsProblem>,
}

/// How many repositories My pull requests asks at once.
const MY_PRS_AT_ONCE: usize = 6;

/// Whether `login` is `me` (forges compare user names case-insensitively).
fn is_me(login: &str, me: &str) -> bool {
    !me.is_empty() && login.eq_ignore_ascii_case(me)
}

/// Your open pull requests — and ones waiting for your review — across every
/// saved repository with a forge and a linked account, with the checks of
/// your own. Repositories sharing a remote are asked once.
#[tauri::command]
pub async fn my_pull_requests(
    config: State<'_, ConfigStore>,
    keychain: State<'_, AppKeychain>,
) -> AppResult<MyPullRequests> {
    let repos = config.list_recent_repos(500).await?;
    let list = config.list_accounts().await?;
    let mut seen = std::collections::HashSet::new();
    let mut set = tokio::task::JoinSet::new();
    let mut problems = Vec::new();
    // A few repositories at a time: hundreds of requests at once trip the
    // forges' secondary rate limits.
    let gate = std::sync::Arc::new(tokio::sync::Semaphore::new(MY_PRS_AT_ONCE));

    for r in repos {
        let path = r.path.clone();
        let url = tokio::task::spawn_blocking(move || {
            git2::Repository::open(&path)
                .ok()
                .and_then(|repo| remote::remote_url(&repo, "origin"))
        })
        .await
        .ok()
        .flatten();
        let Some(url) = url else { continue };
        let provider = detect_provider_with(&list, &url);
        if provider == crate::credentials::accounts::Provider::Generic {
            continue;
        }
        let Some(slug) = parse_slug(&url) else {
            continue;
        };
        let host = parse_host(&url).unwrap_or_default();
        let key = format!(
            "{}/{}/{}",
            host.to_lowercase(),
            slug.owner.to_lowercase(),
            slug.repo.to_lowercase()
        );
        if !seen.insert(key) {
            continue;
        }
        let preferred = config.repo_account(&r.path).await;
        let Some(account) = accounts::resolve(&list, &url, preferred.as_deref()).cloned() else {
            problems.push(MyPullRequestsProblem {
                repo_path: r.path,
                repo_name: r.name,
                message: format!("No account linked for {host}."),
            });
            continue;
        };
        let token = crate::credentials::tokens::access_token(keychain.inner(), &account)
            .await
            .ok()
            .flatten();
        let Some(token) = token else {
            problems.push(MyPullRequestsProblem {
                repo_path: r.path,
                repo_name: r.name,
                message: format!("No sign-in stored for {} on {host}.", account.username),
            });
            continue;
        };
        let Some(forge) = build_provider(ForgeConfig {
            provider,
            host: account.host.clone(),
            owner: slug.owner,
            repo: slug.repo,
            token,
        }) else {
            continue;
        };
        let me = account.username.clone();
        let gate = gate.clone();
        set.spawn(async move {
            let _turn = gate.acquire_owned().await;
            let prs = forge.list_pull_requests().await;
            let out = match prs {
                Err(e) => Err(AppError::from(e).message),
                Ok(prs) => {
                    let mut items = Vec::new();
                    for pr in prs {
                        let role = if is_me(&pr.author, &me) {
                            "author"
                        } else if pr.requested_reviewers.iter().any(|x| is_me(x, &me)) {
                            "reviewer"
                        } else {
                            continue;
                        };
                        let ci = if role == "author" {
                            let git_ref = pr.head_sha.as_deref().unwrap_or(&pr.source_branch);
                            forge.get_ci_status(git_ref).await.ok()
                        } else {
                            None
                        };
                        items.push(MyPullRequest {
                            repo_path: r.path.clone(),
                            repo_name: r.name.clone(),
                            role: role.to_string(),
                            pr,
                            ci,
                        });
                    }
                    Ok(items)
                }
            };
            (r.path, r.name, out)
        });
    }

    let mut items = Vec::new();
    while let Some(done) = set.join_next().await {
        let Ok((repo_path, repo_name, out)) = done else {
            continue;
        };
        match out {
            Ok(mut found) => items.append(&mut found),
            Err(message) => problems.push(MyPullRequestsProblem {
                repo_path,
                repo_name,
                message,
            }),
        }
    }
    // Most recently updated first.
    items.sort_by(|a, b| b.pr.updated_at.cmp(&a.pr.updated_at));
    problems.sort_by(|a, b| a.repo_name.cmp(&b.repo_name));
    Ok(MyPullRequests { items, problems })
}

#[cfg(test)]
mod my_prs_tests {
    use super::is_me;

    #[test]
    fn matches_your_login_ignoring_case() {
        assert!(is_me("JHerbert", "jherbert"));
        assert!(!is_me("someone", "jherbert"));
        assert!(!is_me("", ""));
    }
}

/// The repositories a linked account can reach on its forge, most recently
/// active first — for picking one to clone.
#[tauri::command]
pub async fn list_account_repos(
    config: State<'_, ConfigStore>,
    keychain: State<'_, AppKeychain>,
    account_id: String,
) -> AppResult<Vec<crate::forge::repos::RemoteRepo>> {
    let list = config.list_accounts().await?;
    let account = list
        .iter()
        .find(|a| a.id == account_id)
        .ok_or_else(|| AppError::new("NO_ACCOUNT", "that account isn't linked any more"))?;
    let token = crate::credentials::tokens::access_token(keychain.inner(), account)
        .await?
        .ok_or_else(|| AppError::new("NO_TOKEN", "no sign-in stored for this account"))?;
    Ok(crate::forge::repos::list_repos(account.provider, &account.host, &token).await?)
}
