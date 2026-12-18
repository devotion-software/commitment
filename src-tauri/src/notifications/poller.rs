//! Background poller: periodically fetches each repository's current branch and
//! its forge activity, and dispatches native notifications for changes.

use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_notification::NotificationExt;

use git2::Repository;

use super::{BranchState, NotificationManager, NotifyKinds, PrState, RepoSnapshot};
use crate::commands::credentials::AppKeychain;
use crate::credentials::accounts::{self, parse_host, Provider};
use crate::db::ConfigStore;
use crate::error::CommitmentError;
use crate::forge::{build_provider, parse_slug, ForgeConfig, ForgeProvider};
use crate::git::{remote, RepoRegistry};

/// Event emitted to the frontend when background monitoring sees activity, so
/// the relevant tab can refresh its PR panel.
pub const FORGE_ACTIVITY_EVENT: &str = "forge-activity";

/// Poll interval for background monitoring.
const POLL_INTERVAL: Duration = Duration::from_secs(120);

/// Spawn the background polling loop.
pub fn spawn(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        // A short initial delay so startup is not slowed by network calls.
        tokio::time::sleep(Duration::from_secs(15)).await;
        loop {
            poll_once(&app).await;
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    });
}

/// Build a forge provider for a repo path (background variant of the command
/// helper), with the account's username so "your" pull requests can be told
/// apart. `None` when there is no forge/account/token.
async fn provider_for(
    app: &AppHandle,
    path: &str,
) -> Option<(Box<dyn ForgeProvider>, String, String)> {
    let registry = app.state::<RepoRegistry>();
    let config = app.state::<ConfigStore>();
    let keychain = app.state::<AppKeychain>();

    let url = registry
        .with_repo(path, |repo| Ok(remote::remote_url(repo, "origin")))
        .ok()
        .flatten()?;
    let list = config.list_accounts().await.ok()?;
    let provider = crate::forge::detect_provider_with(&list, &url);
    if provider == Provider::Generic {
        return None;
    }
    let slug = parse_slug(&url)?;
    let host = parse_host(&url).unwrap_or_default();
    if backed_off(&host) {
        return None;
    }
    let preferred = config.repo_account(path).await;
    let account = accounts::resolve(&list, &url, preferred.as_deref())?;
    let username = account.username.clone();
    let token = crate::credentials::tokens::access_token(keychain.inner(), account)
        .await
        .ok()??;

    let p = build_provider(ForgeConfig {
        provider,
        host: account.host.clone(),
        owner: slug.owner,
        repo: slug.repo,
        token,
    })?;
    Some((p, username, host))
}

/// The snapshot from a forge's one-query poll (see `build_snapshot`).
fn snapshot_from_poll(
    polled: Vec<crate::forge::PolledPull>,
    username: &str,
    branch: Option<&str>,
    kinds: &NotifyKinds,
) -> (RepoSnapshot, bool) {
    let mut snapshot = RepoSnapshot::new();
    let covers = polled
        .iter()
        .any(|p| Some(p.pr.source_branch.as_str()) == branch);
    for p in polled {
        let pr = p.pr;
        let mine =
            pr.author.eq_ignore_ascii_case(username) || Some(pr.source_branch.as_str()) == branch;
        snapshot.insert(
            pr.number,
            PrState {
                title: pr.title,
                state: pr.state,
                ci_state: if mine && (kinds.ci_failed || kinds.ci_passed) {
                    p.ci_state
                } else {
                    "none".to_string()
                },
                comment_count: if mine && kinds.comments {
                    p.others_comments
                } else {
                    0
                },
                mine,
            },
        );
    }
    (snapshot, covers)
}

