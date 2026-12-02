//! Working-tree / index status computation.

use std::collections::HashMap;

use git2::{Diff, DiffFindOptions, DiffOptions, Patch, Repository, Status, StatusOptions};

use super::dto::{FileStatus, RepoStatus, StatusEntry};
use crate::error::CommitmentError;

/// Map libgit2 index (HEAD → index) status bits to our `FileStatus`.
fn index_status(s: Status) -> Option<FileStatus> {
    if s.contains(Status::INDEX_NEW) {
        Some(FileStatus::New)
    } else if s.contains(Status::INDEX_MODIFIED) {
        Some(FileStatus::Modified)
    } else if s.contains(Status::INDEX_DELETED) {
        Some(FileStatus::Deleted)
    } else if s.contains(Status::INDEX_RENAMED) {
        Some(FileStatus::Renamed)
    } else if s.contains(Status::INDEX_TYPECHANGE) {
        Some(FileStatus::Typechange)
    } else {
        None
    }
}

/// Map libgit2 working-tree (index → workdir) status bits to our `FileStatus`.
fn worktree_status(s: Status) -> Option<FileStatus> {
    if s.contains(Status::CONFLICTED) {
        Some(FileStatus::Conflicted)
    } else if s.contains(Status::WT_NEW) {
        Some(FileStatus::New)
    } else if s.contains(Status::WT_MODIFIED) {
        Some(FileStatus::Modified)
    } else if s.contains(Status::WT_DELETED) {
        Some(FileStatus::Deleted)
    } else if s.contains(Status::WT_RENAMED) {
        Some(FileStatus::Renamed)
    } else if s.contains(Status::WT_TYPECHANGE) {
        Some(FileStatus::Typechange)
    } else {
        None
    }
}

/// Above this many changed files the +/− counts are skipped (they'd mean
/// diffing every file on every refresh); the files still list.
const STAT_FILE_LIMIT: usize = 1000;
/// Files bigger than this count as binary for the +/− counts.
const STAT_MAX_FILE_BYTES: i64 = 512 * 1024;

/// Lines added and deleted per path (keyed by new path, else old path) in a
/// diff — `git diff --numstat`. Binary files count as zero.
fn line_stats(diff: &mut Diff) -> Result<HashMap<String, (usize, usize)>, CommitmentError> {
    if diff.deltas().len() > STAT_FILE_LIMIT {
        return Ok(HashMap::new());
    }
    let mut find = DiffFindOptions::new();
    find.renames(true);
    diff.find_similar(Some(&mut find))?;
    let mut stats = HashMap::new();
    for idx in 0..diff.deltas().len() {
        let Some(delta) = diff.get_delta(idx) else {
            continue;
        };
        let Some(path) = delta.new_file().path().or_else(|| delta.old_file().path()) else {
            continue;
        };
        let path = path.to_string_lossy().into_owned();
        let counts = match Patch::from_diff(diff, idx)? {
            Some(patch) => {
                let (_, additions, deletions) = patch.line_stats()?;
                (additions, deletions)
            }
            None => (0, 0),
        };
        stats.insert(path, counts);
    }
    Ok(stats)
}

/// Per-path line counts for the staged (HEAD → index) and unstaged
/// (index → workdir, untracked files included) sides.
type SideStats = HashMap<String, (usize, usize)>;
fn status_line_stats(repo: &Repository) -> Result<(SideStats, SideStats), CommitmentError> {
    let head_tree = match repo.head() {
        Ok(head) => Some(head.peel_to_tree()?),
        Err(e) if e.code() == git2::ErrorCode::UnbornBranch => None,
        Err(e) => return Err(e.into()),
    };
    let index = repo.index()?;
    let mut opts = DiffOptions::new();
    opts.context_lines(0).max_size(STAT_MAX_FILE_BYTES);
    let mut staged = repo.diff_tree_to_index(head_tree.as_ref(), Some(&index), Some(&mut opts))?;

    let mut opts = DiffOptions::new();
    opts.include_untracked(true)
        .recurse_untracked_dirs(true)
        .show_untracked_content(true)
        .context_lines(0)
        .max_size(STAT_MAX_FILE_BYTES);
    let mut unstaged = repo.diff_index_to_workdir(Some(&index), Some(&mut opts))?;

    Ok((line_stats(&mut staged)?, line_stats(&mut unstaged)?))
}

