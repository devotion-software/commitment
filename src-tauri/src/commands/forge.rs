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

/// A saved repository My pull requests asks about.
struct MyPrsRepo {
    path: String,
    name: String,
    /// `owner/repo`, lowercased (how a forge-wide search names it).
    slug: String,
    forge: Box<dyn crate::forge::ForgeProvider>,
    me: String,
}

impl MyPrsRepo {
    /// Its pull requests in `found` (role, pull request) as list items, with
    /// the checks of your own.
    async fn items(
        &self,
        found: impl IntoIterator<Item = (&'static str, PullRequest)>,
    ) -> Vec<MyPullRequest> {
        let mut items = Vec::new();
        for (role, pr) in found {
            let ci = if role == "author" {
                let git_ref = pr.head_sha.as_deref().unwrap_or(&pr.source_branch);
                self.forge.get_ci_status(git_ref).await.ok()
            } else {
                None
            };
            items.push(MyPullRequest {
                repo_path: self.path.clone(),
                repo_name: self.name.clone(),
                role: role.to_string(),
                pr,
                ci,
            });
        }
        items
    }

    /// Every open pull request in the repository, keeping yours and the ones
    /// asking for your review.
    async fn listed(&self) -> Result<Vec<MyPullRequest>, String> {
        let prs = self
            .forge
            .list_pull_requests()
            .await
            .map_err(|e| AppError::from(e).message)?;
        let mine = prs.into_iter().filter_map(|pr| {
            let role = if is_me(&pr.author, &self.me) {
                "author"
            } else if pr.requested_reviewers.iter().any(|x| is_me(x, &self.me)) {
                "reviewer"
            } else {
                return None;
            };
            Some((role, pr))
        });
        Ok(self.items(mine).await)
    }
}

/// What one group of repositories gave: each repository's items, or why not.
type MyPrsOutcome = Vec<(String, String, Result<Vec<MyPullRequest>, String>)>;

/// One group's pull requests: a forge-wide search when the forge has one
/// (GitHub: two requests for the whole account), else each repository listed.
async fn my_prs_for(group: Vec<MyPrsRepo>) -> MyPrsOutcome {
    let searched = match group.first() {
        Some(first) => first.forge.my_open_pull_requests().await,
        None => None,
    };
    let mut out = Vec::new();
    match searched {
        Some(Ok(all)) => {
            for r in &group {
                let found = all
                    .iter()
                    .filter(|m| m.repo == r.slug)
                    .map(|m| (m.role, m.pr.clone()));
                let items = r.items(found.collect::<Vec<_>>()).await;
                out.push((r.path.clone(), r.name.clone(), Ok(items)));
            }
        }
        // No search, or it failed (an older GitHub Enterprise): list each.
        _ => {
            for r in &group {
                out.push((r.path.clone(), r.name.clone(), r.listed().await));
            }
        }
    }
    out
}

/// Your open pull requests — and ones waiting for your review — across every
/// saved repository with a forge and a linked account, with the checks of
/// your own. Repositories sharing a remote are asked once; on GitHub, one
/// search per account covers all of them.
#[tauri::command]
pub async fn my_pull_requests(
    config: State<'_, ConfigStore>,
    keychain: State<'_, AppKeychain>,
) -> AppResult<MyPullRequests> {
    let repos = config.list_recent_repos(500).await?;
    let list = config.list_accounts().await?;
    let mut seen = std::collections::HashSet::new();
    let mut problems = Vec::new();
    // GitHub repositories grouped by the account that reads them; every other
    // repository on its own.
    let mut groups: Vec<(Option<String>, Vec<MyPrsRepo>)> = Vec::new();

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
        let slug_key = format!("{}/{}", slug.owner.to_lowercase(), slug.repo.to_lowercase());
        if !seen.insert(format!("{}/{slug_key}", host.to_lowercase())) {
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
        let entry = MyPrsRepo {
            path: r.path,
            name: r.name,
            slug: slug_key,
            forge,
            me: account.username.clone(),
        };
        let group = (provider == crate::credentials::accounts::Provider::Github)
            .then(|| account.id.clone());
        match groups.iter_mut().find(|(g, _)| g.is_some() && *g == group) {
            Some((_, members)) => members.push(entry),
            None => groups.push((group, vec![entry])),
        }
    }

    // A few at a time: hundreds of requests at once trip the forges'
    // secondary rate limits.
    let gate = std::sync::Arc::new(tokio::sync::Semaphore::new(MY_PRS_AT_ONCE));
    let mut set = tokio::task::JoinSet::new();
    for (_, members) in groups {
        let gate = gate.clone();
        set.spawn(async move {
            let _turn = gate.acquire_owned().await;
            my_prs_for(members).await
        });
    }

    let mut items = Vec::new();
    while let Some(done) = set.join_next().await {
        let Ok(outcome) = done else { continue };
        for (repo_path, repo_name, out) in outcome {
            match out {
                Ok(mut found) => items.append(&mut found),
                Err(message) => problems.push(MyPullRequestsProblem {
                    repo_path,
                    repo_name,
                    message,
                }),
            }
        }
    }
    // Most recently updated first.
    items.sort_by(|a, b| b.pr.updated_at.cmp(&a.pr.updated_at));
    problems.sort_by(|a, b| a.repo_name.cmp(&b.repo_name));
    Ok(MyPullRequests { items, problems })
}

#[cfg(test)]
mod my_prs_tests {
    use super::{is_me, my_prs_for, MyPrsRepo};
    use crate::error::CommitmentError;
    use crate::forge::{
        CiStatus, ForgeProvider, MergeMethod, MyOpenPull, PullRequest, ReviewComment,
    };
    use crate::git::dto::FileDiff;
    use async_trait::async_trait;

