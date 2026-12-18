//! Git-domain Tauri commands (M1 surface).

use std::path::Path;

use tauri::{AppHandle, State};

use crate::db::ConfigStore;
use crate::error::AppResult;
use crate::git::combined::{self, LineSelection};
use crate::git::dto::{BranchInfo, FileDiff, RemoteInfo, RepoStatus};
use crate::git::remote::PullOutcome;
use crate::git::{
    branch, branch_stats, commit, diff, hunk, project_info as pinfo, remote, stage, status,
    RepoRegistry,
};
use crate::watcher::WatcherManager;

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn repo_name(path: &str) -> String {
    std::path::Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string())
}

/// Register an opened repo: start watching it and record it in recent repos.
async fn register_opened(
    app: &AppHandle,
    watcher: &WatcherManager,
    config: &ConfigStore,
    canonical: &str,
) {
    let _ = watcher.watch(app, canonical);
    let _ = config
        .add_recent_repo(canonical, &repo_name(canonical), now_secs())
        .await;
}

// ── Repo lifecycle ────────────────────────────────────────────────────────────

#[tauri::command]
pub async fn open_repo(
    app: AppHandle,
    registry: State<'_, RepoRegistry>,
    watcher: State<'_, WatcherManager>,
    config: State<'_, ConfigStore>,
    path: String,
) -> AppResult<String> {
    let canonical = registry.open(&path)?;
    register_opened(&app, &watcher, &config, &canonical).await;
    Ok(canonical)
}

/// Look for a repository at `path` or any ancestor, without opening it. Returns
/// the canonical path of the enclosing repo, or `null` if none is found. The
/// frontend uses this to offer opening a parent repo when the picked folder is
/// not itself a repository root.
#[tauri::command(async)]
pub fn find_parent_repo(registry: State<RepoRegistry>, path: String) -> AppResult<Option<String>> {
    Ok(registry.find_parent_repo(&path)?)
}

#[tauri::command]
pub async fn clone_repo(
    app: AppHandle,
    registry: State<'_, RepoRegistry>,
    watcher: State<'_, WatcherManager>,
    config: State<'_, ConfigStore>,
    keychain: State<'_, crate::commands::credentials::AppKeychain>,
    url: String,
    dest: String,
) -> AppResult<String> {
    use tauri::Emitter;
    let creds = creds_for_url(&config, &keychain, &url).await;
    let progress_app = app.clone();
    let repo = tokio::task::spawn_blocking(move || {
        remote::clone_repo(&url, Path::new(&dest), creds, move |p| {
            let _ = progress_app.emit("clone-progress", p);
        })
    })
    .await
    .map_err(|e| crate::error::CommitmentError::Io(std::io::Error::other(e.to_string())))??;
    let canonical = registry.adopt(repo)?;
    register_opened(&app, &watcher, &config, &canonical).await;
    Ok(canonical)
}

/// Make `path`, a folder that isn't a repository, a copy of the remote at
/// `url` while keeping its files as they are (see `remote::link_to_remote`),
/// and open it.
#[tauri::command]
pub async fn link_folder_to_remote(
    app: AppHandle,
    registry: State<'_, RepoRegistry>,
    watcher: State<'_, WatcherManager>,
    config: State<'_, ConfigStore>,
    keychain: State<'_, crate::commands::credentials::AppKeychain>,
    path: String,
    url: String,
) -> AppResult<String> {
    let url = url.trim().to_string();
    let creds = creds_for_url(&config, &keychain, &url).await;
    let repo =
        tokio::task::spawn_blocking(move || remote::link_to_remote(Path::new(&path), &url, creds))
            .await
            .map_err(|e| {
                crate::error::CommitmentError::Io(std::io::Error::other(e.to_string()))
            })??;
    let canonical = registry.adopt(repo)?;
    register_opened(&app, &watcher, &config, &canonical).await;
    Ok(canonical)
}