/// Compute the full status snapshot for `repo`.
pub fn get_status(repo: &Repository) -> Result<RepoStatus, CommitmentError> {
    let mut opts = StatusOptions::new();
    opts.include_untracked(true)
        .recurse_untracked_dirs(true)
        .renames_head_to_index(true)
        .renames_index_to_workdir(true)
        .include_ignored(false);

    let statuses = repo.statuses(Some(&mut opts))?;

    let mut staged = Vec::new();
    let mut unstaged = Vec::new();
    // Conflicted files have no single index entry to diff; their counts stay 0.
    let (staged_lines, unstaged_lines) = status_line_stats(repo).unwrap_or_default();

    for entry in statuses.iter() {
        let s = entry.status();
        let path = entry.path().unwrap_or_default().to_string();

        if let Some(status) = index_status(s) {
            let orig_path = entry
                .head_to_index()
                .and_then(|d| d.old_file().path())
                .map(|p| p.to_string_lossy().into_owned())
                .filter(|op| op != &path);
            let (additions, deletions) = staged_lines.get(&path).copied().unwrap_or((0, 0));
            staged.push(StatusEntry {
                path: path.clone(),
                orig_path,
                status,
                staged: true,
                unstaged: false,
                additions,
                deletions,
            });
        }

        if let Some(status) = worktree_status(s) {
            let orig_path = entry
                .index_to_workdir()
                .and_then(|d| d.old_file().path())
                .map(|p| p.to_string_lossy().into_owned())
                .filter(|op| op != &path);
            let (additions, deletions) = unstaged_lines.get(&path).copied().unwrap_or((0, 0));
            unstaged.push(StatusEntry {
                path,
                orig_path,
                status,
                staged: false,
                unstaged: true,
                additions,
                deletions,
            });
        }
    }

    staged.sort_by(|a, b| a.path.cmp(&b.path));
    unstaged.sort_by(|a, b| a.path.cmp(&b.path));

    let (branch, detached) = current_branch(repo)?;
    let (upstream, ahead, behind) = upstream_divergence(repo)?;

    Ok(RepoStatus {
        branch,
        upstream,
        ahead,
        behind,
        detached,
        staged,
        unstaged,
    })
}

/// Return the current branch shorthand and whether HEAD is detached.
/// An unborn branch (no commits yet) yields the symbolic target name.
pub fn current_branch(repo: &Repository) -> Result<(Option<String>, bool), CommitmentError> {
    match repo.head() {
        Ok(head) => {
            if head.is_branch() {
                Ok((head.shorthand().map(str::to_string), false))
            } else {
                // Detached HEAD.
                Ok((head.shorthand().map(str::to_string), true))
            }
        }
        Err(e) if e.code() == git2::ErrorCode::UnbornBranch => {
            // Repo with no commits: read the symbolic HEAD target.
            let name = repo
                .find_reference("HEAD")
                .ok()
                .and_then(|r| r.symbolic_target().map(str::to_string))
                .map(|t| t.trim_start_matches("refs/heads/").to_string());
            Ok((name, false))
        }
        Err(e) => Err(e.into()),
    }
}