/// Build the current snapshot for a repo from live forge data. A pull request
/// is yours when you opened it or it's for `branch`, the one checked out. The
/// flag says whether one is for `branch` (its notices then cover the branch).
///
/// A request that fails keeps the value from `previous` (the last poll), so a
/// passing blip — CI unreadable for one round, comments briefly 0 — doesn't
/// read as a change and announce the same failure or comments twice.
async fn build_snapshot(
    provider: &dyn ForgeProvider,
    username: &str,
    branch: Option<&str>,
    kinds: &NotifyKinds,
    previous: Option<&RepoSnapshot>,
) -> Result<(RepoSnapshot, bool), CommitmentError> {
    // One query for the list, checks and comments, where the forge has one;
    // else the list, then each pull request of yours asked about.
    match provider.poll_open_pulls(username).await {
        Some(Ok(polled)) => return Ok(snapshot_from_poll(polled, username, branch, kinds)),
        Some(Err(e @ CommitmentError::RateLimited(_))) => return Err(e),
        Some(Err(_)) | None => {}
    }
    let prs = provider.list_pull_requests().await?;
    let mut snapshot = RepoSnapshot::new();
    let covers = prs.iter().any(|p| Some(p.source_branch.as_str()) == branch);
    for pr in prs {
        let mine =
            pr.author.eq_ignore_ascii_case(username) || Some(pr.source_branch.as_str()) == branch;
        let before = previous.and_then(|p| p.get(&pr.number));
        // Only look further into the ones that can say something.
        let ci_state = if mine && (kinds.ci_failed || kinds.ci_passed) {
            // By its commit: a fork's branch name means nothing here.
            let git_ref = pr.head_sha.as_deref().unwrap_or(&pr.source_branch);
            match provider.get_ci_status(git_ref).await {
                Ok(c) => c.state,
                Err(e @ CommitmentError::RateLimited(_)) => return Err(e),
                Err(_) => before.map_or_else(|| "none".to_string(), |b| b.ci_state.clone()),
            }
        } else {
            "none".to_string()
        };
        // Other people's comments only: yours aren't news to you. (The
        // list's own count includes yours, so the comments are read.)
        let comment_count = if mine && kinds.comments {
            match provider.list_comments(pr.number).await {
                Ok(c) => c
                    .iter()
                    .filter(|c| !c.system && !c.author.eq_ignore_ascii_case(username))
                    .count(),
                Err(e @ CommitmentError::RateLimited(_)) => return Err(e),
                Err(_) => before.map_or(0, |b| b.comment_count),
            }
        } else {
            0
        };
        snapshot.insert(
            pr.number,
            PrState {
                title: pr.title,
                state: pr.state,
                ci_state,
                comment_count,
                mine,
            },
        );
    }
    Ok((snapshot, covers))
}

/// Forge hosts that asked us to slow down, and when to ask them again.
static BACKOFF: std::sync::Mutex<Option<std::collections::HashMap<String, std::time::Instant>>> =
    std::sync::Mutex::new(None);

/// Whether `host` is still asking us to wait.
fn backed_off(host: &str) -> bool {
    let mut map = BACKOFF.lock().unwrap_or_else(|e| e.into_inner());
    let map = map.get_or_insert_with(Default::default);
    match map.get(host) {
        Some(until) if *until > std::time::Instant::now() => true,
        Some(_) => {
            map.remove(host);
            false
        }
        None => false,
    }
}

/// Leave `host` alone for `secs` (at least a minute, at most an hour).
fn back_off(host: &str, secs: u64) {
    let wait = Duration::from_secs(secs.clamp(60, 3600));
    let mut map = BACKOFF.lock().unwrap_or_else(|e| e.into_inner());
    map.get_or_insert_with(Default::default)
        .insert(host.to_string(), std::time::Instant::now() + wait);
}

/// The checked-out branch and its remote branch, if it has one: (branch,
/// remote name, remote branch's shorthand).
fn current_upstream(repo: &Repository) -> Option<(String, Option<(String, String)>)> {
    let head = repo.head().ok()?;
    if !head.is_branch() {
        return None;
    }
    let branch = head.shorthand()?.to_string();
    let refname = head.name()?.to_string();
    let upstream = repo
        .branch_upstream_remote(&refname)
        .ok()
        .and_then(|r| r.as_str().map(str::to_string))
        .zip(
            repo.find_branch(&branch, git2::BranchType::Local)
                .ok()
                .and_then(|b| b.upstream().ok())
                .and_then(|u| u.name().ok().flatten().map(str::to_string)),
        );
    Some((branch, upstream))
}

