//! M4 Tauri commands: stash, cherry-pick, worktrees, submodules, signing, LFS,
//! interactive rebase, and guided bisect.

use tauri::State;

use crate::error::AppResult;
use crate::git::bisect::BisectManager;
use crate::git::dto::{
    BisectState, CommitInfo, ConflictFile, LfsStatus, OperationState, SignatureStatus,
    SigningConfig, StashEntry, SubmoduleInfo, WorktreeInfo,
};
use crate::git::rebase::{RebaseResult, RebaseTodo};
use crate::git::{
    cherrypick, commit_actions, conflict, lfs, rebase, signing, stash, stash_info, submodule,
    worktree, RepoRegistry,
};

// ── Stash ─────────────────────────────────────────────────────────────────────

#[tauri::command(async)]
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

/// Stash some files, only what's staged, or everything keeping the index.
#[tauri::command(async)]
pub fn stash_save_with(
    registry: State<RepoRegistry>,
    path: String,
    message: Option<String>,
    options: stash::StashOptions,
) -> AppResult<String> {
    Ok(registry.with_repo_mut(&path, |repo| {
        stash::stash_save_with(repo, message.as_deref(), &options)
    })?)
}

#[tauri::command(async)]
pub fn stash_list(registry: State<RepoRegistry>, path: String) -> AppResult<Vec<StashEntry>> {
    Ok(registry.with_repo_mut(&path, stash::stash_list)?)
}

/// Everything the Stashes view shows, with a dry-run conflict check.
#[tauri::command]
pub async fn stash_overview(
    registry: State<'_, RepoRegistry>,
    path: String,
) -> AppResult<Vec<stash_info::StashInfo>> {
    Ok(registry
        .detached_mut(&path, stash_info::stash_overview)
        .await?)
}

/// One file's change in a stash.
#[tauri::command(async)]
pub fn stash_file_diff(
    registry: State<RepoRegistry>,
    path: String,
    oid: String,
    file: String,
) -> AppResult<Option<crate::git::dto::FileDiff>> {
    Ok(registry.with_repo(&path, |repo| stash_info::stash_file_diff(repo, &oid, &file))?)
}

/// Stash current changes, switch to `branch`, restore the stash.
#[tauri::command(async)]
pub fn stash_switch_and_restore(
    registry: State<RepoRegistry>,
    path: String,
    oid: String,
    branch: String,
) -> AppResult<()> {
    Ok(registry.with_repo_mut(&path, |repo| {
        stash_info::stash_switch_and_restore(repo, &oid, &branch)
    })?)
}

/// Make a new branch from a stash (`git stash branch`).
#[tauri::command(async)]
pub fn stash_to_branch(
    registry: State<RepoRegistry>,
    path: String,
    oid: String,
    name: String,
) -> AppResult<()> {
    Ok(registry.with_repo_mut(&path, |repo| stash_info::stash_to_branch(repo, &oid, &name))?)
}

/// Rename a stash.
#[tauri::command(async)]
pub fn stash_rename(
    registry: State<RepoRegistry>,
    path: String,
    oid: String,
    message: String,
) -> AppResult<()> {
    Ok(registry.with_repo_mut(&path, |repo| stash_info::stash_rename(repo, &oid, &message))?)
}

/// The position of the stash `oid` (or the newest stash, for `None`), looked
/// up under the same lock as the action so it can't be another stash's.
fn stash_index(
    repo: &mut git2::Repository,
    oid: Option<&str>,
) -> Result<usize, crate::error::CommitmentError> {
    match oid {
        None => Ok(0),
        Some(oid) => stash_info::index_of(repo, git2::Oid::from_str(oid)?),
    }
}

#[tauri::command(async)]
pub fn stash_apply(
    registry: State<RepoRegistry>,
    path: String,
    oid: Option<String>,
) -> AppResult<()> {
    Ok(registry.with_repo_mut(&path, |repo| {
        let index = stash_index(repo, oid.as_deref())?;
        stash::stash_apply(repo, index)
    })?)
}

#[tauri::command(async)]
pub fn stash_pop(
    registry: State<RepoRegistry>,
    path: String,
    oid: Option<String>,
) -> AppResult<()> {
    Ok(registry.with_repo_mut(&path, |repo| {
        let index = stash_index(repo, oid.as_deref())?;
        stash::stash_pop(repo, index)
    })?)
}

#[tauri::command(async)]
pub fn stash_drop(registry: State<RepoRegistry>, path: String, oid: String) -> AppResult<()> {
    Ok(registry.with_repo_mut(&path, |repo| {
        let index = stash_index(repo, Some(&oid))?;
        stash::stash_drop(repo, index)
    })?)
}

