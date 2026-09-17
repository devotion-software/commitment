//! Linked worktree management: list, add, remove.

use std::path::Path;

use git2::{Repository, WorktreeAddOptions, WorktreePruneOptions};

use super::dto::WorktreeInfo;
use crate::error::CommitmentError;

/// List all linked worktrees.
pub fn list_worktrees(repo: &Repository) -> Result<Vec<WorktreeInfo>, CommitmentError> {
    let mut out = Vec::new();
    for name in repo.worktrees()?.iter().flatten() {
        let wt = repo.find_worktree(name)?;
        let locked = matches!(wt.is_locked()?, git2::WorktreeLockStatus::Locked(_));
        out.push(WorktreeInfo {
            name: name.to_string(),
            path: wt.path().to_string_lossy().into_owned(),
            locked,
        });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

/// Add a new worktree named `name` at `path` (checks out HEAD).
pub fn add_worktree(
    repo: &Repository,
    name: &str,
    path: &str,
) -> Result<WorktreeInfo, CommitmentError> {
    let mut opts = WorktreeAddOptions::new();
    let wt = repo.worktree(name, Path::new(path), Some(&opts))?;
    // (opts is consumed by reference; keep it alive until after the call.)
    let _ = &mut opts;
    Ok(WorktreeInfo {
        name: wt.name().unwrap_or(name).to_string(),
        path: wt.path().to_string_lossy().into_owned(),
        locked: false,
    })
}

/// Remove (prune) a worktree, deleting its working directory.
pub fn remove_worktree(repo: &Repository, name: &str) -> Result<(), CommitmentError> {
    let wt = repo.find_worktree(name)?;
    let mut opts = WorktreePruneOptions::new();
    opts.valid(true).working_tree(true);
    wt.prune(Some(&mut opts))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::test_support::{commit_file, init_repo};

    #[test]
    fn add_list_remove_worktree() {
        let (tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "hi", "init");

        assert!(list_worktrees(&repo).unwrap().is_empty());

        let wt_path = tmp.path().parent().unwrap().join("wt-feature");
        let info = add_worktree(&repo, "feature", wt_path.to_str().unwrap()).unwrap();
        assert_eq!(info.name, "feature");
        assert!(wt_path.exists());

        let list = list_worktrees(&repo).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "feature");

        remove_worktree(&repo, "feature").unwrap();
        assert!(list_worktrees(&repo).unwrap().is_empty());
    }
}