#[tauri::command]
pub async fn init_repo(
    app: AppHandle,
    registry: State<'_, RepoRegistry>,
    watcher: State<'_, WatcherManager>,
    config: State<'_, ConfigStore>,
    path: String,
) -> AppResult<String> {
    let canonical = registry.init(&path)?;
    register_opened(&app, &watcher, &config, &canonical).await;
    Ok(canonical)
}

/// Why the open repository at `path` isn't watched for changes (the app then
/// checks it itself), or null when it is.
#[tauri::command(async)]
pub fn watch_failure(watcher: State<WatcherManager>, path: String) -> Option<String> {
    watcher.failure(&path)
}

#[tauri::command(async)]
pub fn close_repo(
    registry: State<RepoRegistry>,
    watcher: State<WatcherManager>,
    path: String,
) -> AppResult<()> {
    registry.close(&path);
    watcher.unwatch(&path);
    Ok(())
}

// ── Status & staging ──────────────────────────────────────────────────────────

#[tauri::command(async)]
pub fn get_status(registry: State<RepoRegistry>, path: String) -> AppResult<RepoStatus> {
    Ok(registry.with_repo(&path, status::get_status)?)
}

#[tauri::command(async)]
pub fn stage_file(registry: State<RepoRegistry>, path: String, file: String) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| stage::stage_file(repo, &file))?)
}

#[tauri::command(async)]
pub fn stage_files(
    registry: State<RepoRegistry>,
    path: String,
    files: Vec<String>,
) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| stage::stage_files(repo, &files))?)
}

#[tauri::command(async)]
pub fn unstage_files(
    registry: State<RepoRegistry>,
    path: String,
    files: Vec<String>,
) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| stage::unstage_files(repo, &files))?)
}

#[tauri::command(async)]
pub fn unstage_file(registry: State<RepoRegistry>, path: String, file: String) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| stage::unstage_file(repo, &file))?)
}

#[tauri::command(async)]
pub fn discard_changes(registry: State<RepoRegistry>, path: String, file: String) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| stage::discard_changes(repo, &file))?)
}

/// Discard several files; `staged_too` also drops their staged changes.
#[tauri::command(async)]
pub fn discard_files(
    registry: State<RepoRegistry>,
    path: String,
    files: Vec<String>,
    staged_too: bool,
) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| stage::discard_files(repo, &files, staged_too))?)
}

// ── Hunk / line-level staging ─────────────────────────────────────────────────

#[tauri::command(async)]
pub fn stage_hunk(
    registry: State<RepoRegistry>,
    path: String,
    file: String,
    hunk: usize,
) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| hunk::stage_hunk(repo, &file, hunk))?)
}

#[tauri::command(async)]
pub fn unstage_hunk(
    registry: State<RepoRegistry>,
    path: String,
    file: String,
    hunk: usize,
) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| hunk::unstage_hunk(repo, &file, hunk))?)
}

#[tauri::command(async)]
pub fn discard_hunk(
    registry: State<RepoRegistry>,
    path: String,
    file: String,
    hunk: usize,
) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| hunk::discard_hunk(repo, &file, hunk))?)
}

#[tauri::command(async)]
pub fn stage_lines(
    registry: State<RepoRegistry>,
    path: String,
    file: String,
    hunk: usize,
    lines: Vec<usize>,
) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| hunk::stage_lines(repo, &file, hunk, &lines))?)
}

#[tauri::command(async)]
pub fn unstage_lines(
    registry: State<RepoRegistry>,
    path: String,
    file: String,
    hunk: usize,
    lines: Vec<usize>,
) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| hunk::unstage_lines(repo, &file, hunk, &lines))?)
}

#[tauri::command(async)]
pub fn discard_lines(
    registry: State<RepoRegistry>,
    path: String,
    file: String,
    hunk: usize,
    lines: Vec<usize>,
) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| hunk::discard_lines(repo, &file, hunk, &lines))?)
}

// ── Diff ──────────────────────────────────────────────────────────────────────

