//! Stash management: save, list, apply, pop, drop.

use git2::{Repository, StashApplyOptions, StashFlags};

use super::dto::StashEntry;
use crate::error::CommitmentError;

fn stasher(repo: &Repository) -> Result<git2::Signature<'static>, CommitmentError> {
    match repo.signature() {
        Ok(s) => Ok(s.to_owned()),
        Err(_) => Ok(git2::Signature::now("Commitment", "commitment@localhost")?),
    }
}

/// Save the working directory and index to a new stash. Returns its oid.
pub fn stash_save(
    repo: &mut Repository,
    message: Option<&str>,
    include_untracked: bool,
) -> Result<String, CommitmentError> {
    let sig = stasher(repo)?;
    let mut flags = StashFlags::DEFAULT;
    if include_untracked {
        flags |= StashFlags::INCLUDE_UNTRACKED;
    }
    let oid = repo.stash_save2(&sig, message, Some(flags))?;
    Ok(oid.to_string())
}

/// List all stash entries, newest first (index 0 == most recent).
pub fn stash_list(repo: &mut Repository) -> Result<Vec<StashEntry>, CommitmentError> {
    let mut entries = Vec::new();
    repo.stash_foreach(|index, message, oid| {
        entries.push(StashEntry {
            index,
            message: message.to_string(),
            oid: oid.to_string(),
        });
        true
    })?;
    Ok(entries)
}

/// Apply a stash entry without removing it from the stash list. If the apply
/// leaves conflicts in the working tree, that is surfaced as an error (the
/// markers are written and the entry is kept, matching `git stash apply`).
pub fn stash_apply(repo: &mut Repository, index: usize) -> Result<(), CommitmentError> {
    let mut opts = StashApplyOptions::new();
    repo.stash_apply(index, Some(&mut opts))?;
    if repo.index()?.has_conflicts() {
        return Err(CommitmentError::InvalidPath(
            "stash applied with conflicts — resolve them in the working tree".into(),
        ));
    }
    Ok(())
}

/// Apply a stash entry and remove it from the list — but only when the apply is
/// clean. libgit2's `stash_pop` drops the entry even on a conflicting apply
/// (silent data loss); this instead applies, and drops only if there were no
/// conflicts, keeping the entry so the user can retry (matching `git stash pop`).
pub fn stash_pop(repo: &mut Repository, index: usize) -> Result<(), CommitmentError> {
    let mut opts = StashApplyOptions::new();
    repo.stash_apply(index, Some(&mut opts))?;
    if repo.index()?.has_conflicts() {
        return Err(CommitmentError::InvalidPath(
            "stash pop left conflicts — the stash was kept; resolve the conflicts".into(),
        ));
    }
    repo.stash_drop(index)?;
    Ok(())
}

/// Discard a stash entry.
pub fn stash_drop(repo: &mut Repository, index: usize) -> Result<(), CommitmentError> {
    repo.stash_drop(index)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::status::get_status;
    use crate::git::test_support::{commit_file, init_repo, write_file};

    #[test]
    fn save_stashes_changes_and_cleans_worktree() {
        let (_tmp, path) = init_repo();
        let mut repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "one\n", "init");
        write_file(repo.workdir().unwrap(), "a.txt", "one\ntwo\n");

        stash_save(&mut repo, Some("wip"), false).unwrap();

        // Working tree is clean after stashing.
        let status = get_status(&repo).unwrap();
        assert!(status.unstaged.is_empty());
        assert!(status.staged.is_empty());

        let list = stash_list(&mut repo).unwrap();
        assert_eq!(list.len(), 1);
        assert!(list[0].message.contains("wip"));
    }

    #[test]
    fn apply_restores_changes_and_keeps_entry() {
        let (_tmp, path) = init_repo();
        let mut repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "one\n", "init");
        write_file(repo.workdir().unwrap(), "a.txt", "one\ntwo\n");
        stash_save(&mut repo, None, false).unwrap();

        stash_apply(&mut repo, 0).unwrap();

        let content = std::fs::read_to_string(repo.workdir().unwrap().join("a.txt")).unwrap();
        assert_eq!(content, "one\ntwo\n");
        assert_eq!(stash_list(&mut repo).unwrap().len(), 1);
    }

    #[test]
    fn pop_restores_and_removes_entry() {
        let (_tmp, path) = init_repo();
        let mut repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "one\n", "init");
        write_file(repo.workdir().unwrap(), "a.txt", "one\ntwo\n");
        stash_save(&mut repo, None, false).unwrap();

        stash_pop(&mut repo, 0).unwrap();

        assert!(stash_list(&mut repo).unwrap().is_empty());
        let content = std::fs::read_to_string(repo.workdir().unwrap().join("a.txt")).unwrap();
        assert_eq!(content, "one\ntwo\n");
    }

    #[test]
    fn drop_removes_without_restoring() {
        let (_tmp, path) = init_repo();
        let mut repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "one\n", "init");
        write_file(repo.workdir().unwrap(), "a.txt", "one\ntwo\n");
        stash_save(&mut repo, None, false).unwrap();

        stash_drop(&mut repo, 0).unwrap();

        assert!(stash_list(&mut repo).unwrap().is_empty());
        // Change was NOT restored.
        let content = std::fs::read_to_string(repo.workdir().unwrap().join("a.txt")).unwrap();
        assert_eq!(content, "one\n");
    }

    #[test]
    fn include_untracked_stashes_new_files() {
        let (_tmp, path) = init_repo();
        let mut repo = Repository::open(&path).unwrap();
        commit_file(&repo, "seed", "x", "seed");
        write_file(repo.workdir().unwrap(), "new.txt", "fresh");

        stash_save(&mut repo, Some("with untracked"), true).unwrap();

        assert!(!repo.workdir().unwrap().join("new.txt").exists());
        stash_pop(&mut repo, 0).unwrap();
        assert!(repo.workdir().unwrap().join("new.txt").exists());
    }
}