/// Put a dropped stash back (its notice's Undo).
#[tauri::command(async)]
pub fn stash_restore(
    registry: State<RepoRegistry>,
    path: String,
    oid: String,
    message: String,
) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| stash::stash_restore(repo, &oid, &message))?)
}

// ── Cherry-pick ─────────────────────────────────────────────────────────────

#[tauri::command(async)]
pub fn cherry_pick(
    registry: State<RepoRegistry>,
    path: String,
    oid: String,
) -> AppResult<Option<String>> {
    Ok(registry.with_repo(&path, |repo| cherrypick::cherry_pick(repo, &oid))?)
}

/// Check out a commit as a detached HEAD (History › Check out).
#[tauri::command(async)]
pub fn checkout_commit(registry: State<RepoRegistry>, path: String, oid: String) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| commit_actions::checkout_commit(repo, &oid))?)
}

/// Undo a commit with a new commit that reverses it (History › Revert commit).
#[tauri::command(async)]
pub fn revert_commit(
    registry: State<RepoRegistry>,
    path: String,
    oid: String,
) -> AppResult<Option<String>> {
    Ok(registry.with_repo(&path, |repo| commit_actions::revert_commit(repo, &oid))?)
}

/// Undo the branch's latest, unpushed commit, its changes left staged
/// (History › Undo commit). Returns its message.
#[tauri::command(async)]
pub fn undo_last_commit(
    registry: State<RepoRegistry>,
    path: String,
    oid: String,
) -> AppResult<String> {
    Ok(registry.with_repo(&path, |repo| commit_actions::undo_last_commit(repo, &oid))?)
}

/// What resetting the branch to a commit would do (History › Reset branch
/// to here…).
#[tauri::command(async)]
pub fn reset_preview(
    registry: State<RepoRegistry>,
    path: String,
    oid: String,
) -> AppResult<commit_actions::ResetPreview> {
    Ok(registry.with_repo(&path, |repo| commit_actions::reset_preview(repo, &oid))?)
}

/// Reset the branch to a commit: `soft`, `mixed` or `hard`.
#[tauri::command(async)]
pub fn reset_to_commit(
    registry: State<RepoRegistry>,
    path: String,
    oid: String,
    mode: String,
) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| {
        commit_actions::reset_to_commit(repo, &oid, &mode)
    })?)
}

/// Where `name` (`HEAD` or a local branch) has pointed, newest first.
#[tauri::command(async)]
pub fn reflog(
    registry: State<RepoRegistry>,
    path: String,
    name: String,
    limit: usize,
) -> AppResult<Vec<crate::git::reflog::ReflogEntry>> {
    Ok(registry.with_repo(&path, |repo| {
        crate::git::reflog::reflog(repo, &name, limit.clamp(1, 2000))
    })?)
}

/// The last step of the branch checked out, if it can be undone.
#[tauri::command(async)]
pub fn last_operation(
    registry: State<RepoRegistry>,
    path: String,
) -> AppResult<Option<crate::git::reflog::LastOperation>> {
    Ok(registry.with_repo(&path, crate::git::reflog::last_operation)?)
}

/// Put `name` back at `oid` (Restore to here; Undo last operation).
#[tauri::command(async)]
pub fn restore_ref(
    registry: State<RepoRegistry>,
    path: String,
    name: String,
    oid: String,
    keep_changes: bool,
) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| {
        crate::git::reflog::restore(repo, &name, &oid, keep_changes)
    })?)
}

/// Copy a commit onto a branch (History › Copy to branch…).
#[tauri::command(async)]
pub fn cherry_pick_onto(
    registry: State<RepoRegistry>,
    path: String,
    oid: String,
    branch: String,
) -> AppResult<Option<String>> {
    Ok(registry.with_repo(&path, |repo| {
        commit_actions::cherry_pick_onto(repo, &oid, &branch)
    })?)
}

/// Move unpushed commits to another branch, or a new one (Changes ›
/// Committed › Move…).
#[tauri::command(async)]
pub fn move_commits(
    registry: State<RepoRegistry>,
    path: String,
    oids: Vec<String>,
    branch: String,
    create: bool,
) -> AppResult<crate::git::move_commits::MovedCommits> {
    Ok(registry.with_repo(&path, |repo| {
        crate::git::move_commits::move_commits(repo, &oids, &branch, create)
    })?)
}