    fn pr(number: u64, author: &str, reviewers: &[&str]) -> PullRequest {
        PullRequest {
            number,
            title: format!("PR {number}"),
            state: "open".into(),
            author: author.into(),
            source_branch: format!("b{number}"),
            target_branch: "main".into(),
            web_url: String::new(),
            draft: false,
            body: String::new(),
            created_at: String::new(),
            updated_at: String::new(),
            labels: vec![],
            requested_reviewers: reviewers.iter().map(|r| r.to_string()).collect(),
            comment_count: None,
            has_conflicts: None,
            from_fork: None,
            head_sha: None,
        }
    }

    /// A forge whose search finds `search` (None: it has none; Some(None):
    /// it fails), and whose repository lists `listed`.
    struct Fake {
        search: Option<Option<Vec<MyOpenPull>>>,
        listed: Vec<PullRequest>,
    }

    #[async_trait]
    impl ForgeProvider for Fake {
        async fn list_pull_requests(&self) -> Result<Vec<PullRequest>, CommitmentError> {
            Ok(self.listed.clone())
        }
        async fn my_open_pull_requests(&self) -> Option<Result<Vec<MyOpenPull>, CommitmentError>> {
            self.search
                .clone()
                .map(|found| found.ok_or_else(|| CommitmentError::Network("search is off".into())))
        }
        async fn get_pr_diff(&self, _: u64) -> Result<Vec<FileDiff>, CommitmentError> {
            Ok(vec![])
        }
        async fn get_ci_status(&self, _: &str) -> Result<CiStatus, CommitmentError> {
            Ok(CiStatus {
                state: "success".into(),
                checks: vec![],
            })
        }
        async fn list_comments(&self, _: u64) -> Result<Vec<ReviewComment>, CommitmentError> {
            Ok(vec![])
        }
        async fn post_comment(&self, _: u64, _: &str) -> Result<(), CommitmentError> {
            Ok(())
        }
        async fn merge_pr(&self, _: u64, _: MergeMethod) -> Result<(), CommitmentError> {
            Ok(())
        }
        async fn create_pr(
            &self,
            _: &str,
            _: &str,
            _: &str,
            _: &str,
            _: bool,
        ) -> Result<PullRequest, CommitmentError> {
            Err(crate::forge::unsupported("Creating"))
        }
    }