/// Where the branch stands against its remote copy, after a fetch.
fn read_branch(repo: &Repository, branch: &str, upstream: Option<&str>) -> BranchState {
    let mut state = BranchState {
        branch: branch.to_string(),
        upstream: upstream.map(str::to_string),
        ..Default::default()
    };
    let (Some(up), Ok(head)) = (upstream, repo.head()) else {
        return state;
    };
    let Some(local) = head.target() else {
        return state;
    };
    let Ok(remote_ref) = repo.find_branch(up, git2::BranchType::Remote) else {
        return state;
    };
    let Some(tip) = remote_ref.get().target() else {
        return state;
    };
    state.upstream_tip = Some(tip.to_string());
    if let Ok((_, behind)) = repo.graph_ahead_behind(local, tip) {
        state.behind = behind;
    }
    if state.behind > 0 {
        if let Ok(c) = repo.find_commit(tip) {
            state.newest = Some((
                c.summary().unwrap_or("").to_string(),
                c.author().name().unwrap_or("Someone").to_string(),
            ));
        }
    }
    state
}

/// Held for the length of a polling pass, so passes never overlap.
static POLLING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// A single polling pass over every repo with notifications on. One asked
/// for while another is running (a "Check for activity" click during the
/// background poll, or several clicks) waits for that one instead of
/// starting its own: two passes would fetch the same repos at once, and the
/// older one's snapshot landing last would bring back notices already seen.
pub async fn poll_once(app: &AppHandle) {
    let _pass = match POLLING.try_lock() {
        Ok(guard) => guard,
        Err(_) => {
            drop(POLLING.lock().await);
            return;
        }
    };
    poll_pass(app).await;
}

