//! The Branches view's actions (SPEC §5) that the branch module doesn't
//! cover: switching to a teammate's remote branch (via a local copy), and
//! merging a branch into the current one.

use git2::{build::CheckoutBuilder, BranchType, Repository};

use super::branch::checkout_branch;
use super::remote::PullOutcome;
use crate::error::CommitmentError;

/// Switch to a remote branch (`origin/feature`): create a local branch of the
/// same name tracking it, then check it out. Returns the local branch name.
pub fn checkout_remote_branch(
    repo: &Repository,
    remote_branch: &str,
) -> Result<String, CommitmentError> {
    let remote = repo.find_branch(remote_branch, BranchType::Remote)?;
    let local = remote_branch
        .split_once('/')
        .map(|(_, b)| b.to_string())
        .ok_or_else(|| CommitmentError::InvalidPath(remote_branch.into()))?;
    if repo.find_branch(&local, BranchType::Local).is_ok() {
        return Err(CommitmentError::Refused(format!(
            "There's already a local branch called {local}. Switch to that instead."
        )));
    }
    let commit = remote.get().peel_to_commit()?;
    let mut branch = repo.branch(&local, &commit, false)?;
    branch.set_upstream(Some(remote_branch))?;
    if let Err(e) = checkout_branch(repo, &local) {
        // Don't leave a half-made copy behind if the switch itself failed
        // (e.g. it would overwrite uncommitted changes).
        let _ = repo
            .find_branch(&local, BranchType::Local)
            .map(|mut b| b.delete());
        return Err(e);
    }
    Ok(local)
}

/// Merge `branch` (a local branch, or a remote one like `origin/x`) into the
/// current branch: fast-forward when possible, else a merge commit. Conflicts
/// are left in the working tree for the conflict view. Never overwrites
/// uncommitted changes.
pub fn merge_into_head(repo: &Repository, branch: &str) -> Result<PullOutcome, CommitmentError> {
    let head = repo.head()?;
    if !head.is_branch() {
        return Err(CommitmentError::DetachedHead);
    }
    let head_name = head.shorthand().unwrap_or("HEAD").to_string();
    let target = repo
        .find_branch(branch, BranchType::Local)
        .or_else(|_| repo.find_branch(branch, BranchType::Remote))?;
    let oid = target
        .get()
        .target()
        .ok_or_else(|| CommitmentError::InvalidPath(branch.into()))?;
    let theirs = repo.find_annotated_commit(oid)?;
    let (analysis, _) = repo.merge_analysis(&[&theirs])?;

    if analysis.is_up_to_date() {
        return Ok(PullOutcome::UpToDate);
    }
    if analysis.is_fast_forward() {
        let commit = repo.find_commit(oid)?;
        let mut opts = CheckoutBuilder::new();
        opts.safe();
        repo.checkout_tree(commit.as_object(), Some(&mut opts))
            .map_err(refuse_on_conflict)?;
        head.resolve()?
            .set_target(oid, &format!("merge {branch}: fast-forward"))?;
        return Ok(PullOutcome::FastForwarded);
    }

    super::conflict::refuse_if_staged(repo, "merging")?;
    let mut opts = CheckoutBuilder::new();
    opts.safe();
    repo.merge(&[&theirs], None, Some(&mut opts))
        .map_err(refuse_on_conflict)?;
    let mut index = repo.index()?;
    if index.has_conflicts() {
        return Ok(PullOutcome::Conflicts);
    }
    let tree = repo.find_tree(index.write_tree()?)?;
    let sig = match repo.signature() {
        Ok(s) => s.to_owned(),
        Err(_) => git2::Signature::now("Commitment", "commitment@localhost")?,
    };
    let ours = repo.head()?.peel_to_commit()?;
    let their_commit = repo.find_commit(oid)?;
    repo.commit(
        Some("HEAD"),
        &sig,
        &sig,
        &format!("Merge branch '{branch}' into {head_name}"),
        &tree,
        &[&ours, &their_commit],
    )?;
    repo.cleanup_state()?;
    Ok(PullOutcome::Merged)
}

