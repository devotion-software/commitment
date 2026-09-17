//! Commit creation and amend.

use git2::{Repository, Signature};

use super::dto::CommitInfo;
use crate::error::CommitmentError;

/// Resolve the committer/author signature, falling back to a placeholder when
/// `user.name` / `user.email` are unset so a commit is still possible.
fn signature(repo: &Repository) -> Result<Signature<'static>, CommitmentError> {
    match repo.signature() {
        Ok(sig) => Ok(sig.to_owned()),
        Err(_) => Ok(Signature::now("Commitment", "commitment@localhost")?),
    }
}

/// Create a commit from the current index on top of HEAD (or as the root commit
/// on an unborn branch). Returns the new commit's info.
pub fn create_commit(repo: &Repository, message: &str) -> Result<CommitInfo, CommitmentError> {
    if message.trim().is_empty() {
        return Err(CommitmentError::InvalidPath(
            "commit message must not be empty".into(),
        ));
    }
    let sig = signature(repo)?;
    let mut index = repo.index()?;
    let tree_id = index.write_tree()?;
    let tree = repo.find_tree(tree_id)?;

    let parents: Vec<git2::Commit> = match repo.head() {
        Ok(head) => vec![head.peel_to_commit()?],
        Err(e) if e.code() == git2::ErrorCode::UnbornBranch => vec![],
        Err(e) => return Err(e.into()),
    };
    let parent_refs: Vec<&git2::Commit> = parents.iter().collect();

    let oid = repo.commit(Some("HEAD"), &sig, &sig, message, &tree, &parent_refs)?;
    let commit = repo.find_commit(oid)?;
    Ok(commit_info(&commit))
}

/// Amend HEAD with the current index tree and (optionally) a new message.
pub fn amend_commit(
    repo: &Repository,
    message: Option<&str>,
) -> Result<CommitInfo, CommitmentError> {
    let head = repo.head()?;
    let commit = head.peel_to_commit()?;
    let mut index = repo.index()?;
    let tree_id = index.write_tree()?;
    let tree = repo.find_tree(tree_id)?;

    let new_oid = commit.amend(Some("HEAD"), None, None, None, message, Some(&tree))?;
    let new_commit = repo.find_commit(new_oid)?;
    Ok(commit_info(&new_commit))
}

/// Build the serialisable `CommitInfo` from a `git2::Commit`.
pub fn commit_info(commit: &git2::Commit) -> CommitInfo {
    let author = commit.author();
    let summary = commit.summary().unwrap_or_default().to_string();
    let full = commit.message().unwrap_or_default();
    // Body = full message minus the summary line.
    let body = full
        .split_once('\n')
        .map(|(_, rest)| rest.trim_start_matches('\n').to_string())
        .unwrap_or_default();
    let oid = commit.id().to_string();
    CommitInfo {
        short_oid: oid.chars().take(7).collect(),
        oid,
        summary,
        body,
        author: author.name().unwrap_or_default().to_string(),
        author_email: author.email().unwrap_or_default().to_string(),
        timestamp: commit.time().seconds(),
        parents: commit.parent_ids().map(|p| p.to_string()).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::stage::stage_file;
    use crate::git::status::get_status;
    use crate::git::test_support::{init_repo, write_file};

    #[test]
    fn create_commit_on_unborn_branch_makes_root_commit() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        write_file(repo.workdir().unwrap(), "a.txt", "hi");
        stage_file(&repo, "a.txt").unwrap();

        let info = create_commit(&repo, "first commit").unwrap();
        assert_eq!(info.summary, "first commit");
        assert!(info.parents.is_empty());

        let status = get_status(&repo).unwrap();
        assert!(status.staged.is_empty());
        assert!(status.unstaged.is_empty());
    }

    #[test]
    fn create_commit_rejects_empty_message() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        write_file(repo.workdir().unwrap(), "a.txt", "hi");
        stage_file(&repo, "a.txt").unwrap();
        let err = create_commit(&repo, "   ").unwrap_err();
        assert!(matches!(err, CommitmentError::InvalidPath(_)));
    }

    #[test]
    fn second_commit_has_parent() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        write_file(repo.workdir().unwrap(), "a.txt", "one");
        stage_file(&repo, "a.txt").unwrap();
        let first = create_commit(&repo, "first").unwrap();

        write_file(repo.workdir().unwrap(), "b.txt", "two");
        stage_file(&repo, "b.txt").unwrap();
        let second = create_commit(&repo, "second").unwrap();

        assert_eq!(second.parents, vec![first.oid]);
    }

    #[test]
    fn amend_changes_message() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        write_file(repo.workdir().unwrap(), "a.txt", "one");
        stage_file(&repo, "a.txt").unwrap();
        create_commit(&repo, "typo mesage").unwrap();

        let amended = amend_commit(&repo, Some("fixed message")).unwrap();
        assert_eq!(amended.summary, "fixed message");
    }

    #[test]
    fn commit_info_splits_summary_and_body() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        write_file(repo.workdir().unwrap(), "a.txt", "one");
        stage_file(&repo, "a.txt").unwrap();
        let info = create_commit(&repo, "summary line\n\nbody paragraph here").unwrap();
        assert_eq!(info.summary, "summary line");
        assert_eq!(info.body, "body paragraph here");
    }
}
