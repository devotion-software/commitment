//! The History view's commit actions (SPEC §4): look at a commit's code
//! (detached checkout), undo it (revert), and copy it to a branch
//! (cherry-pick, onto another branch without switching to it).

use git2::{build::CheckoutBuilder, Oid, Repository, Signature};

use super::cherrypick;
use crate::error::CommitmentError;

fn committer(repo: &Repository) -> Result<Signature<'static>, CommitmentError> {
    Ok(match repo.signature() {
        Ok(s) => s.to_owned(),
        Err(_) => Signature::now("Commitment", "commitment@localhost")?,
    })
}

/// Check out `oid` as a detached HEAD: look at the code as it was, without
/// moving any branch. Uncommitted changes come along when they don't clash;
/// if they would be overwritten, nothing changes and the user is told why.
pub fn checkout_commit(repo: &Repository, oid_str: &str) -> Result<(), CommitmentError> {
    let oid = Oid::from_str(oid_str)?;
    let commit = repo.find_commit(oid)?;
    let mut opts = CheckoutBuilder::new();
    opts.safe();
    if let Err(e) = repo.checkout_tree(commit.as_object(), Some(&mut opts)) {
        if e.code() == git2::ErrorCode::Conflict {
            return Err(CommitmentError::Refused(
                "Your uncommitted changes would be overwritten. Commit or stash them first.".into(),
            ));
        }
        return Err(e.into());
    }
    repo.set_head_detached(oid)?;
    Ok(())
}

/// Undo `oid` by adding a new commit that reverses it (`git revert`). Returns
/// the new commit, or `None` when the revert stopped on conflicts (left in the
/// working tree for the conflict view, with REVERT_HEAD set).
pub fn revert_commit(repo: &Repository, oid_str: &str) -> Result<Option<String>, CommitmentError> {
    let oid = Oid::from_str(oid_str)?;
    let commit = repo.find_commit(oid)?;
    if commit.parent_count() > 1 {
        return Err(CommitmentError::Refused(
            "Undoing a merge commit isn't supported yet.".into(),
        ));
    }
    repo.revert(&commit, None)?;
    let mut index = repo.index()?;
    if index.has_conflicts() {
        return Ok(None);
    }
    let tree = repo.find_tree(index.write_tree()?)?;
    let head = repo.head()?.peel_to_commit()?;
    if tree.id() == head.tree_id() {
        repo.cleanup_state()?;
        return Err(CommitmentError::Refused(
            "Nothing to undo: this commit's changes aren't on this branch.".into(),
        ));
    }
    let message = format!(
        "Revert \"{}\"\n\nThis reverts commit {}.\n",
        commit.summary().unwrap_or_default(),
        commit.id()
    );
    let sig = committer(repo)?;
    let new_oid = repo.commit(Some("HEAD"), &sig, &sig, &message, &tree, &[&head])?;
    repo.cleanup_state()?;
    Ok(Some(new_oid.to_string()))
}

