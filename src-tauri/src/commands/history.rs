//! History / commit-graph Tauri commands.

use tauri::State;

use crate::error::AppResult;
use crate::git::dto::{
    BranchComparison, CommitFile, CommitGraph, CommitInfo, FileDiff, RemoteOverview, UnpushedCommit,
};
use crate::git::{history, RepoRegistry};

/// Default number of commits loaded for the graph view.
const DEFAULT_GRAPH_LIMIT: usize = 500;

#[tauri::command]
pub async fn get_commit_graph(
    registry: State<'_, RepoRegistry>,
    path: String,
    limit: Option<usize>,
    scope: Option<String>,
) -> AppResult<CommitGraph> {
    let limit = limit.unwrap_or(DEFAULT_GRAPH_LIMIT).clamp(1, 20_000);
    // "branch": HEAD + the base branch (History's default filter); else all.
    let branch_only = scope.as_deref() == Some("branch");
    Ok(registry
        .detached(&path, move |repo| {
            if branch_only {
                history::get_branch_graph(repo, limit)
            } else {
                history::get_commit_graph(repo, limit)
            }
        })
        .await?)
}

/// Commits that changed one file (History › File history).
#[tauri::command]
pub async fn file_history(
    registry: State<'_, RepoRegistry>,
    path: String,
    file: String,
) -> AppResult<Vec<String>> {
    Ok(registry
        .detached(&path, move |repo| {
            history::file_history(repo, &file, 500, 20_000)
        })
        .await?)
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
#[tauri::command]
pub async fn get_commit_files(
    registry: State<'_, RepoRegistry>,
    path: String,
    oid: String,
) -> AppResult<Vec<CommitFile>> {
    Ok(registry
        .detached(&path, move |repo| history::get_commit_files(repo, &oid))
        .await?)
}

/// One file's diff in a commit.
#[tauri::command]
pub async fn get_commit_file_diff(
    registry: State<'_, RepoRegistry>,
    path: String,
    oid: String,
    file: String,
) -> AppResult<FileDiff> {
    Ok(registry
        .detached(&path, move |repo| {
            history::get_commit_file_diff(repo, &oid, &file)
        })
        .await?)
}

#[tauri::command]
pub async fn search_commits(
    registry: State<'_, RepoRegistry>,
    path: String,
    query: String,
    limit: Option<usize>,
) -> AppResult<Vec<CommitInfo>> {
    let limit = limit.unwrap_or(50).clamp(1, 500);
    Ok(registry
        .detached(&path, move |repo| {
            history::search_commits(repo, &query, limit)
        })
        .await?)
}

/// Each repository's latest History search, so a newer one stops the last.
static SEARCHES: std::sync::LazyLock<
    dashmap::DashMap<String, std::sync::Arc<crate::git::search::Generation>>,
> = std::sync::LazyLock::new(Default::default);

/// History's search: text, a path, and changed content, over the whole
/// history. A newer search for the same repository stops this one.
#[tauri::command]
pub async fn search_history(
    registry: State<'_, RepoRegistry>,
    path: String,
    spec: crate::git::search::SearchSpec,
) -> AppResult<crate::git::search::SearchResult> {
    use std::sync::atomic::Ordering;
    let generation = SEARCHES.entry(path.clone()).or_default().clone();
    let mine = generation.fetch_add(1, Ordering::Relaxed) + 1;
    let mut spec = spec;
    spec.limit = spec.limit.clamp(1, 1000);
    Ok(registry
        .detached(&path, move |repo| {
            crate::git::search::search_history(repo, &spec, &generation, mine)
        })
        .await?)
}

/// Who last changed each line of `file`, as it is in `rev` (HEAD when not
/// given). Off the lock: a long file's history takes a while.
#[tauri::command]
pub async fn blame_file(
    registry: State<'_, RepoRegistry>,
    path: String,
    file: String,
    rev: Option<String>,
) -> AppResult<crate::git::blame::Blame> {
    Ok(registry
        .detached(&path, move |repo| {
            crate::git::blame::blame_file(repo, &file, rev.as_deref())
        })
        .await?)
}

#[tauri::command]
pub async fn list_tree_files(
    registry: State<'_, RepoRegistry>,
    path: String,
    limit: Option<usize>,
) -> AppResult<Vec<String>> {
    let limit = limit.unwrap_or(5000).clamp(1, 50_000);
    Ok(registry
        .detached(&path, move |repo| history::list_tree_files(repo, limit))
        .await?)
}

#[tauri::command]
pub async fn unpushed_commits(
    registry: State<'_, RepoRegistry>,
    path: String,
    limit: Option<usize>,
) -> AppResult<Vec<UnpushedCommit>> {
    let limit = limit.unwrap_or(100).clamp(1, 1000);
    Ok(registry
        .detached(&path, move |repo| history::unpushed_commits(repo, limit))
        .await?)
}

#[tauri::command]
pub async fn remote_overview(
    registry: State<'_, RepoRegistry>,
    path: String,
) -> AppResult<RemoteOverview> {
    Ok(registry.detached(&path, history::remote_overview).await?)
}

#[tauri::command]
pub async fn compare_branches(
    registry: State<'_, RepoRegistry>,
    path: String,
    base: String,
    compare: String,
    since_split: Option<bool>,
) -> AppResult<BranchComparison> {
    Ok(registry
        .detached(&path, move |repo| {
            history::compare_branches(repo, &base, &compare, since_split.unwrap_or(true))
        })
        .await?)
}

#[tauri::command]
pub async fn compare_file_diff(
    registry: State<'_, RepoRegistry>,
    path: String,
    base: String,
    compare: String,
    since_split: Option<bool>,
    file: String,
) -> AppResult<FileDiff> {
    Ok(registry
        .detached(&path, move |repo| {
            history::compare_file_diff(repo, &base, &compare, since_split.unwrap_or(true), &file)
        })
        .await?)
}
