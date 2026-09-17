//! Git-domain Tauri commands (M1 surface).

use tauri::State;

use crate::error::AppResult;
use crate::git::dto::{BranchInfo, FileDiff, RemoteInfo, RepoStatus};
use crate::git::remote::PullOutcome;
use crate::git::{branch, commit, diff, remote, stage, status, RepoRegistry};

// ── Repo lifecycle ────────────────────────────────────────────────────────────

#[tauri::command]
pub fn open_repo(registry: State<RepoRegistry>, path: String) -> AppResult<String> {
    Ok(registry.open(&path)?)
}

#[tauri::command]
pub fn clone_repo(registry: State<RepoRegistry>, url: String, dest: String) -> AppResult<String> {
    Ok(registry.inner().clone(&url, &dest)?)
}

#[tauri::command]
pub fn close_repo(registry: State<RepoRegistry>, path: String) -> AppResult<()> {
    registry.close(&path);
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
