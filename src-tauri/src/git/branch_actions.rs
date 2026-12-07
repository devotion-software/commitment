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
}