/// Compute (upstream shorthand, ahead, behind) for the current branch.
pub(crate) fn upstream_divergence(
    repo: &Repository,
) -> Result<(Option<String>, usize, usize), CommitmentError> {
    let head = match repo.head() {
        Ok(h) if h.is_branch() => h,
        _ => return Ok((None, 0, 0)),
    };
    let local_oid = match head.target() {
        Some(oid) => oid,
        None => return Ok((None, 0, 0)),
    };
    let branch_name = match head.shorthand() {
        Some(n) => n,
        None => return Ok((None, 0, 0)),
    };
    let branch = repo.find_branch(branch_name, git2::BranchType::Local)?;
    let upstream = match branch.upstream() {
        Ok(u) => u,
        Err(_) => return Ok((None, 0, 0)),
    };
    let upstream_name = upstream
        .name()?
        .map(str::to_string)
        .or_else(|| upstream.get().shorthand().map(str::to_string));
    let upstream_oid = match upstream.get().target() {
        Some(oid) => oid,
        None => return Ok((upstream_name, 0, 0)),
    };
    let (ahead, behind) = repo.graph_ahead_behind(local_oid, upstream_oid)?;
    Ok((upstream_name, ahead, behind))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::test_support::{commit_file, init_repo, write_file};

    #[test]
    fn empty_repo_has_unborn_branch_and_no_changes() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let status = get_status(&repo).unwrap();
        assert!(status.staged.is_empty());
        assert!(status.unstaged.is_empty());
        assert!(!status.detached);
        // Default branch name is main or master depending on git config.
        assert!(status.branch.is_some());
    }

    #[test]
    fn entries_carry_line_counts_per_side() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let dir = repo.workdir().unwrap().to_path_buf();
        commit_file(&repo, "a.txt", "one\ntwo\nthree\n", "init");
        // Stage one change, then make a further unstaged one.
        write_file(&dir, "a.txt", "one\nTWO\nthree\n");
        let mut index = repo.index().unwrap();
        index.add_path(std::path::Path::new("a.txt")).unwrap();
        index.write().unwrap();
        write_file(&dir, "a.txt", "one\nTWO\nthree\nfour\nfive\n");
        write_file(&dir, "new.txt", "x\ny\n");

        let status = get_status(&repo).unwrap();
        let staged = status.staged.iter().find(|e| e.path == "a.txt").unwrap();
        assert_eq!((staged.additions, staged.deletions), (1, 1));
        let unstaged = status.unstaged.iter().find(|e| e.path == "a.txt").unwrap();
        assert_eq!((unstaged.additions, unstaged.deletions), (2, 0));
        let untracked = status
            .unstaged
            .iter()
            .find(|e| e.path == "new.txt")
            .unwrap();
        assert_eq!((untracked.additions, untracked.deletions), (2, 0));
    }

    #[test]
    fn untracked_file_shows_as_unstaged_new() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        write_file(repo.workdir().unwrap(), "a.txt", "hello");
        let status = get_status(&repo).unwrap();
        assert_eq!(status.unstaged.len(), 1);
        assert_eq!(status.unstaged[0].path, "a.txt");
        assert_eq!(status.unstaged[0].status, FileStatus::New);
        assert!(status.staged.is_empty());
    }

    #[test]
    fn committed_then_modified_shows_unstaged_modified() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "one\n", "init");
        write_file(repo.workdir().unwrap(), "a.txt", "one\ntwo\n");
        let status = get_status(&repo).unwrap();
        assert_eq!(status.unstaged.len(), 1);
        assert_eq!(status.unstaged[0].status, FileStatus::Modified);
    }

    #[test]
    fn staged_new_file_shows_in_staged() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "seed.txt", "x", "seed");
        write_file(repo.workdir().unwrap(), "b.txt", "new");
        let mut index = repo.index().unwrap();
        index.add_path(std::path::Path::new("b.txt")).unwrap();
        index.write().unwrap();
        let status = get_status(&repo).unwrap();
        assert_eq!(status.staged.len(), 1);
        assert_eq!(status.staged[0].path, "b.txt");
        assert_eq!(status.staged[0].status, FileStatus::New);
    }

    #[test]
    fn current_branch_reports_name_after_commit() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "hi", "init");
        let (branch, detached) = current_branch(&repo).unwrap();
        assert!(!detached);
        assert!(branch.is_some());
    }
}