    fn repo(slug: &str, forge: Fake) -> MyPrsRepo {
        MyPrsRepo {
            path: format!("/code/{slug}"),
            name: slug.into(),
            slug: slug.into(),
            forge: Box::new(forge),
            me: "me".into(),
        }
    }

    fn summary(out: &super::MyPrsOutcome) -> Vec<(String, u64, String, bool)> {
        out.iter()
            .flat_map(|(_, _, r)| r.as_ref().unwrap().iter())
            .map(|i| {
                (
                    i.repo_name.clone(),
                    i.pr.number,
                    i.role.clone(),
                    i.ci.is_some(),
                )
            })
            .collect()
    }

    #[tokio::test]
    async fn one_search_is_shared_out_to_each_saved_repository() {
        let found = vec![
            MyOpenPull {
                repo: "acme/web".into(),
                role: "author",
                pr: pr(1, "me", &[]),
            },
            MyOpenPull {
                repo: "acme/api".into(),
                role: "reviewer",
                pr: pr(2, "ann", &[]),
            },
            // A repository that isn't saved here: left out.
            MyOpenPull {
                repo: "acme/other".into(),
                role: "author",
                pr: pr(3, "me", &[]),
            },
        ];
        let searching = |listed| Fake {
            search: Some(Some(found.clone())),
            listed,
        };
        let out = my_prs_for(vec![
            // Listing would find something else: the search is what's used.
            repo("acme/web", searching(vec![pr(7, "me", &[])])),
            repo("acme/api", searching(vec![])),
        ])
        .await;
        assert_eq!(
            summary(&out),
            vec![
                ("acme/web".into(), 1, "author".into(), true),
                ("acme/api".into(), 2, "reviewer".into(), false),
            ]
        );
    }

    #[tokio::test]
    async fn without_a_search_or_when_it_fails_each_repository_is_listed() {
        let listed = || vec![pr(4, "Me", &[]), pr(5, "ann", &["me"]), pr(6, "bob", &[])];
        for search in [None, Some(None)] {
            let out = my_prs_for(vec![repo(
                "acme/web",
                Fake {
                    search,
                    listed: listed(),
                },
            )])
            .await;
            assert_eq!(
                summary(&out),
                vec![
                    ("acme/web".into(), 4, "author".into(), true),
                    ("acme/web".into(), 5, "reviewer".into(), false),
                ]
            );
        }
    }

    #[test]
    fn matches_your_login_ignoring_case() {
        assert!(is_me("JHerbert", "jherbert"));
        assert!(!is_me("someone", "jherbert"));
        assert!(!is_me("", ""));
    }
}

/// Make a new, empty repository on a linked GitHub account (Publish to
/// GitHub…); the page then adds it as a remote and pushes.
#[tauri::command]
pub async fn create_forge_repo(
    config: State<'_, ConfigStore>,
    keychain: State<'_, AppKeychain>,
    account_id: String,
    name: String,
    private: bool,
    description: Option<String>,
) -> AppResult<crate::forge::repos::RemoteRepo> {
    let list = config.list_accounts().await?;
    let account = list
        .iter()
        .find(|a| a.id == account_id)
        .ok_or_else(|| AppError::new("NO_ACCOUNT", "that account isn't linked any more"))?;
    if account.provider != crate::credentials::accounts::Provider::Github {
        return Err(crate::forge::unsupported("Making a repository there").into());
    }
    let token = crate::credentials::tokens::access_token(keychain.inner(), account)
        .await?
        .ok_or_else(|| AppError::new("NO_TOKEN", "no sign-in stored for this account"))?;
    Ok(crate::forge::repos::create_github_repo(
        &account.host,
        &token,
        &name,
        private,
        description.as_deref(),
    )
    .await?)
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