#[tauri::command(async)]
pub fn get_file_diff(
    registry: State<RepoRegistry>,
    path: String,
    file: String,
    staged: bool,
) -> AppResult<FileDiff> {
    Ok(registry.with_repo(&path, |repo| {
        if staged {
            diff::diff_staged(repo, &file)
        } else {
            diff::diff_unstaged(repo, &file)
        }
    })?)
}

/// One side of an image diff, as raw bytes (an ArrayBuffer in JS): blob `oid`,
/// else the working-tree `file` (see `diff::read_image`).
#[tauri::command]
pub async fn read_image(
    registry: State<'_, RepoRegistry>,
    path: String,
    oid: Option<String>,
    file: Option<String>,
) -> AppResult<tauri::ipc::Response> {
    let bytes = registry
        .detached(&path, move |repo| {
            diff::read_image(repo, oid.as_deref(), file.as_deref())
        })
        .await?;
    Ok(tauri::ipc::Response::new(bytes))
}

/// Combined HEAD→worktree diff for a file, each changed line flagged staged or
/// not (GitHub Desktop-style per-line staging).
#[tauri::command(async)]
pub fn get_file_diff_full(
    registry: State<RepoRegistry>,
    path: String,
    file: String,
) -> AppResult<FileDiff> {
    Ok(registry.with_repo(&path, |repo| combined::diff_file_full(repo, &file))?)
}

/// Rebuild a file's staged content to exactly HEAD + the checked lines.
#[tauri::command(async)]
pub fn set_staged_lines(
    registry: State<RepoRegistry>,
    path: String,
    file: String,
    selections: Vec<LineSelection>,
) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| combined::set_staged(repo, &file, &selections))?)
}

/// Discard the selected combined-diff lines, reverting them to HEAD in both the
/// working tree and the index.
#[tauri::command(async)]
pub fn discard_selected_lines(
    registry: State<RepoRegistry>,
    path: String,
    file: String,
    selections: Vec<LineSelection>,
) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| {
        combined::discard_lines(repo, &file, &selections)
    })?)
}

// ── Commit ────────────────────────────────────────────────────────────────────

/// Build an optional commit [`Identity`] from a name+email pair. Both must be
/// present and non-empty; otherwise the commit falls back to the repo's git
/// config identity.
fn identity_of<'a>(name: Option<&'a str>, email: Option<&'a str>) -> Option<commit::Identity<'a>> {
    match (name, email) {
        (Some(name), Some(email)) if !name.trim().is_empty() && !email.trim().is_empty() => {
            Some(commit::Identity { name, email })
        }
        _ => None,
    }
}

/// The repo's git-config identity, if set.
#[tauri::command(async)]
pub fn git_identity(
    registry: State<RepoRegistry>,
    path: String,
) -> AppResult<Option<crate::git::dto::Person>> {
    Ok(registry.with_repo(&path, |repo| Ok(commit::git_identity(repo)))?)
}

/// Save the name and email commits are made with (`user.name` /
/// `user.email`), globally or for this repository only.
#[tauri::command(async)]
pub fn set_git_identity(
    registry: State<RepoRegistry>,
    path: String,
    name: String,
    email: String,
    global: bool,
) -> AppResult<crate::git::dto::Person> {
    Ok(registry.with_repo(&path, |repo| {
        commit::set_git_identity(repo, &name, &email, global)?;
        commit::git_identity(repo).ok_or(crate::error::CommitmentError::IdentityRequired)
    })?)
}

/// Recent authors on HEAD (for co-author trailers).
/// Off the repository's lock: it walks up to 2,000 commits.
#[tauri::command]
pub async fn contributors(
    registry: State<'_, RepoRegistry>,
    path: String,
) -> AppResult<Vec<crate::git::dto::Contributor>> {
    Ok(registry
        .detached(&path, |repo| commit::contributors(repo, 2000))
        .await?)
}