/// Copy `oid` onto `branch` (`git cherry-pick`). Onto the current branch it
/// applies to the working tree as usual (conflicts are left to resolve).
/// Onto another branch it's done in memory, without switching: if that would
/// conflict, nothing changes and the user is told to switch and copy there.
/// Returns the new commit, or `None` when it stopped on conflicts or the
/// change was already there.
pub fn cherry_pick_onto(
    repo: &Repository,
    oid_str: &str,
    branch: &str,
) -> Result<Option<String>, CommitmentError> {
    let current = repo
        .head()
        .ok()
        .filter(|h| h.is_branch())
        .and_then(|h| h.shorthand().map(str::to_string));
    if current.as_deref() == Some(branch) {
        return cherrypick::cherry_pick(repo, oid_str);
    }

    let commit = repo.find_commit(Oid::from_str(oid_str)?)?;
    let target = repo.find_branch(branch, git2::BranchType::Local)?;
    let onto = target.get().peel_to_commit()?;
    let mut index = repo.cherrypick_commit(&commit, &onto, 0, None)?;
    if index.has_conflicts() {
        return Err(CommitmentError::Refused(format!(
            "Copying it onto {branch} would conflict. Switch to {branch} and copy it there to resolve the conflict."
        )));
    }
    let tree = repo.find_tree(index.write_tree_to(repo)?)?;
    if tree.id() == onto.tree_id() {
        return Ok(None);
    }
    let new_oid = repo.commit(
        Some(&format!("refs/heads/{branch}")),
        &commit.author(),
        &committer(repo)?,
        commit.message().unwrap_or_default(),
        &tree,
        &[&onto],
    )?;
    Ok(Some(new_oid.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::branch::{checkout_branch, create_branch};
    use crate::git::status::current_branch;
    use crate::git::test_support::{commit_file, init_repo, write_file};

    fn read(repo: &Repository, rel: &str) -> String {
        std::fs::read_to_string(repo.workdir().unwrap().join(rel)).unwrap()
    }

    #[test]
    fn checkout_commit_detaches_at_the_commit() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let first = commit_file(&repo, "a.txt", "one\n", "first");
        commit_file(&repo, "a.txt", "two\n", "second");
        checkout_commit(&repo, &first).unwrap();
        assert!(repo.head_detached().unwrap());
        assert_eq!(read(&repo, "a.txt"), "one\n");
    }

    #[test]
    fn checkout_commit_refuses_to_overwrite_uncommitted_changes() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let first = commit_file(&repo, "a.txt", "one\n", "first");
        commit_file(&repo, "a.txt", "two\n", "second");
        write_file(repo.workdir().unwrap(), "a.txt", "mine\n");
        let err = checkout_commit(&repo, &first).unwrap_err();
        assert!(matches!(err, CommitmentError::Refused(_)));
        assert!(!repo.head_detached().unwrap());
        assert_eq!(read(&repo, "a.txt"), "mine\n");
    }

    #[test]
    fn revert_adds_a_commit_that_reverses_it() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "one\n", "first");
        let second = commit_file(&repo, "a.txt", "two\n", "second");
        let new = revert_commit(&repo, &second).unwrap().unwrap();
        let c = repo.find_commit(Oid::from_str(&new).unwrap()).unwrap();
        assert_eq!(c.summary().unwrap(), "Revert \"second\"");
        assert_eq!(read(&repo, "a.txt"), "one\n");
    }

    #[test]
    fn copy_to_another_branch_without_switching() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "one\n", "first");
        let main = current_branch(&repo).unwrap().0.unwrap();
        create_branch(&repo, "release", None).unwrap();
        let fix = commit_file(&repo, "b.txt", "fix\n", "fix on main");
        let new = cherry_pick_onto(&repo, &fix, "release").unwrap().unwrap();
        // Still on main; release now has the copy.
        assert_eq!(current_branch(&repo).unwrap().0.unwrap(), main);
        let release = repo
            .find_branch("release", git2::BranchType::Local)
            .unwrap();
        assert_eq!(release.get().target().unwrap().to_string(), new);
        checkout_branch(&repo, "release").unwrap();
        assert_eq!(read(&repo, "b.txt"), "fix\n");
    }

    #[test]
    fn copy_to_another_branch_refuses_when_it_would_conflict() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "one\n", "first");
        create_branch(&repo, "release", None).unwrap();
        let change = commit_file(&repo, "a.txt", "main\n", "on main");
        checkout_branch(&repo, "release").unwrap();
        commit_file(&repo, "a.txt", "release\n", "on release");
        let main = repo
            .branches(Some(git2::BranchType::Local))
            .unwrap()
            .flatten()
            .map(|(b, _)| b.name().unwrap().unwrap().to_string())
            .find(|n| n != "release")
            .unwrap();
        checkout_branch(&repo, &main).unwrap();
        let err = cherry_pick_onto(&repo, &change, "release").unwrap_err();
        assert!(matches!(err, CommitmentError::Refused(_)));
    }
}
