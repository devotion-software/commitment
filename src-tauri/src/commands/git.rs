//! Git-domain Tauri commands (M1 surface).

use tauri::{AppHandle, State};

use crate::db::ConfigStore;
use crate::error::AppResult;
use crate::git::dto::{BranchInfo, FileDiff, RemoteInfo, RepoStatus};
use crate::git::remote::PullOutcome;
use crate::git::{branch, commit, diff, hunk, remote, stage, status, RepoRegistry};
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

#[tauri::command]
pub async fn clone_repo(
    app: AppHandle,
    registry: State<'_, RepoRegistry>,
    watcher: State<'_, WatcherManager>,
    config: State<'_, ConfigStore>,
    url: String,
    dest: String,
) -> AppResult<String> {
    let canonical = registry.inner().clone(&url, &dest)?;
    register_opened(&app, &watcher, &config, &canonical).await;
    Ok(canonical)
}

#[tauri::command]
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

#[tauri::command]
pub fn get_status(registry: State<RepoRegistry>, path: String) -> AppResult<RepoStatus> {
    Ok(registry.with_repo(&path, status::get_status)?)
}

#[tauri::command]
pub fn stage_file(registry: State<RepoRegistry>, path: String, file: String) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| stage::stage_file(repo, &file))?)
}

#[tauri::command]
pub fn unstage_file(registry: State<RepoRegistry>, path: String, file: String) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| stage::unstage_file(repo, &file))?)
}

#[tauri::command]
pub fn discard_changes(registry: State<RepoRegistry>, path: String, file: String) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| stage::discard_changes(repo, &file))?)
}

// ── Hunk / line-level staging ─────────────────────────────────────────────────

#[tauri::command]
pub fn stage_hunk(
    registry: State<RepoRegistry>,
    path: String,
    file: String,
    hunk: usize,
) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| hunk::stage_hunk(repo, &file, hunk))?)
}

#[tauri::command]
pub fn unstage_hunk(
    registry: State<RepoRegistry>,
    path: String,
    file: String,
    hunk: usize,
) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| hunk::unstage_hunk(repo, &file, hunk))?)
}

#[tauri::command]
pub fn discard_hunk(
    registry: State<RepoRegistry>,
    path: String,
    file: String,
    hunk: usize,
) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| hunk::discard_hunk(repo, &file, hunk))?)
}

#[tauri::command]
pub fn stage_lines(
    registry: State<RepoRegistry>,
    path: String,
    file: String,
    hunk: usize,
    lines: Vec<usize>,
) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| hunk::stage_lines(repo, &file, hunk, &lines))?)
}

#[tauri::command]
pub fn unstage_lines(
    registry: State<RepoRegistry>,
    path: String,
    file: String,
    hunk: usize,
    lines: Vec<usize>,
) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| hunk::unstage_lines(repo, &file, hunk, &lines))?)
}

#[tauri::command]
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

#[tauri::command]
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

// ── Commit ────────────────────────────────────────────────────────────────────

#[tauri::command]
pub fn create_commit(
    registry: State<RepoRegistry>,
    path: String,
    message: String,
) -> AppResult<crate::git::dto::CommitInfo> {
    Ok(registry.with_repo(&path, |repo| commit::create_commit(repo, &message))?)
}

#[tauri::command]
pub fn amend_commit(
    registry: State<RepoRegistry>,
    path: String,
    message: Option<String>,
) -> AppResult<crate::git::dto::CommitInfo> {
    Ok(registry.with_repo(&path, |repo| commit::amend_commit(repo, message.as_deref()))?)
}

// ── Branches ──────────────────────────────────────────────────────────────────

#[tauri::command]
pub fn list_branches(registry: State<RepoRegistry>, path: String) -> AppResult<Vec<BranchInfo>> {
    Ok(registry.with_repo(&path, branch::list_branches)?)
}

#[tauri::command]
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

#[tauri::command]
pub fn checkout_branch(registry: State<RepoRegistry>, path: String, name: String) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| branch::checkout_branch(repo, &name))?)
}

#[tauri::command]
pub fn delete_branch(registry: State<RepoRegistry>, path: String, name: String) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| branch::delete_branch(repo, &name))?)
}

#[tauri::command]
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

#[tauri::command]
pub fn list_remotes(registry: State<RepoRegistry>, path: String) -> AppResult<Vec<RemoteInfo>> {
    Ok(registry.with_repo(&path, remote::list_remotes)?)
}

#[tauri::command]
pub fn add_remote(
    registry: State<RepoRegistry>,
    path: String,
    name: String,
    url: String,
) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| remote::add_remote(repo, &name, &url))?)
}

#[tauri::command]
pub fn fetch(registry: State<RepoRegistry>, path: String, remote: String) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| remote::fetch(repo, &remote))?)
}

#[tauri::command]
pub fn pull(registry: State<RepoRegistry>, path: String, remote: String) -> AppResult<PullOutcome> {
    Ok(registry.with_repo(&path, |repo| remote::pull(repo, &remote))?)
}

#[tauri::command]
pub fn push(registry: State<RepoRegistry>, path: String, remote: String) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| remote::push(repo, &remote))?)
}