#[tauri::command]
pub async fn create_commit(
    registry: State<'_, RepoRegistry>,
    path: String,
    message: String,
    author_name: Option<String>,
    author_email: Option<String>,
    verify: Option<bool>,
) -> AppResult<crate::git::dto::CommitInfo> {
    // Off the lock: hooks (lint-staged, test runs) can take a while.
    Ok(registry
        .detached(&path, move |repo| {
            let identity = identity_of(author_name.as_deref(), author_email.as_deref());
            commit::commit_with_hooks(repo, &message, identity.as_ref(), verify.unwrap_or(true))
        })
        .await?)
}

#[tauri::command]
pub async fn amend_commit(
    registry: State<'_, RepoRegistry>,
    path: String,
    message: Option<String>,
    author_name: Option<String>,
    author_email: Option<String>,
    verify: Option<bool>,
) -> AppResult<crate::git::dto::CommitInfo> {
    // Off the lock, like create_commit: hooks can take a while.
    Ok(registry
        .detached(&path, move |repo| {
            let identity = identity_of(author_name.as_deref(), author_email.as_deref());
            commit::amend_with_hooks(
                repo,
                message.as_deref(),
                identity.as_ref(),
                verify.unwrap_or(true),
            )
        })
        .await?)
}

// ── Branches ──────────────────────────────────────────────────────────────────

#[tauri::command(async)]
pub fn list_branches(registry: State<RepoRegistry>, path: String) -> AppResult<Vec<BranchInfo>> {
    Ok(registry.with_repo(&path, branch::list_branches)?)
}

/// Per-branch stats for the full-size branch view (single panel mode).
#[tauri::command]
pub async fn branch_stats(
    registry: State<'_, RepoRegistry>,
    path: String,
) -> AppResult<Vec<branch_stats::BranchStats>> {
    Ok(registry.detached(&path, branch_stats::branch_stats).await?)
}

/// [`branch_stats`] without waiting on the slow squash / rebase-merge checks:
/// branches still to check come back with `mergeChecking` set. Call
/// [`check_branch_merges`] to do them, then this again.
#[tauri::command]
pub async fn branch_stats_quick(
    registry: State<'_, RepoRegistry>,
    path: String,
) -> AppResult<Vec<branch_stats::BranchStats>> {
    Ok(registry
        .detached(&path, |repo| Ok(branch_stats::branch_stats_quick(repo)?.0))
        .await?)
}

/// Do the squash / rebase-merge checks a quick stats call left, a few at a
/// time; returns how many there were.
#[tauri::command]
pub async fn check_branch_merges(
    registry: State<'_, RepoRegistry>,
    path: String,
) -> AppResult<usize> {
    let pending = registry
        .detached(&path, |repo| Ok(branch_stats::branch_stats_quick(repo)?.1))
        .await?;
    let n = pending.len();
    if n > 0 {
        tokio::task::spawn_blocking(move || branch_stats::check_merges(&path, pending))
            .await
            .map_err(|e| crate::error::AppError::new("INTERNAL", e.to_string()))?;
    }
    Ok(n)
}

#[tauri::command(async)]
pub fn create_branch(
    registry: State<RepoRegistry>,
    path: String,
    name: String,
    start_point: Option<String>,
) -> AppResult<BranchInfo> {
    Ok(registry.with_repo(&path, |repo| {
        branch::create_branch(repo, &name, start_point.as_deref())
    })?)
}

#[tauri::command(async)]
pub fn checkout_branch(registry: State<RepoRegistry>, path: String, name: String) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| branch::checkout_branch(repo, &name))?)
}

#[tauri::command(async)]
pub fn delete_branch(registry: State<RepoRegistry>, path: String, name: String) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| branch::delete_branch(repo, &name))?)
}

#[tauri::command(async)]
pub fn rename_branch(
    registry: State<RepoRegistry>,
    path: String,
    old: String,
    new: String,
    force: bool,
) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| branch::rename_branch(repo, &old, &new, force))?)
}

// ── Remotes ───────────────────────────────────────────────────────────────────

