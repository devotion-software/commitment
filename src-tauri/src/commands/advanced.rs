//! M4 Tauri commands: stash, cherry-pick, worktrees, submodules, signing, LFS,
//! interactive rebase, and guided bisect.

use tauri::State;

use crate::error::AppResult;
use crate::git::bisect::BisectManager;
use crate::git::dto::{
    BisectState, CommitInfo, LfsStatus, SignatureStatus, SigningConfig, StashEntry, SubmoduleInfo,
    WorktreeInfo,
};
use crate::git::rebase::{RebaseResult, RebaseTodo};
use crate::git::{cherrypick, lfs, rebase, signing, stash, submodule, worktree, RepoRegistry};

// ── Stash ─────────────────────────────────────────────────────────────────────

#[tauri::command]
pub fn stash_save(
    registry: State<RepoRegistry>,
    path: String,
    message: Option<String>,
    include_untracked: bool,
) -> AppResult<String> {
    Ok(registry.with_repo_mut(&path, |repo| {
        stash::stash_save(repo, message.as_deref(), include_untracked)
    })?)
}

#[tauri::command]
pub fn stash_list(registry: State<RepoRegistry>, path: String) -> AppResult<Vec<StashEntry>> {
    Ok(registry.with_repo_mut(&path, stash::stash_list)?)
}

#[tauri::command]
pub fn stash_apply(registry: State<RepoRegistry>, path: String, index: usize) -> AppResult<()> {
    Ok(registry.with_repo_mut(&path, |repo| stash::stash_apply(repo, index))?)
}

#[tauri::command]
pub fn stash_pop(registry: State<RepoRegistry>, path: String, index: usize) -> AppResult<()> {
    Ok(registry.with_repo_mut(&path, |repo| stash::stash_pop(repo, index))?)
}

#[tauri::command]
pub fn stash_drop(registry: State<RepoRegistry>, path: String, index: usize) -> AppResult<()> {
    Ok(registry.with_repo_mut(&path, |repo| stash::stash_drop(repo, index))?)
}

// ── Cherry-pick ─────────────────────────────────────────────────────────────

#[tauri::command]
pub fn cherry_pick(
    registry: State<RepoRegistry>,
    path: String,
    oid: String,
) -> AppResult<Option<String>> {
    Ok(registry.with_repo(&path, |repo| cherrypick::cherry_pick(repo, &oid))?)
}

// ── Worktrees ─────────────────────────────────────────────────────────────────

#[tauri::command]
pub fn list_worktrees(registry: State<RepoRegistry>, path: String) -> AppResult<Vec<WorktreeInfo>> {
    Ok(registry.with_repo(&path, worktree::list_worktrees)?)
}

#[tauri::command]
pub fn add_worktree(
    registry: State<RepoRegistry>,
    path: String,
    name: String,
    worktree_path: String,
) -> AppResult<WorktreeInfo> {
    Ok(registry.with_repo(&path, |repo| {
        worktree::add_worktree(repo, &name, &worktree_path)
    })?)
}

#[tauri::command]
pub fn remove_worktree(registry: State<RepoRegistry>, path: String, name: String) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| worktree::remove_worktree(repo, &name))?)
}

// ── Submodules ────────────────────────────────────────────────────────────────

#[tauri::command]
pub fn list_submodules(
    registry: State<RepoRegistry>,
    path: String,
) -> AppResult<Vec<SubmoduleInfo>> {
    Ok(registry.with_repo(&path, submodule::list_submodules)?)
}

#[tauri::command]
pub fn add_submodule(
    registry: State<RepoRegistry>,
    path: String,
    url: String,
    sub_path: String,
) -> AppResult<SubmoduleInfo> {
    Ok(registry.with_repo(&path, |repo| {
        submodule::add_submodule(repo, &url, &sub_path)
    })?)
}

#[tauri::command]
pub fn init_submodule(registry: State<RepoRegistry>, path: String, name: String) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| submodule::init_submodule(repo, &name))?)
}

#[tauri::command]
pub fn update_submodule(
    registry: State<RepoRegistry>,
    path: String,
    name: String,
) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| submodule::update_submodule(repo, &name))?)
}

// ── Signing ───────────────────────────────────────────────────────────────────

#[tauri::command]
pub fn get_signature_status(
    registry: State<RepoRegistry>,
    path: String,
    oid: String,
) -> AppResult<SignatureStatus> {
    Ok(registry.with_repo(&path, |repo| signing::signature_status(repo, &oid))?)
}

#[tauri::command]
pub fn get_signing_config(registry: State<RepoRegistry>, path: String) -> AppResult<SigningConfig> {
    Ok(registry.with_repo(&path, signing::get_signing_config)?)
}

#[tauri::command]
pub fn set_signing_config(
    registry: State<RepoRegistry>,
    path: String,
    sign_commits: bool,
    signing_key: Option<String>,
    format: Option<String>,
) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| {
        signing::set_signing_config(
            repo,
            sign_commits,
            signing_key.as_deref(),
            format.as_deref(),
        )
    })?)
}

// ── LFS ───────────────────────────────────────────────────────────────────────

#[tauri::command]
pub fn lfs_status(registry: State<RepoRegistry>, path: String) -> AppResult<LfsStatus> {
    Ok(registry.with_repo(&path, lfs::lfs_status)?)
}

#[tauri::command]
pub fn lfs_track(registry: State<RepoRegistry>, path: String, pattern: String) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| lfs::lfs_track(repo, &pattern))?)
}

#[tauri::command]
pub fn lfs_untrack(registry: State<RepoRegistry>, path: String, pattern: String) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| lfs::lfs_untrack(repo, &pattern))?)
}

#[tauri::command]
pub fn lfs_pull(registry: State<RepoRegistry>, path: String) -> AppResult<()> {
    Ok(registry.with_repo(&path, lfs::lfs_pull)?)
}

// ── Interactive rebase ────────────────────────────────────────────────────────

#[tauri::command]
pub fn rebase_todo(
    registry: State<RepoRegistry>,
    path: String,
    base: String,
) -> AppResult<Vec<CommitInfo>> {
    Ok(registry.with_repo(&path, |repo| rebase::rebase_todo(repo, &base))?)
}

#[tauri::command]
pub fn run_rebase(
    registry: State<RepoRegistry>,
    path: String,
    base: String,
    todos: Vec<RebaseTodo>,
) -> AppResult<RebaseResult> {
    Ok(registry.with_repo(&path, |repo| rebase::run_rebase(repo, &base, &todos))?)
}

// ── Bisect ────────────────────────────────────────────────────────────────────

#[tauri::command]
pub fn bisect_start(
    registry: State<RepoRegistry>,
    bisect: State<BisectManager>,
    path: String,
    good: String,
    bad: String,
) -> AppResult<BisectState> {
    Ok(registry.with_repo(&path, |repo| bisect.start(repo, &path, &good, &bad))?)
}

#[tauri::command]
pub fn bisect_mark(
    registry: State<RepoRegistry>,
    bisect: State<BisectManager>,
    path: String,
    status: String,
) -> AppResult<BisectState> {
    Ok(registry.with_repo(&path, |repo| bisect.mark(repo, &path, &status))?)
}

#[tauri::command]
pub fn bisect_reset(
    registry: State<RepoRegistry>,
    bisect: State<BisectManager>,
    path: String,
) -> AppResult<()> {
    registry.with_repo(&path, |repo| bisect.reset(repo, &path))?;
    Ok(())
}

#[tauri::command]
pub fn bisect_state(bisect: State<BisectManager>, path: String) -> AppResult<BisectState> {
    Ok(bisect.state(&path))
}
