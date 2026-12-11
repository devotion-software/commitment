//! Cherry-pick a commit onto the current HEAD.

use git2::{Oid, Repository};

use crate::error::CommitmentError;

/// Cherry-pick `oid` onto HEAD. Returns the new commit oid on success, or
/// `None` when the cherry-pick produced conflicts (left in the working tree for
/// the M5 conflict resolver, with CHERRY_PICK_HEAD set).
pub fn cherry_pick(repo: &Repository, oid_str: &str) -> Result<Option<String>, CommitmentError> {
    let oid = Oid::from_str(oid_str)?;
    let commit = repo.find_commit(oid)?;
    super::conflict::refuse_if_staged(repo, "cherry-picking")?;

    repo.cherrypick(&commit, None)?;

    let mut index = repo.index()?;
    if index.has_conflicts() {
        // Leave the conflicted state in place for resolution (M5).
        return Ok(None);
    }

    let tree_id = index.write_tree()?;
    let tree = repo.find_tree(tree_id)?;
    let head = repo.head()?.peel_to_commit()?;

    // If the pick is a no-op (its changes are already present), the resulting
    // tree equals HEAD's. Don't create an empty commit — match `git cherry-pick`
    // which refuses "nothing to commit". Clean up the in-progress state and
    // report no new commit.
    if tree_id == head.tree_id() {
        repo.cleanup_state()?;
        return Ok(None);
    }

    let committer = match repo.signature() {
        Ok(s) => s.to_owned(),
        Err(_) => git2::Signature::now("Commitment", "commitment@localhost")?,
    };
    let message = commit.message().unwrap_or("cherry-pick");

    let new_oid = repo.commit(
        Some("HEAD"),
        &commit.author(),
        &committer,
        message,
        &tree,
        &[&head],
    )?;
    repo.cleanup_state()?;
    Ok(Some(new_oid.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::branch::{checkout_branch, create_branch};
    use crate::git::test_support::{commit_file, init_repo};

    #[test]
    fn cherry_pick_noop_does_not_create_empty_commit() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "base.txt", "base\n", "base");
        // A commit that adds feature.txt.
        let add = commit_file(&repo, "feature.txt", "hello\n", "add feature");
        let head_before = repo.head().unwrap().target().unwrap();

        // Cherry-picking that same commit onto a tip that already contains it is
        // a no-op — must NOT create an empty commit.
        let result = cherry_pick(&repo, &add).unwrap();
        assert!(result.is_none(), "no-op cherry-pick returns None");
        assert_eq!(
            repo.head().unwrap().target().unwrap(),
            head_before,
            "HEAD unchanged — no empty commit created"
        );
    }

    #[test]
    fn cherry_pick_brings_a_commit_onto_head() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "base.txt", "base\n", "base");

        // Create a feature branch with a commit that adds feature.txt.
        create_branch(&repo, "feature", None).unwrap();
        checkout_branch(&repo, "feature").unwrap();
        let pick_oid = commit_file(&repo, "feature.txt", "hello\n", "add feature");

        // Back to the original branch (recreate via a temp branch on base).
        checkout_branch(&repo, "feature").unwrap();
        // Make a separate branch at base to cherry-pick onto.
        let base_commit = repo
            .revparse_single("HEAD~1")
            .unwrap()
            .peel_to_commit()
            .unwrap();
        repo.branch("target", &base_commit, true).unwrap();
        checkout_branch(&repo, "target").unwrap();
        assert!(!repo.workdir().unwrap().join("feature.txt").exists());

        let new = cherry_pick(&repo, &pick_oid).unwrap();
        assert!(new.is_some());
        assert!(repo.workdir().unwrap().join("feature.txt").exists());
    }

    #[test]
    fn cherry_pick_with_conflict_returns_none() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "f.txt", "base\n", "base");

        // Feature branch changes f.txt one way.
        create_branch(&repo, "feature", None).unwrap();
        checkout_branch(&repo, "feature").unwrap();
        let pick = commit_file(&repo, "f.txt", "feature-change\n", "feature edit");

        // Target branch from base changes f.txt a conflicting way.
        let base_commit = repo
            .revparse_single("HEAD~1")
            .unwrap()
            .peel_to_commit()
            .unwrap();
        repo.branch("target", &base_commit, true).unwrap();
        checkout_branch(&repo, "target").unwrap();
        commit_file(&repo, "f.txt", "target-change\n", "target edit");

        let result = cherry_pick(&repo, &pick).unwrap();
        assert!(result.is_none(), "expected a conflict → None");
        assert!(repo.index().unwrap().has_conflicts());
    }
}
