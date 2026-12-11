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

/// Put a dropped stash back, on top of the list (Undo after deleting one):
/// what `git stash store` does. The commit is still there until git cleans up
/// unreachable objects.
pub fn stash_restore(repo: &Repository, oid: &str, message: &str) -> Result<(), CommitmentError> {
    let oid = git2::Oid::from_str(oid)?;
    // A stash is a merge commit of the working tree; refuse anything else.
    let commit = repo.find_commit(oid).map_err(|_| {
        CommitmentError::Refused("That stash is gone for good; it can't be put back.".into())
    })?;
    if commit.parent_count() < 2 {
        return Err(CommitmentError::Refused(
            "That commit isn't a stash.".into(),
        ));
    }
    repo.reference("refs/stash", oid, true, message)?;
    // libgit2 only logs refs/stash once it has a log: make sure the list
    // (which is that log) has this stash on top.
    let mut log = repo.reflog("refs/stash")?;
    if log.get(0).map(|e| e.id_new()) != Some(oid) {
        let sig = repo
            .signature()
            .or_else(|_| git2::Signature::now("Commitment", "commitment@localhost"))?;
        log.append(oid, &sig, Some(message))?;
        log.write()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_dropped_stash_can_be_put_back() {
        let (_tmp, path) = init_repo();
        let mut repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "one\n", "init");
        write_file(repo.workdir().unwrap(), "a.txt", "two\n");
        stash_save(&mut repo, Some("first"), false).unwrap();
        write_file(repo.workdir().unwrap(), "a.txt", "three\n");
        stash_save(&mut repo, Some("second"), false).unwrap();

        // One of two, then the last one.
        for _ in 0..2 {
            let list = stash_list(&mut repo).unwrap();
            let gone = list.last().unwrap().clone();
            stash_drop(&mut repo, gone.index).unwrap();
            assert_eq!(stash_list(&mut repo).unwrap().len(), list.len() - 1);
            stash_restore(&repo, &gone.oid, &gone.message).unwrap();
            let back = stash_list(&mut repo).unwrap();
            assert_eq!(back.len(), list.len());
            assert_eq!(back[0].oid, gone.oid);
            assert_eq!(back[0].message, gone.message);
            stash_drop(&mut repo, 0).unwrap();
        }
        assert!(stash_list(&mut repo).unwrap().is_empty());
        let head = repo.head().unwrap().target().unwrap().to_string();
        assert!(stash_restore(&repo, &head, "x").is_err());
    }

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

    fn read(repo: &Repository, rel: &str) -> String {
        std::fs::read_to_string(repo.workdir().unwrap().join(rel)).unwrap()
    }

    #[test]
    fn save_with_nothing_to_stash_is_an_error() {
        let (_tmp, path) = init_repo();
        let mut repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "one\n", "init");
        assert!(stash_save(&mut repo, None, false).is_err());
        assert!(stash_list(&mut repo).unwrap().is_empty());
    }

    #[test]
    fn save_without_untracked_leaves_new_files_in_place() {
        let (_tmp, path) = init_repo();
        let mut repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "one\n", "init");
        write_file(repo.workdir().unwrap(), "a.txt", "edited\n");
        write_file(repo.workdir().unwrap(), "new.txt", "fresh\n");

        stash_save(&mut repo, None, false).unwrap();
        assert_eq!(read(&repo, "a.txt"), "one\n");
        assert_eq!(read(&repo, "new.txt"), "fresh\n");
    }

    #[test]
    fn list_is_newest_first_with_matching_oids() {
        let (_tmp, path) = init_repo();
        let mut repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "one\n", "init");
        write_file(repo.workdir().unwrap(), "a.txt", "first\n");
        let older = stash_save(&mut repo, Some("older"), false).unwrap();
        write_file(repo.workdir().unwrap(), "a.txt", "second\n");
        let newer = stash_save(&mut repo, Some("newer"), false).unwrap();

        let list = stash_list(&mut repo).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!((list[0].index, list[0].oid.as_str()), (0, newer.as_str()));
        assert_eq!((list[1].index, list[1].oid.as_str()), (1, older.as_str()));
        assert!(list[0].message.contains("newer"));
        assert!(list[1].message.contains("older"));
    }

    #[test]
    fn save_without_a_message_uses_gits_wip_message() {
        let (_tmp, path) = init_repo();
        let mut repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "one\n", "init");
        write_file(repo.workdir().unwrap(), "a.txt", "edited\n");
        stash_save(&mut repo, None, false).unwrap();
        let list = stash_list(&mut repo).unwrap();
        assert!(
            list[0].message.starts_with("WIP on "),
            "{}",
            list[0].message
        );
    }

    #[test]
    fn pop_and_drop_by_index_leave_the_other_entries() {
        let (_tmp, path) = init_repo();
        let mut repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "one\n", "init");
        write_file(repo.workdir().unwrap(), "a.txt", "first\n");
        stash_save(&mut repo, Some("first"), false).unwrap();
        write_file(repo.workdir().unwrap(), "b.txt", "untracked\n");
        stash_save(&mut repo, Some("second"), true).unwrap();
        write_file(repo.workdir().unwrap(), "a.txt", "third\n");
        stash_save(&mut repo, Some("third"), false).unwrap();

        // Pop the oldest (index 2): its change comes back; the others stay.
        stash_pop(&mut repo, 2).unwrap();
        assert_eq!(read(&repo, "a.txt"), "first\n");
        let messages: Vec<String> = stash_list(&mut repo)
            .unwrap()
            .into_iter()
            .map(|e| e.message)
            .collect();
        assert_eq!(messages.len(), 2);
        assert!(messages[0].contains("third") && messages[1].contains("second"));

        stash_drop(&mut repo, 0).unwrap();
        let list = stash_list(&mut repo).unwrap();
        assert_eq!(list.len(), 1);
        assert!(list[0].message.contains("second"));
        assert_eq!(list[0].index, 0);
    }

    #[test]
    fn out_of_range_indexes_are_errors() {
        let (_tmp, path) = init_repo();
        let mut repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "one\n", "init");
        write_file(repo.workdir().unwrap(), "a.txt", "edited\n");
        stash_save(&mut repo, None, false).unwrap();

        assert!(stash_apply(&mut repo, 1).is_err());
        assert!(stash_pop(&mut repo, 1).is_err());
        assert!(stash_drop(&mut repo, 1).is_err());
        assert_eq!(stash_list(&mut repo).unwrap().len(), 1);
        assert_eq!(read(&repo, "a.txt"), "one\n");
    }

    #[test]
    fn apply_over_a_conflicting_edit_is_refused_and_keeps_the_entry() {
        let (_tmp, path) = init_repo();
        let mut repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "one\n", "init");
        write_file(repo.workdir().unwrap(), "a.txt", "stashed\n");
        stash_save(&mut repo, None, false).unwrap();
        // An uncommitted edit to the same file.
        write_file(repo.workdir().unwrap(), "a.txt", "mine\n");

        assert!(stash_apply(&mut repo, 0).is_err());
        assert!(stash_pop(&mut repo, 0).is_err());
        assert_eq!(read(&repo, "a.txt"), "mine\n");
        assert_eq!(stash_list(&mut repo).unwrap().len(), 1);
    }

    #[test]
    fn pop_onto_a_conflicting_commit_keeps_the_entry() {
        let (_tmp, path) = init_repo();
        let mut repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "base\n", "init");
        write_file(repo.workdir().unwrap(), "a.txt", "stashed\n");
        stash_save(&mut repo, None, false).unwrap();
        // A committed change to the same line.
        commit_file(&repo, "a.txt", "committed\n", "later");

        let err = stash_pop(&mut repo, 0).unwrap_err();
        assert!(err.to_string().contains("stash was kept"), "{err}");
        assert_eq!(stash_list(&mut repo).unwrap().len(), 1);
        assert!(repo.index().unwrap().has_conflicts());
        let text = read(&repo, "a.txt");
        assert!(
            text.contains("stashed") && text.contains("committed"),
            "{text}"
        );
    }
}
