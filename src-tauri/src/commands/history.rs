//! History / commit-graph Tauri commands.

use tauri::State;

use crate::error::AppResult;
use crate::git::dto::{CommitGraph, CommitInfo, FileDiff};
use crate::git::{history, RepoRegistry};

/// Default number of commits loaded for the graph view.
const DEFAULT_GRAPH_LIMIT: usize = 500;

#[tauri::command]
pub fn get_commit_graph(
    registry: State<RepoRegistry>,
    path: String,
    limit: Option<usize>,
) -> AppResult<CommitGraph> {
    let limit = limit.unwrap_or(DEFAULT_GRAPH_LIMIT).clamp(1, 20_000);
    Ok(registry.with_repo(&path, |repo| history::get_commit_graph(repo, limit))?)
}

#[tauri::command]
pub fn get_commit(
    registry: State<RepoRegistry>,
    path: String,
    oid: String,
) -> AppResult<CommitInfo> {
    Ok(registry.with_repo(&path, |repo| history::get_commit(repo, &oid))?)
}

#[tauri::command]
pub fn get_commit_diff(
    registry: State<RepoRegistry>,
    path: String,
    oid: String,
) -> AppResult<Vec<FileDiff>> {
    Ok(registry.with_repo(&path, |repo| history::get_commit_diff(repo, &oid))?)
}
