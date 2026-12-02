//! History / commit-graph Tauri commands.

use tauri::State;

use crate::error::AppResult;
use crate::git::dto::{
    BranchComparison, CommitFile, CommitGraph, CommitInfo, FileDiff, RemoteOverview, UnpushedCommit,
};
use crate::git::{history, RepoRegistry};

/// Default number of commits loaded for the graph view.
const DEFAULT_GRAPH_LIMIT: usize = 500;

#[tauri::command(async)]
pub fn get_commit_graph(
    registry: State<RepoRegistry>,
    path: String,
    limit: Option<usize>,
    scope: Option<String>,
) -> AppResult<CommitGraph> {
    let limit = limit.unwrap_or(DEFAULT_GRAPH_LIMIT).clamp(1, 20_000);
    // "branch": HEAD + the base branch (History's default filter); else all.
    let branch_only = scope.as_deref() == Some("branch");
    Ok(registry.with_repo(&path, |repo| {
        if branch_only {
            history::get_branch_graph(repo, limit)
        } else {
            history::get_commit_graph(repo, limit)
        }
    })?)
}

/// Commits that changed one file (History › File history).
#[tauri::command(async)]
pub fn file_history(
    registry: State<RepoRegistry>,
    path: String,
    file: String,
) -> AppResult<Vec<String>> {
    Ok(registry.with_repo(&path, |repo| {
        history::file_history(repo, &file, 500, 20_000)
    })?)
}

#[tauri::command(async)]
pub fn get_commit(
    registry: State<RepoRegistry>,
    path: String,
    oid: String,
) -> AppResult<CommitInfo> {
    Ok(registry.with_repo(&path, |repo| history::get_commit(repo, &oid))?)
}

/// The files a commit changed, with +/− counts (no lines).
#[tauri::command(async)]
pub fn get_commit_files(
    registry: State<RepoRegistry>,
    path: String,
    oid: String,
) -> AppResult<Vec<CommitFile>> {
    Ok(registry.with_repo(&path, |repo| history::get_commit_files(repo, &oid))?)
}

/// One file's diff in a commit.
#[tauri::command(async)]
pub fn get_commit_file_diff(
    registry: State<RepoRegistry>,
    path: String,
    oid: String,
    file: String,
) -> AppResult<FileDiff> {
    Ok(registry.with_repo(&path, |repo| {
        history::get_commit_file_diff(repo, &oid, &file)
    })?)
}

#[tauri::command(async)]
pub fn search_commits(
    registry: State<RepoRegistry>,
    path: String,
    query: String,
    limit: Option<usize>,
) -> AppResult<Vec<CommitInfo>> {
    let limit = limit.unwrap_or(50).clamp(1, 500);
    Ok(registry.with_repo(&path, |repo| history::search_commits(repo, &query, limit))?)
}

#[tauri::command(async)]
pub fn list_tree_files(
    registry: State<RepoRegistry>,
    path: String,
    limit: Option<usize>,
) -> AppResult<Vec<String>> {
    let limit = limit.unwrap_or(5000).clamp(1, 50_000);
    Ok(registry.with_repo(&path, |repo| history::list_tree_files(repo, limit))?)
}

#[tauri::command(async)]
pub fn unpushed_commits(
    registry: State<RepoRegistry>,
    path: String,
    limit: Option<usize>,
) -> AppResult<Vec<UnpushedCommit>> {
    let limit = limit.unwrap_or(100).clamp(1, 1000);
    Ok(registry.with_repo(&path, |repo| history::unpushed_commits(repo, limit))?)
}

#[tauri::command(async)]
pub fn remote_overview(registry: State<RepoRegistry>, path: String) -> AppResult<RemoteOverview> {
    Ok(registry.with_repo(&path, history::remote_overview)?)
}

#[tauri::command(async)]
pub fn compare_branches(
    registry: State<RepoRegistry>,
    path: String,
    base: String,
    compare: String,
) -> AppResult<BranchComparison> {
    Ok(registry.with_repo(&path, |repo| {
        history::compare_branches(repo, &base, &compare)
    })?)
}