async fn poll_pass(app: &AppHandle) {
    let config = app.state::<ConfigStore>();
    let Ok(repos) = config.notification_repos().await else {
        return;
    };
    let kinds = config.notify_kinds().await.unwrap_or_default();
    let manager = app.state::<NotificationManager>();
    let registry = app.state::<RepoRegistry>();
    let keychain = app.state::<AppKeychain>();

    for path in repos {
        if !std::path::Path::new(&path).exists() {
            continue;
        }
        let repo_name = path.rsplit(['/', '\\']).next().unwrap_or(&path).to_string();
        let current = registry
            .with_repo(&path, |repo| Ok(current_upstream(repo)))
            .ok()
            .flatten();
        let branch = current.as_ref().map(|(b, _)| b.clone());
        let mut notices = Vec::new();

        // Fetch the branch's remote, to see whether there's anything to pull.
        let mut branch_state = None;
        if let Some((b, upstream)) = &current {
            if let (true, Some((remote_name, _))) = (kinds.new_commits, upstream) {
                let creds = crate::commands::git::resolve_creds(
                    &registry,
                    &config,
                    &keychain,
                    &path,
                    remote_name,
                )
                .await;
                let remote_name = remote_name.clone();
                let _ = registry
                    .detached(&path, move |repo| remote::fetch(repo, &remote_name, creds))
                    .await;
            }
            let (b, up) = (b.clone(), upstream.as_ref().map(|(_, u)| u.clone()));
            branch_state = registry
                .detached(&path, move |repo| Ok(read_branch(repo, &b, up.as_deref())))
                .await
                .ok();
        }

        if kinds.wants_forge() {
            if let Some((provider, username, host)) = provider_for(app, &path).await {
                let previous = manager.snapshot(&path);
                let built = build_snapshot(
                    provider.as_ref(),
                    &username,
                    branch.as_deref(),
                    &kinds,
                    previous.as_ref(),
                )
                .await;
                if let Err(CommitmentError::RateLimited(secs)) = &built {
                    // Other repos on this host wait too, until it says so.
                    back_off(&host, *secs);
                }
                if let Ok((snapshot, covered)) = built {
                    // The branch's own pipeline, when no pull request covers it.
                    if let Some(state) = branch_state.as_mut() {
                        if (kinds.ci_failed || kinds.ci_passed) && !covered {
                            state.ci_state = match provider.get_ci_status(&state.branch).await {
                                Ok(c) => Some(c.state),
                                // Unreadable this time: as it was.
                                Err(_) => manager
                                    .branch_state(&path)
                                    .filter(|b| b.branch == state.branch)
                                    .and_then(|b| b.ci_state)
                                    .or_else(|| Some("none".to_string())),
                            };
                        }
                    }
                    notices.extend(manager.observe(&path, &repo_name, snapshot));
                }
            }
        }
        if let Some(state) = branch_state {
            notices.extend(manager.observe_branch(&path, &repo_name, state));
        }

        let notices: Vec<_> = notices
            .into_iter()
            .filter(|n| kinds.allows(n.kind))
            .collect();
        if notices.is_empty() {
            continue;
        }
        for notice in &notices {
            let _ = app
                .notification()
                .builder()
                .title(&notice.title)
                .body(&notice.body)
                .show();
        }
        // Tell the frontend to refresh this repo's PR panel.
        let _ = app.emit(FORGE_ACTIVITY_EVENT, &path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forge::{CiStatus, MergeMethod, PullRequest, ReviewComment};
    use crate::git::dto::FileDiff;
    use crate::notifications::PrState;
    use async_trait::async_trait;

    /// One pull request of ours; its pipeline and comments can't be read.
    struct Flaky;

    #[async_trait]
    impl ForgeProvider for Flaky {
        async fn list_pull_requests(&self) -> Result<Vec<PullRequest>, CommitmentError> {
            Ok(vec![PullRequest {
                number: 1,
                title: "t".into(),
                state: "open".into(),
                author: "me".into(),
                source_branch: "feature".into(),
                target_branch: "main".into(),
                web_url: String::new(),
                draft: false,
                body: String::new(),
                created_at: String::new(),
                updated_at: String::new(),
                labels: vec![],
                requested_reviewers: vec![],
                comment_count: None,
                has_conflicts: None,
                from_fork: None,
                head_sha: None,
            }])
        }
        async fn get_pr_diff(&self, _: u64) -> Result<Vec<FileDiff>, CommitmentError> {
            Ok(vec![])
        }
        async fn get_ci_status(&self, _: &str) -> Result<CiStatus, CommitmentError> {
            Err(CommitmentError::Network("timed out".into()))
        }
        async fn list_comments(&self, _: u64) -> Result<Vec<ReviewComment>, CommitmentError> {
            Err(CommitmentError::Network("timed out".into()))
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
            Err(CommitmentError::Refused("no".into()))
        }
    }

    #[test]
    fn a_host_that_asked_us_to_wait_is_left_alone_until_then() {
        assert!(!backed_off("forge.test"));
        back_off("forge.test", 5);
        assert!(backed_off("forge.test"), "at least a minute");
        assert!(!backed_off("other.test"));
    }

    #[tokio::test]
    async fn a_pass_asked_for_during_another_waits_for_it() {
        let held = POLLING.lock().await;
        // A second caller can't start its own pass while one runs...
        assert!(POLLING.try_lock().is_err());
        let waiter = tokio::spawn(async {
            drop(POLLING.lock().await);
        });
        tokio::task::yield_now().await;
        assert!(!waiter.is_finished());
        // ...and is released when it ends.
        drop(held);
        waiter.await.unwrap();
        assert!(POLLING.try_lock().is_ok());
    }

    #[tokio::test]
    async fn a_failed_request_keeps_last_polls_values() {
        let kinds = NotifyKinds {
            ci_failed: true,
            ci_passed: true,
            comments: true,
            ..Default::default()
        };
        let mut previous = RepoSnapshot::new();
        previous.insert(
            1,
            PrState {
                title: "t".into(),
                state: "open".into(),
                ci_state: "failure".into(),
                comment_count: 4,
                mine: true,
            },
        );
        let (snap, _) = build_snapshot(&Flaky, "me", None, &kinds, Some(&previous))
            .await
            .unwrap();
        assert_eq!(snap[&1].ci_state, "failure");
        assert_eq!(snap[&1].comment_count, 4);
        // So the next poll that reads them again announces nothing new.
        assert!(crate::notifications::detect_changes("r", Some(&previous), &snap).is_empty());
    }

    /// Flaky's pull request, with comments from you and others.
    struct Chatty;

    #[async_trait]
    impl ForgeProvider for Chatty {
        async fn list_pull_requests(&self) -> Result<Vec<PullRequest>, CommitmentError> {
            let mut prs = Flaky.list_pull_requests().await?;
            // The list's own count includes yours.
            prs[0].comment_count = Some(3);
            Ok(prs)
        }
        async fn get_pr_diff(&self, _: u64) -> Result<Vec<FileDiff>, CommitmentError> {
            Ok(vec![])
        }
        async fn get_ci_status(&self, _: &str) -> Result<CiStatus, CommitmentError> {
            Err(CommitmentError::Network("timed out".into()))
        }
        async fn list_comments(&self, _: u64) -> Result<Vec<ReviewComment>, CommitmentError> {
            let c = |author: &str, system: bool| ReviewComment {
                system,
                id: String::new(),
                author: author.into(),
                body: String::new(),
                path: None,
                line: None,
                created_at: String::new(),
            };
            Ok(vec![c("Me", false), c("ana", false), c("bot", true)])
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
            Err(CommitmentError::Refused("no".into()))
        }
    }

    #[tokio::test]
    async fn your_own_comments_and_system_notes_dont_count() {
        let kinds = NotifyKinds {
            comments: true,
            ..Default::default()
        };
        let (snap, _) = build_snapshot(&Chatty, "me", None, &kinds, None)
            .await
            .unwrap();
        assert_eq!(snap[&1].comment_count, 1);
    }

    /// A forge with the one-query poll: its other requests all fail, so a
    /// snapshot that reads them would show it.
    struct Polled;

    #[async_trait]
    impl ForgeProvider for Polled {
        async fn list_pull_requests(&self) -> Result<Vec<PullRequest>, CommitmentError> {
            Err(CommitmentError::Network("not asked".into()))
        }
        async fn poll_open_pulls(
            &self,
            _me: &str,
        ) -> Option<Result<Vec<crate::forge::PolledPull>, CommitmentError>> {
            let mut prs = Flaky.list_pull_requests().await.unwrap();
            let mut theirs = prs[0].clone();
            theirs.number = 2;
            theirs.author = "ana".into();
            theirs.source_branch = "other".into();
            prs.push(theirs);
            Some(Ok(prs
                .into_iter()
                .map(|pr| crate::forge::PolledPull {
                    pr,
                    ci_state: "failure".into(),
                    others_comments: 2,
                })
                .collect()))
        }
        async fn get_pr_diff(&self, _: u64) -> Result<Vec<FileDiff>, CommitmentError> {
            Ok(vec![])
        }
        async fn get_ci_status(&self, _: &str) -> Result<CiStatus, CommitmentError> {
            Err(CommitmentError::Network("not asked".into()))
        }
        async fn list_comments(&self, _: u64) -> Result<Vec<ReviewComment>, CommitmentError> {
            Err(CommitmentError::Network("not asked".into()))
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
            Err(CommitmentError::Refused("no".into()))
        }
    }

    #[tokio::test]
    async fn a_forge_with_one_query_is_polled_with_it_alone() {
        let kinds = NotifyKinds {
            ci_failed: true,
            comments: true,
            ..Default::default()
        };
        let (snap, covers) = build_snapshot(&Polled, "me", Some("feature"), &kinds, None)
            .await
            .unwrap();
        assert!(covers);
        assert_eq!(
            (snap[&1].ci_state.as_str(), snap[&1].comment_count),
            ("failure", 2)
        );
        // Someone else's: kept for new / closed notices, not its checks.
        assert!(!snap[&2].mine);
        assert_eq!(
            (snap[&2].ci_state.as_str(), snap[&2].comment_count),
            ("none", 0)
        );
    }
}