pub(crate) fn refuse_on_conflict(e: git2::Error) -> CommitmentError {
    if e.code() == git2::ErrorCode::Conflict {
        CommitmentError::Refused(
            "Your uncommitted changes would be overwritten. Commit or stash them first.".into(),
        )
    } else {
        e.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::branch::create_branch;
    use crate::git::status::current_branch;
    use crate::git::test_support::{commit_file, init_repo};
    use git2::Oid;

    #[test]
    fn checkout_remote_branch_makes_a_tracking_copy() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let first = commit_file(&repo, "a.txt", "one\n", "first");
        repo.remote("origin", "https://example.com/r.git").unwrap();
        repo.reference(
            "refs/remotes/origin/gift-cards",
            Oid::from_str(&first).unwrap(),
            true,
            "test",
        )
        .unwrap();
        let local = checkout_remote_branch(&repo, "origin/gift-cards").unwrap();
        assert_eq!(local, "gift-cards");
        assert_eq!(current_branch(&repo).unwrap().0.unwrap(), "gift-cards");
        let b = repo.find_branch("gift-cards", BranchType::Local).unwrap();
        assert_eq!(
            b.upstream().unwrap().name().unwrap().unwrap(),
            "origin/gift-cards"
        );
    }

    #[test]
    fn merge_fast_forwards_then_merges() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "one\n", "first");
        let main = current_branch(&repo).unwrap().0.unwrap();
        create_branch(&repo, "topic", None).unwrap();
        // topic moves ahead (on its own ref) while main stays put.
        checkout_branch(&repo, "topic").unwrap();
        commit_file(&repo, "t.txt", "x\n", "on topic");
        checkout_branch(&repo, &main).unwrap();
        assert!(matches!(
            merge_into_head(&repo, "topic").unwrap(),
            PullOutcome::FastForwarded
        ));
        assert!(repo.workdir().unwrap().join("t.txt").exists());

        // Diverge: a real merge commit.
        checkout_branch(&repo, "topic").unwrap();
        commit_file(&repo, "u.txt", "y\n", "more topic");
        checkout_branch(&repo, &main).unwrap();
        commit_file(&repo, "m.txt", "z\n", "on main");
        assert!(matches!(
            merge_into_head(&repo, "topic").unwrap(),
            PullOutcome::Merged
        ));
        let head = repo.head().unwrap().peel_to_commit().unwrap();
        assert_eq!(head.parent_count(), 2);
        assert_eq!(
            head.summary().unwrap(),
            format!("Merge branch 'topic' into {main}")
        );
    }

    /// A repo with a.txt committed, an `origin` remote, and a remote-tracking
    /// `origin/<name>` at a second commit (a.txt changed) that main lacks.
    fn repo_with_remote_branch(name: &str) -> (tempfile::TempDir, Repository, String) {
        let (tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let first = commit_file(&repo, "a.txt", "one\n", "first");
        let second = commit_file(&repo, "a.txt", "two\n", "second");
        // Move main back to the first commit; only origin/<name> has the second.
        let main = current_branch(&repo).unwrap().0.unwrap();
        let first_oid = Oid::from_str(&first).unwrap();
        repo.reference(
            &format!("refs/remotes/origin/{name}"),
            Oid::from_str(&second).unwrap(),
            true,
            "test",
        )
        .unwrap();
        repo.reference(&format!("refs/heads/{main}"), first_oid, true, "test")
            .unwrap();
        repo.checkout_head(Some(CheckoutBuilder::new().force()))
            .unwrap();
        repo.remote("origin", "https://example.com/r.git").unwrap();
        (tmp, repo, second)
    }

    fn read(repo: &Repository, rel: &str) -> String {
        std::fs::read_to_string(repo.workdir().unwrap().join(rel)).unwrap()
    }

    #[test]
    fn checkout_remote_branch_unknown_remote_branch_is_an_error() {
        let (_tmp, repo, _) = repo_with_remote_branch("x");
        assert!(checkout_remote_branch(&repo, "origin/missing").is_err());
        assert!(repo.find_branch("missing", BranchType::Local).is_err());
    }

    #[test]
    fn checkout_remote_branch_refuses_when_a_local_branch_has_its_name() {
        let (_tmp, repo, _) = repo_with_remote_branch("x");
        create_branch(&repo, "x", None).unwrap();
        let before = current_branch(&repo).unwrap().0;

        let err = checkout_remote_branch(&repo, "origin/x").unwrap_err();
        assert!(matches!(err, CommitmentError::Refused(_)));
        assert!(err.to_string().contains("already a local branch called x"));
        assert_eq!(current_branch(&repo).unwrap().0, before);
    }

    #[test]
    fn checkout_remote_branch_keeps_nested_names_after_the_remote() {
        let (_tmp, repo, second) = repo_with_remote_branch("team/feature");
        let local = checkout_remote_branch(&repo, "origin/team/feature").unwrap();
        assert_eq!(local, "team/feature");
        assert_eq!(repo.head().unwrap().target().unwrap().to_string(), second);
        assert_eq!(read(&repo, "a.txt"), "two\n");
    }

    #[test]
    fn checkout_remote_branch_that_would_overwrite_changes_leaves_no_local_copy() {
        let (_tmp, repo, _) = repo_with_remote_branch("x");
        let before = current_branch(&repo).unwrap().0;
        std::fs::write(repo.workdir().unwrap().join("a.txt"), "my edit\n").unwrap();

        assert!(checkout_remote_branch(&repo, "origin/x").is_err());
        // The half-made local branch was cleaned up; nothing else moved.
        assert!(repo.find_branch("x", BranchType::Local).is_err());
        assert_eq!(current_branch(&repo).unwrap().0, before);
        assert_eq!(read(&repo, "a.txt"), "my edit\n");
    }

    #[test]
    fn merge_of_an_ancestor_is_up_to_date() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "one\n", "first");
        create_branch(&repo, "old", None).unwrap();
        commit_file(&repo, "a.txt", "two\n", "second");
        let head = repo.head().unwrap().target().unwrap();

        assert_eq!(
            merge_into_head(&repo, "old").unwrap(),
            PullOutcome::UpToDate
        );
        assert_eq!(repo.head().unwrap().target().unwrap(), head);
    }

    #[test]
    fn merge_refuses_a_detached_head_and_unknown_branches() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "one\n", "first");
        assert!(merge_into_head(&repo, "nope").is_err());

        create_branch(&repo, "topic", None).unwrap();
        let tip = repo.head().unwrap().target().unwrap();
        repo.set_head_detached(tip).unwrap();
        assert!(matches!(
            merge_into_head(&repo, "topic").unwrap_err(),
            CommitmentError::DetachedHead
        ));
    }

    #[test]
    fn merge_fast_forwards_to_a_remote_tracking_branch() {
        let (_tmp, repo, second) = repo_with_remote_branch("x");
        assert_eq!(
            merge_into_head(&repo, "origin/x").unwrap(),
            PullOutcome::FastForwarded
        );
        assert_eq!(repo.head().unwrap().target().unwrap().to_string(), second);
        assert!(!repo.head_detached().unwrap());
        assert_eq!(read(&repo, "a.txt"), "two\n");
    }

    #[test]
    fn fast_forward_merge_refuses_to_overwrite_an_edited_file() {
        let (_tmp, repo, _) = repo_with_remote_branch("x");
        let before = repo.head().unwrap().target().unwrap();
        std::fs::write(repo.workdir().unwrap().join("a.txt"), "my edit\n").unwrap();

        let err = merge_into_head(&repo, "origin/x").unwrap_err();
        assert!(matches!(err, CommitmentError::Refused(_)), "{err}");
        assert_eq!(repo.head().unwrap().target().unwrap(), before);
        assert_eq!(read(&repo, "a.txt"), "my edit\n");
    }

    #[test]
    fn conflicting_merge_is_left_in_the_working_tree() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "base\n", "first");
        let main = current_branch(&repo).unwrap().0.unwrap();
        create_branch(&repo, "topic", None).unwrap();
        checkout_branch(&repo, "topic").unwrap();
        commit_file(&repo, "a.txt", "theirs\n", "topic edit");
        checkout_branch(&repo, &main).unwrap();
        let ours = commit_file(&repo, "a.txt", "ours\n", "main edit");

        assert_eq!(
            merge_into_head(&repo, "topic").unwrap(),
            PullOutcome::Conflicts
        );
        // No commit was made; the merge is in progress with conflict markers.
        assert_eq!(repo.head().unwrap().target().unwrap().to_string(), ours);
        assert!(repo.index().unwrap().has_conflicts());
        assert_eq!(repo.state(), git2::RepositoryState::Merge);
        let text = read(&repo, "a.txt");
        assert!(text.contains("<<<<<<<") && text.contains("ours") && text.contains("theirs"));
    }

    #[test]
    fn refuse_on_conflict_only_rewords_checkout_conflicts() {
        let conflict = git2::Error::new(
            git2::ErrorCode::Conflict,
            git2::ErrorClass::Checkout,
            "1 conflict prevents checkout",
        );
        assert!(matches!(
            refuse_on_conflict(conflict),
            CommitmentError::Refused(_)
        ));
        let other = git2::Error::new(
            git2::ErrorCode::NotFound,
            git2::ErrorClass::Reference,
            "missing",
        );
        assert!(matches!(refuse_on_conflict(other), CommitmentError::Git(_)));
    }
}
