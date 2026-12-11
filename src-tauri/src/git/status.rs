//! Working-tree / index status computation.

use std::collections::HashSet;

use git2::{Delta, Diff, DiffFindOptions, DiffOptions, Patch, Repository};

use super::dto::{FileStatus, RepoStatus, StatusEntry};
use crate::error::CommitmentError;

/// Above this many changed files the +/− counts are skipped (they'd mean
/// diffing every file on every refresh); the files still list.
const STAT_FILE_LIMIT: usize = 1000;
/// Files bigger than this count as binary for the +/− counts.
const STAT_MAX_FILE_BYTES: i64 = 512 * 1024;

fn delta_status(d: Delta) -> Option<FileStatus> {
    match d {
        Delta::Added | Delta::Untracked | Delta::Copied => Some(FileStatus::New),
        Delta::Modified => Some(FileStatus::Modified),
        Delta::Deleted => Some(FileStatus::Deleted),
        Delta::Renamed => Some(FileStatus::Renamed),
        Delta::Typechange => Some(FileStatus::Typechange),
        Delta::Conflicted => Some(FileStatus::Conflicted),
        Delta::Unmodified | Delta::Ignored | Delta::Unreadable => None,
    }
}

/// The entries of one side's diff (HEAD → index, or index → working tree),
/// with their +/− counts, skipping `skip` paths (conflicts, listed apart).
fn entries_of(
    diff: &mut Diff,
    staged: bool,
    skip: &HashSet<String>,
) -> Result<Vec<StatusEntry>, CommitmentError> {
    let mut find = DiffFindOptions::new();
    find.renames(true).for_untracked(true);
    diff.find_similar(Some(&mut find))?;
    let with_stats = diff.deltas().len() <= STAT_FILE_LIMIT;
    let mut out = Vec::new();
    for idx in 0..diff.deltas().len() {
        let Some(delta) = diff.get_delta(idx) else {
            continue;
        };
        let Some(status) = delta_status(delta.status()) else {
            continue;
        };
        let new_path = delta
            .new_file()
            .path()
            .map(|p| p.to_string_lossy().into_owned());
        let old_path = delta
            .old_file()
            .path()
            .map(|p| p.to_string_lossy().into_owned());
        let Some(path) = new_path.clone().or(old_path.clone()) else {
            continue;
        };
        if skip.contains(&path) {
            continue;
        }
        let (additions, deletions) = if with_stats {
            match Patch::from_diff(diff, idx)? {
                Some(patch) => {
                    let (_, a, d) = patch.line_stats()?;
                    (a, d)
                }
                None => (0, 0),
            }
        } else {
            (0, 0)
        };
        out.push(StatusEntry {
            orig_path: old_path.filter(|op| op != &path),
            path,
            status,
            staged,
            unstaged: !staged,
            additions,
            deletions,
        });
    }
    Ok(out)
}