#[tauri::command(async)]
pub fn list_remotes(registry: State<RepoRegistry>, path: String) -> AppResult<Vec<RemoteInfo>> {
    Ok(registry.with_repo(&path, remote::list_remotes)?)
}

#[tauri::command(async)]
pub fn add_remote(
    registry: State<RepoRegistry>,
    path: String,
    name: String,
    url: String,
) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| remote::add_remote(repo, &name, &url))?)
}

/// Rename a remote (Repository settings › Remotes).
#[tauri::command(async)]
pub fn rename_remote(
    registry: State<RepoRegistry>,
    path: String,
    name: String,
    new_name: String,
) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| remote::rename_remote(repo, &name, &new_name))?)
}

/// Remove a remote (Repository settings › Remotes).
#[tauri::command(async)]
pub fn remove_remote(registry: State<RepoRegistry>, path: String, name: String) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| remote::remove_remote(repo, &name))?)
}

/// Change a remote's URL (Repository settings › Remotes).
#[tauri::command(async)]
pub fn set_remote_url(
    registry: State<RepoRegistry>,
    path: String,
    name: String,
    url: String,
) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| remote::set_remote_url(repo, &name, &url))?)
}

/// Make a branch track a remote branch, or none (Branches › Track…).
#[tauri::command(async)]
pub fn set_upstream(
    registry: State<RepoRegistry>,
    path: String,
    branch: String,
    upstream: Option<String>,
) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| {
        remote::set_upstream(repo, &branch, upstream.as_deref())
    })?)
}

/// Resolve HTTPS credentials for `remote` from a linked account, if any. SSH
/// remotes need no lookup (the agent handles them).
pub(crate) async fn resolve_creds(
    registry: &RepoRegistry,
    config: &ConfigStore,
    keychain: &crate::commands::credentials::AppKeychain,
    path: &str,
    remote: &str,
) -> remote::RemoteCreds {
    let url = registry
        .with_repo(path, |repo| Ok(remote::remote_url(repo, remote)))
        .ok()??;
    let preferred = config.repo_account(path).await;
    creds_for_account(config, keychain, &url, preferred.as_deref()).await
}

/// HTTPS credentials for `url` from the linked account that matches it, if any.
pub(crate) async fn creds_for_url(
    config: &ConfigStore,
    keychain: &crate::commands::credentials::AppKeychain,
    url: &str,
) -> remote::RemoteCreds {
    creds_for_account(config, keychain, url, None).await
}

/// [`creds_for_url`], preferring account `preferred` (a repository's choice)
/// when several are linked for the host.
pub(crate) async fn creds_for_account(
    config: &ConfigStore,
    keychain: &crate::commands::credentials::AppKeychain,
    url: &str,
    preferred: Option<&str>,
) -> remote::RemoteCreds {
    let url = url.to_string();
    let accounts = config.list_accounts().await.ok()?;
    let account = crate::credentials::accounts::resolve(&accounts, &url, preferred)?;
    let token = crate::credentials::tokens::access_token(keychain, account)
        .await
        .ok()??;
    use crate::credentials::accounts::{AuthType, Provider};
    // GitLab takes an OAuth token over HTTPS only with the user name "oauth2";
    // Bitbucket has its own rules (see `git_credentials`).
    Some(match (account.provider, account.auth_type) {
        (Provider::Gitlab, AuthType::Oauth) => ("oauth2".to_string(), token),
        (Provider::Bitbucket, _) => {
            crate::forge::bitbucket::git_credentials(&account.host, &account.username, &token)
        }
        _ => (account.username.clone(), token),
    })
}

#[tauri::command]
pub async fn fetch(
    app: AppHandle,
    registry: State<'_, RepoRegistry>,
    config: State<'_, ConfigStore>,
    keychain: State<'_, crate::commands::credentials::AppKeychain>,
    path: String,
    remote: String,
) -> AppResult<()> {
    let creds = resolve_creds(&registry, &config, &keychain, &path, &remote).await;
    with_transfer(&app, &registry, &path, "fetch", move |repo| {
        remote::fetch(repo, &remote, creds)
    })
    .await
}