// ── Worktrees ─────────────────────────────────────────────────────────────────

#[tauri::command(async)]
pub fn list_worktrees(registry: State<RepoRegistry>, path: String) -> AppResult<Vec<WorktreeInfo>> {
    Ok(registry.with_repo(&path, worktree::list_worktrees)?)
}

#[tauri::command(async)]
pub fn add_worktree(
    registry: State<RepoRegistry>,
    path: String,
    worktree_path: String,
    branch: String,
    create: bool,
    base: Option<String>,
) -> AppResult<WorktreeInfo> {
    Ok(registry.with_repo(&path, |repo| {
        worktree::add_worktree(repo, &worktree_path, &branch, create, base.as_deref())
    })?)
}

#[tauri::command(async)]
pub fn remove_worktree(
    registry: State<RepoRegistry>,
    path: String,
    name: String,
    force: Option<bool>,
) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| {
        worktree::remove_worktree(repo, &name, force.unwrap_or(false))
    })?)
}

#[tauri::command(async)]
pub fn set_worktree_locked(
    registry: State<RepoRegistry>,
    path: String,
    name: String,
    locked: bool,
    reason: Option<String>,
) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| {
        worktree::set_worktree_locked(repo, &name, locked, reason.as_deref())
    })?)
}

// ── Submodules ────────────────────────────────────────────────────────────────

#[tauri::command(async)]
pub fn list_submodules(
    registry: State<RepoRegistry>,
    path: String,
) -> AppResult<Vec<SubmoduleInfo>> {
    Ok(registry.with_repo(&path, submodule::list_submodules)?)
}

#[tauri::command]
pub async fn add_submodule(
    registry: State<'_, RepoRegistry>,
    config: State<'_, crate::db::ConfigStore>,
    keychain: State<'_, crate::commands::credentials::AppKeychain>,
    path: String,
    url: String,
    sub_path: String,
) -> AppResult<SubmoduleInfo> {
    let creds = crate::commands::git::creds_for_url(&config, &keychain, &url).await;
    Ok(registry
        .detached(&path, move |repo| {
            submodule::add_submodule(repo, &url, &sub_path, creds)
        })
        .await?)
}

#[tauri::command(async)]
pub fn init_submodule(registry: State<RepoRegistry>, path: String, name: String) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| submodule::init_submodule(repo, &name))?)
}

#[tauri::command]
pub async fn update_submodule(
    registry: State<'_, RepoRegistry>,
    config: State<'_, crate::db::ConfigStore>,
    keychain: State<'_, crate::commands::credentials::AppKeychain>,
    path: String,
    name: String,
) -> AppResult<()> {
    let url = registry
        .with_repo(&path, |repo| Ok(submodule::submodule_url(repo, &name)))
        .ok()
        .flatten();
    let creds = match url {
        Some(url) => crate::commands::git::creds_for_url(&config, &keychain, &url).await,
        None => None,
    };
    Ok(registry
        .detached(&path, move |repo| {
            submodule::update_submodule(repo, &name, creds)
        })
        .await?)
}

// ── Signing ───────────────────────────────────────────────────────────────────

#[tauri::command(async)]
pub fn get_signature_status(
    registry: State<RepoRegistry>,
    path: String,
    oid: String,
) -> AppResult<SignatureStatus> {
    Ok(registry.with_repo(&path, |repo| signing::signature_status(repo, &oid))?)
}

#[tauri::command(async)]
pub fn get_signing_config(registry: State<RepoRegistry>, path: String) -> AppResult<SigningConfig> {
    Ok(registry.with_repo(&path, signing::get_signing_config)?)
}

#[tauri::command(async)]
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

#[tauri::command(async)]
pub fn lfs_status(registry: State<RepoRegistry>, path: String) -> AppResult<LfsStatus> {
    Ok(registry.with_repo(&path, lfs::lfs_status)?)
}

#[tauri::command(async)]
pub fn lfs_track(registry: State<RepoRegistry>, path: String, pattern: String) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| lfs::lfs_track(repo, &pattern))?)
}

#[tauri::command(async)]
pub fn lfs_untrack(registry: State<RepoRegistry>, path: String, pattern: String) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| lfs::lfs_untrack(repo, &pattern))?)
}

/// Off the repository's lock: it downloads (status and diffs carry on).
#[tauri::command]
pub async fn lfs_pull(registry: State<'_, RepoRegistry>, path: String) -> AppResult<()> {
    Ok(registry.detached(&path, lfs::lfs_pull).await?)
}

// ── Interactive rebase ────────────────────────────────────────────────────────