/// Compute the full status snapshot for `repo`: staged (HEAD → index) and
/// unstaged (index → working tree, untracked files included) changes, with
/// +/− counts. One pass over each side — the two diffs give both the file
/// list and the counts.
pub fn get_status(repo: &Repository) -> Result<RepoStatus, CommitmentError> {
    let head_tree = match repo.head() {
        Ok(head) => Some(head.peel_to_tree()?),
        Err(e) if e.code() == git2::ErrorCode::UnbornBranch => None,
        Err(e) => return Err(e.into()),
    };
    let index = repo.index()?;

    // Conflicted paths: listed once, under unstaged (they're resolved in the
    // working tree), with no counts (there's no single index entry to diff).
    let mut conflicted: Vec<String> = Vec::new();
    if index.has_conflicts() {
        for c in index.conflicts()? {
            let c = c?;
            if let Some(e) = c.our.or(c.their).or(c.ancestor) {
                conflicted.push(String::from_utf8_lossy(&e.path).into_owned());
            }
        }
    }
    let skip: HashSet<String> = conflicted.iter().cloned().collect();

    let mut opts = DiffOptions::new();
    opts.context_lines(0)
        .include_typechange(true)
        .max_size(STAT_MAX_FILE_BYTES);
    let mut staged_diff =
        repo.diff_tree_to_index(head_tree.as_ref(), Some(&index), Some(&mut opts))?;
    let mut staged = entries_of(&mut staged_diff, true, &skip)?;

    let mut opts = DiffOptions::new();
    opts.include_untracked(true)
        .recurse_untracked_dirs(true)
        .show_untracked_content(true)
        .include_typechange(true)
        .context_lines(0)
        .max_size(STAT_MAX_FILE_BYTES);
    let mut unstaged_diff = repo.diff_index_to_workdir(Some(&index), Some(&mut opts))?;
    let mut unstaged = entries_of(&mut unstaged_diff, false, &skip)?;
    unstaged.extend(conflicted.into_iter().map(|path| StatusEntry {
        path,
        orig_path: None,
        status: FileStatus::Conflicted,
        staged: false,
        unstaged: true,
        additions: 0,
        deletions: 0,
    }));

    staged.sort_by(|a, b| a.path.cmp(&b.path));
    unstaged.sort_by(|a, b| a.path.cmp(&b.path));

    let (branch, detached) = current_branch(repo)?;
    let (upstream, ahead, behind) = upstream_divergence(repo)?;
    let gone = crate::git::branch_stats::gone_upstream(repo);
    let upstream_rewritten = ahead > 0 && behind > 0 && upstream_rewritten(repo);

    Ok(RepoStatus {
        branch,
        upstream,
        ahead,
        behind,
        detached,
        staged,
        unstaged,
        upstream_gone: gone.gone,
        merged_into: gone.merged_into,
        base_branch: gone.base,
        upstream_rewritten,
    })
}

/// Whether the current branch's upstream tip is a commit the branch itself
/// pointed at before (in `refs/heads/<branch>`'s reflog): the branch was
/// pushed from here and then rewritten (rebase, amend, reset). Commits a
/// teammate pushed were never the branch's own tip here, so they read false.
fn upstream_rewritten(repo: &Repository) -> bool {
    let Ok(head) = repo.head() else { return false };
    let (Some(name), true) = (head.name(), head.is_branch()) else {
        return false;
    };
    let Some(upstream_oid) = head
        .shorthand()
        .and_then(|b| repo.find_branch(b, git2::BranchType::Local).ok())
        .and_then(|b| b.upstream().ok())
        .and_then(|u| u.get().target())
    else {
        return false;
    };
    let Ok(log) = repo.reflog(name) else {
        return false;
    };
    let was_tip = log
        .iter()
        .any(|e| e.id_new() == upstream_oid || e.id_old() == upstream_oid);
    was_tip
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
    fn counts_lines_on_both_sides_including_new_files() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "one\n", "init");
        let w = repo.workdir().unwrap().to_path_buf();
        write_file(&w, "a.txt", "one\ntwo\n");
        let mut index = repo.index().unwrap();
        index.add_path(std::path::Path::new("a.txt")).unwrap();
        index.write().unwrap();
        write_file(&w, "a.txt", "zero\none\ntwo\n");
        write_file(&w, "new.txt", "x\ny\nz\n");

        let status = get_status(&repo).unwrap();
        let staged = &status.staged[0];
        assert_eq!(
            (staged.path.as_str(), staged.additions, staged.deletions),
            ("a.txt", 1, 0)
        );
        let a = status.unstaged.iter().find(|e| e.path == "a.txt").unwrap();
        assert_eq!((a.additions, a.deletions), (1, 0));
        let n = status
            .unstaged
            .iter()
            .find(|e| e.path == "new.txt")
            .unwrap();
        assert_eq!((n.status, n.additions), (FileStatus::New, 3));
    }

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