// ── Progress and Cancel for fetch / pull / push ──────────────────────────────

/// The event a running fetch, pull or push reports its progress on.
pub const TRANSFER_EVENT: &str = "transfer-progress";

#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct TransferEvent {
    path: String,
    op: &'static str,
    #[serde(flatten)]
    progress: remote::Transfer,
}

/// Each repository's running transfer's cancel flag.
static CANCELS: std::sync::LazyLock<
    std::sync::Mutex<
        std::collections::HashMap<String, std::sync::Arc<std::sync::atomic::AtomicBool>>,
    >,
> = std::sync::LazyLock::new(Default::default);

/// Run a fetch, pull or push (`op`) with its progress sent to the window and
/// a Cancel that stops it ([`cancel_transfer`]).
async fn with_transfer<T: Send + 'static>(
    app: &AppHandle,
    registry: &RepoRegistry,
    path: &str,
    op: &'static str,
    f: impl FnOnce(&git2::Repository) -> Result<T, crate::error::CommitmentError> + Send + 'static,
) -> AppResult<T> {
    use std::sync::atomic::Ordering;
    use tauri::Emitter;
    let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    if let Ok(mut map) = CANCELS.lock() {
        map.insert(path.to_string(), cancel.clone());
    }
    let (sink_app, sink_path, flag) = (app.clone(), path.to_string(), cancel.clone());
    let result = registry
        .detached(path, move |repo| {
            remote::watched(
                move |progress| {
                    let _ = sink_app.emit(
                        TRANSFER_EVENT,
                        TransferEvent {
                            path: sink_path.clone(),
                            op,
                            progress,
                        },
                    );
                },
                flag,
                || f(repo),
            )
        })
        .await;
    if let Ok(mut map) = CANCELS.lock() {
        if map
            .get(path)
            .is_some_and(|c| std::sync::Arc::ptr_eq(c, &cancel))
        {
            map.remove(path);
        }
    }
    if cancel.load(Ordering::Relaxed) && result.is_err() {
        return Err(crate::error::AppError::new("CANCELLED", "Stopped."));
    }
    Ok(result?)
}

/// Add a pattern to the repository's .gitignore (a new file's menu); false
/// when it was already there.
#[tauri::command(async)]
pub fn add_to_gitignore(
    registry: State<RepoRegistry>,
    path: String,
    pattern: String,
) -> AppResult<bool> {
    Ok(registry.with_repo(&path, |repo| {
        crate::git::ignore::add_to_gitignore(repo, &pattern)
    })?)
}

