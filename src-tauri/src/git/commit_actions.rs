//! The History view's commit actions (SPEC §4): look at a commit's code
//! (detached checkout), undo it (revert), and copy it to a branch
//! (cherry-pick, onto another branch without switching to it).

use git2::{build::CheckoutBuilder, Oid, Repository, ResetType, Signature};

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

/// Whether `oid` is on a remote: on the branch's upstream, or (with none) on
/// any remote-tracking branch.
fn is_pushed(repo: &Repository, oid: Oid) -> Result<bool, CommitmentError> {
    let head = repo.head()?;
    let upstream = head
        .shorthand()
        .and_then(|name| repo.find_branch(name, git2::BranchType::Local).ok())
        .and_then(|b| b.upstream().ok())
        .and_then(|u| u.get().target());
    let on = |r: Oid| r == oid || repo.graph_descendant_of(r, oid).unwrap_or(false);
    if let Some(u) = upstream {
        return Ok(on(u));
    }
    for r in repo.references_glob("refs/remotes/*")?.flatten() {
        if r.target().is_some_and(on) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Undo the branch's latest commit, if it hasn't been pushed, as if it had
/// never been made (`git reset --soft HEAD^`): the branch steps back to its
/// parent and the commit's changes are left staged, with anything you had
/// staged or changed since untouched. Returns the commit's message, to put
/// back in the commit box.
pub fn undo_last_commit(repo: &Repository, oid_str: &str) -> Result<String, CommitmentError> {
    let oid = Oid::from_str(oid_str)?;
    let head = repo.head()?;
    if !head.is_branch() {
        return Err(CommitmentError::Refused(
            "Undo works on a branch's latest commit; you're not on a branch.".into(),
        ));
    }
    let commit = head.peel_to_commit()?;
    if commit.id() != oid {
        return Err(CommitmentError::Refused(
            "Only the branch's latest commit can be undone. Use Revert commit for this one.".into(),
        ));
    }
    if commit.parent_count() == 0 {
        return Err(CommitmentError::Refused(
            "This is the repository's first commit, so there's nothing to go back to.".into(),
        ));
    }
    if commit.parent_count() > 1 {
        return Err(CommitmentError::Refused(
            "Undoing a merge commit isn't supported. Use Revert commit instead.".into(),
        ));
    }
    if is_pushed(repo, oid)? {
        return Err(CommitmentError::Refused(
            "It's already been pushed. Use Revert commit, which adds a commit that reverses it."
                .into(),
        ));
    }
    if repo.state() != git2::RepositoryState::Clean {
        return Err(CommitmentError::Refused(
            "Finish or abort the merge, rebase or cherry-pick in progress first.".into(),
        ));
    }
    let message = commit.message().unwrap_or_default().trim_end().to_string();
    let parent = commit.parent(0)?;
    repo.reset(parent.as_object(), ResetType::Soft, None)?;
    Ok(message)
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
    fn undo_steps_back_leaving_the_changes_staged() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let first = commit_file(&repo, "a.txt", "one\n", "first");
        let second = commit_file(&repo, "a.txt", "two\n", "second\n\nwhy");
        // Something else changed meanwhile stays as it is.
        write_file(repo.workdir().unwrap(), "b.txt", "new\n");
        let message = undo_last_commit(&repo, &second).unwrap();
        assert_eq!(message, "second\n\nwhy");
        assert_eq!(repo.head().unwrap().target().unwrap().to_string(), first);
        assert_eq!(read(&repo, "a.txt"), "two\n");
        assert_eq!(read(&repo, "b.txt"), "new\n");
        let statuses = repo.statuses(None).unwrap();
        let a = statuses.iter().find(|s| s.path() == Some("a.txt")).unwrap();
        assert!(a.status().contains(git2::Status::INDEX_MODIFIED));
    }

    #[test]
    fn undo_refuses_a_pushed_older_first_or_detached_commit() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let first = commit_file(&repo, "a.txt", "one\n", "first");
        // The first commit has nothing to go back to.
        assert!(matches!(
            undo_last_commit(&repo, &first),
            Err(CommitmentError::Refused(_))
        ));
        let second = commit_file(&repo, "a.txt", "two\n", "second");
        let third = commit_file(&repo, "a.txt", "three\n", "third");
        // Not the latest.
        assert!(matches!(
            undo_last_commit(&repo, &second),
            Err(CommitmentError::Refused(_))
        ));
        // Already on a remote.
        let oid = Oid::from_str(&third).unwrap();
        repo.reference("refs/remotes/origin/main", oid, true, "test")
            .unwrap();
        let err = undo_last_commit(&repo, &third).unwrap_err();
        assert!(matches!(err, CommitmentError::Refused(ref m) if m.contains("pushed")));
        assert_eq!(repo.head().unwrap().target().unwrap(), oid);
        // A remote branch that's behind doesn't count as pushed.
        repo.reference(
            "refs/remotes/origin/main",
            Oid::from_str(&second).unwrap(),
            true,
            "t",
        )
        .unwrap();
        assert!(undo_last_commit(&repo, &third).is_ok());
        // Detached: not on a branch. (The undone changes are dropped first, or
        // the checkout would rightly refuse to overwrite them.)
        let head = repo.head().unwrap().peel_to_commit().unwrap();
        repo.reset(head.as_object(), ResetType::Hard, None).unwrap();
        checkout_commit(&repo, &first).unwrap();
        assert!(matches!(
            undo_last_commit(&repo, &first),
            Err(CommitmentError::Refused(_))
        ));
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