#[tauri::command(async)]
pub fn rebase_todo(
    registry: State<RepoRegistry>,
    path: String,
    base: String,
) -> AppResult<Vec<CommitInfo>> {
    Ok(registry.with_repo(&path, |repo| rebase::rebase_todo(repo, &base))?)
}

/// Off the repository's lock: a long rebase (and its hooks) would hold up
/// every status and diff meanwhile.
#[tauri::command]
pub async fn run_rebase(
    registry: State<'_, RepoRegistry>,
    path: String,
    base: String,
    todos: Vec<RebaseTodo>,
) -> AppResult<RebaseResult> {
    Ok(registry
        .detached(&path, move |repo| rebase::run_rebase(repo, &base, &todos))
        .await?)
}

// ── Bisect ────────────────────────────────────────────────────────────────────

#[tauri::command(async)]
pub fn bisect_start(
    registry: State<RepoRegistry>,
    bisect: State<BisectManager>,
    path: String,
    good: String,
    bad: String,
) -> AppResult<BisectState> {
    Ok(registry.with_repo(&path, |repo| bisect.start(repo, &path, &good, &bad))?)
}

#[tauri::command(async)]
pub fn bisect_mark(
    registry: State<RepoRegistry>,
    bisect: State<BisectManager>,
    path: String,
    status: String,
) -> AppResult<BisectState> {
    Ok(registry.with_repo(&path, |repo| bisect.mark(repo, &path, &status))?)
}

#[tauri::command(async)]
pub fn bisect_reset(
    registry: State<RepoRegistry>,
    bisect: State<BisectManager>,
    path: String,
) -> AppResult<()> {
    registry.with_repo(&path, |repo| bisect.reset(repo, &path))?;
    Ok(())
}

#[tauri::command(async)]
pub fn bisect_state(bisect: State<BisectManager>, path: String) -> AppResult<BisectState> {
    Ok(bisect.state(&path))
}

// ── Conflict resolution ───────────────────────────────────────────────────────

#[tauri::command(async)]
pub fn operation_state(registry: State<RepoRegistry>, path: String) -> AppResult<OperationState> {
    Ok(registry.with_repo(&path, conflict::operation_state)?)
}

#[tauri::command(async)]
pub fn get_conflict(
    registry: State<RepoRegistry>,
    path: String,
    file: String,
) -> AppResult<ConflictFile> {
    Ok(registry.with_repo(&path, |repo| conflict::get_conflict(repo, &file))?)
}

#[tauri::command(async)]
pub fn resolve_conflict(
    registry: State<RepoRegistry>,
    path: String,
    file: String,
    resolved: String,
) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| conflict::resolve_file(repo, &file, &resolved))?)
}

#[tauri::command(async)]
pub fn mark_resolved(registry: State<RepoRegistry>, path: String, file: String) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| conflict::mark_resolved(repo, &file))?)
}

#[tauri::command(async)]
pub fn take_conflict_side(
    registry: State<RepoRegistry>,
    path: String,
    file: String,
    side: String,
) -> AppResult<()> {
    Ok(registry.with_repo(&path, |repo| conflict::take_side(repo, &file, &side))?)
}

/// Off the repository's lock: continuing a rebase replays the rest of it.
#[tauri::command]
pub async fn continue_operation(
    registry: State<'_, RepoRegistry>,
    path: String,
) -> AppResult<String> {
    Ok(registry
        .detached(&path, conflict::continue_operation)
        .await?)
}

#[tauri::command(async)]
pub fn abort_operation(registry: State<RepoRegistry>, path: String) -> AppResult<()> {
    Ok(registry.with_repo(&path, conflict::abort_operation)?)
}

/// Open a working-tree file in an app: `app` (a name or path, e.g.
/// `/Applications/Visual Studio Code.app`, from Settings › Open files), or the
/// OS default for its type when none is set.
#[tauri::command(async)]
pub fn open_in_external_editor(path: String, file: String, app: Option<String>) -> AppResult<()> {
    let full = std::path::Path::new(&path).join(&file);
    if !full.exists() {
        return Err(crate::error::AppError::new(
            "OPEN_FAILED",
            format!("{file} isn't in your folder (it may have been deleted or renamed)"),
        ));
    }
    let app = app.filter(|a| !a.trim().is_empty());
    tauri_plugin_opener::open_path(full.to_string_lossy().to_string(), app.as_deref())
        .map_err(|e| crate::error::AppError::new("OPEN_FAILED", e.to_string()))?;
    Ok(())
}