/// Stop the fetch, pull or push running in a repository (its Cancel button).
#[tauri::command]
pub fn cancel_transfer(path: String) {
    if let Some(c) = CANCELS.lock().ok().and_then(|m| m.get(&path).cloned()) {
        c.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

#[tauri::command]
pub async fn pull(
    app: AppHandle,
    registry: State<'_, RepoRegistry>,
    config: State<'_, ConfigStore>,
    keychain: State<'_, crate::commands::credentials::AppKeychain>,
    path: String,
    remote: String,
) -> AppResult<PullOutcome> {
    let creds = resolve_creds(&registry, &config, &keychain, &path, &remote).await;
    with_transfer(&app, &registry, &path, "pull", move |repo| {
        remote::pull(repo, &remote, creds)
    })
    .await
}

/// The message git's `commit.template` starts from (comments left out), if
/// one is set.
#[tauri::command(async)]
pub fn commit_template(registry: State<RepoRegistry>, path: String) -> AppResult<Option<String>> {
    Ok(registry.with_repo(&path, |repo| {
        Ok::<_, crate::error::CommitmentError>(crate::git::commit_template::commit_template(repo))
    })?)
}

/// How a pull combines diverged changes here, and what each git config level
/// sets.
#[tauri::command(async)]
pub fn pull_settings(
    registry: State<RepoRegistry>,
    path: String,
) -> AppResult<crate::git::pull_strategy::PullSettings> {
    Ok(registry.with_repo(&path, crate::git::pull_strategy::settings)?)
}

/// Set (or clear, with no strategy) how pulls combine diverged changes, in
/// this repository's git config or your global one.
#[tauri::command(async)]
pub fn set_pull_strategy(
    registry: State<RepoRegistry>,
    path: String,
    level: crate::git::pull_strategy::Level,
    strategy: Option<crate::git::pull_strategy::PullStrategy>,
) -> AppResult<crate::git::pull_strategy::PullSettings> {
    Ok(registry.with_repo(&path, |repo| {
        crate::git::pull_strategy::set(repo, level, strategy)
    })?)
}

/// Update a branch that isn't checked out from its remote branch (Branches ›
/// Pull), leaving the current branch and working tree alone.
#[tauri::command]
pub async fn pull_branch(
    registry: State<'_, RepoRegistry>,
    config: State<'_, ConfigStore>,
    keychain: State<'_, crate::commands::credentials::AppKeychain>,
    path: String,
    branch: String,
) -> AppResult<remote::BranchPullOutcome> {
    let remote = {
        let b = branch.clone();
        registry
            .detached(&path, move |repo| {
                Ok::<_, crate::error::CommitmentError>(
                    repo.branch_upstream_remote(&format!("refs/heads/{b}"))
                        .ok()
                        .and_then(|r| r.as_str().map(str::to_string))
                        .unwrap_or_else(|| "origin".to_string()),
                )
            })
            .await?
    };
    let creds = resolve_creds(&registry, &config, &keychain, &path, &remote).await;
    Ok(registry
        .detached(&path, move |repo| remote::pull_branch(repo, &branch, creds))
        .await?)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn push(
    app: AppHandle,
    registry: State<'_, RepoRegistry>,
    config: State<'_, ConfigStore>,
    keychain: State<'_, crate::commands::credentials::AppKeychain>,
    path: String,
    remote: String,
    force: Option<bool>,
    verify: Option<bool>,
) -> AppResult<()> {
    let creds = resolve_creds(&registry, &config, &keychain, &path, &remote).await;
    let force = force.unwrap_or(false);
    let verify = verify.unwrap_or(true);
    with_transfer(&app, &registry, &path, "push", move |repo| {
        remote::push_with(repo, &remote, creds, force, verify)
    })
    .await
}

/// Push the current branch up to `oid`, keeping the newer commits local.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn push_to_commit(
    app: AppHandle,
    registry: State<'_, RepoRegistry>,
    config: State<'_, ConfigStore>,
    keychain: State<'_, crate::commands::credentials::AppKeychain>,
    path: String,
    remote: String,
    oid: String,
    verify: Option<bool>,
) -> AppResult<()> {
    let creds = resolve_creds(&registry, &config, &keychain, &path, &remote).await;
    let verify = verify.unwrap_or(true);
    with_transfer(&app, &registry, &path, "push", move |repo| {
        remote::push_to_commit_with(repo, &remote, &oid, creds, verify)
    })
    .await
}

// ── Tags ──────────────────────────────────────────────────────────────────────

#[tauri::command(async)]
pub fn list_tags(
    registry: State<RepoRegistry>,
    path: String,
) -> AppResult<Vec<crate::git::tag::TagInfo>> {
    Ok(registry.with_repo(&path, crate::git::tag::list_tags)?)
}

/// Tag a commit: annotated with a message, else lightweight.
#[tauri::command(async)]
pub fn create_tag(
    registry: State<RepoRegistry>,
    path: String,
    name: String,
    oid: String,
    message: Option<String>,
) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| {
        crate::git::tag::create_tag(repo, &name, &oid, message.as_deref())
    })?)
}

#[tauri::command(async)]
pub fn delete_tag(registry: State<RepoRegistry>, path: String, name: String) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| crate::git::tag::delete_tag(repo, &name))?)
}

#[tauri::command(async)]
pub fn checkout_tag(registry: State<RepoRegistry>, path: String, name: String) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| crate::git::tag::checkout_tag(repo, &name))?)
}

/// Push a tag to a remote, or delete it there (`delete`).
#[tauri::command]
pub async fn push_tag(
    registry: State<'_, RepoRegistry>,
    config: State<'_, ConfigStore>,
    keychain: State<'_, crate::commands::credentials::AppKeychain>,
    path: String,
    remote: String,
    name: String,
    delete: Option<bool>,
) -> AppResult<()> {
    let creds = resolve_creds(&registry, &config, &keychain, &path, &remote).await;
    Ok(registry
        .detached(&path, move |repo| {
            if delete.unwrap_or(false) {
                remote::delete_remote_tag(repo, &remote, &name, creds)
            } else {
                remote::push_tag(repo, &remote, &name, creds)
            }
        })
        .await?)
}

/// Push any local branch (the Branches view's "Publish to <forge>").
#[tauri::command]
pub async fn push_branch(
    registry: State<'_, RepoRegistry>,
    config: State<'_, ConfigStore>,
    keychain: State<'_, crate::commands::credentials::AppKeychain>,
    path: String,
    remote: String,
    branch: String,
) -> AppResult<()> {
    let creds = resolve_creds(&registry, &config, &keychain, &path, &remote).await;
    Ok(registry
        .detached(&path, move |repo| {
            remote::push_branch(repo, &remote, &branch, creds, false)
        })
        .await?)
}

/// Delete a branch on a remote (GitHub / GitLab), and its remote-tracking ref.
#[tauri::command]
pub async fn delete_remote_branch(
    registry: State<'_, RepoRegistry>,
    config: State<'_, ConfigStore>,
    keychain: State<'_, crate::commands::credentials::AppKeychain>,
    path: String,
    remote: String,
    branch: String,
) -> AppResult<()> {
    let creds = resolve_creds(&registry, &config, &keychain, &path, &remote).await;
    Ok(registry
        .detached(&path, move |repo| {
            remote::delete_remote_branch(repo, &remote, &branch, creds)
        })
        .await?)
}

/// Switch to a remote branch via a local tracking copy; returns its name.
#[tauri::command(async)]
pub fn checkout_remote_branch(
    registry: State<RepoRegistry>,
    path: String,
    branch: String,
) -> AppResult<String> {
    Ok(registry.with_repo(&path, |repo| {
        crate::git::branch_actions::checkout_remote_branch(repo, &branch)
    })?)
}

/// Merge a branch into the current one.
#[tauri::command(async)]
pub fn merge_branch(
    registry: State<RepoRegistry>,
    path: String,
    branch: String,
) -> AppResult<PullOutcome> {
    Ok(registry.with_repo(&path, |repo| {
        crate::git::branch_actions::merge_into_head(repo, &branch)
    })?)
}

// ── Project overview (full-size projects page) ───────────────────────────────
// Async + spawn_blocking: a page of cards asks for every saved project at
// once, and the line count reads every tracked file.

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, crate::error::CommitmentError> + Send + 'static,
) -> AppResult<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| crate::error::AppError::new("internal", e.to_string()))?
        .map_err(Into::into)
}

/// Status, remotes, committers and README name for a saved project.
#[tauri::command]
pub async fn project_info(path: String) -> AppResult<pinfo::ProjectInfo> {
    blocking(move || pinfo::project_info(&pinfo::open(&path)?)).await
}

/// Lines of code by language across a project's tracked files.
#[tauri::command]
pub async fn project_line_counts(path: String) -> AppResult<pinfo::LineCounts> {
    blocking(move || pinfo::line_counts(&pinfo::open(&path)?)).await
}

/// The project's README, if it has one.
#[tauri::command]
pub async fn project_readme(path: String) -> AppResult<Option<pinfo::Readme>> {
    blocking(move || pinfo::read_readme(&pinfo::open(&path)?)).await
}
