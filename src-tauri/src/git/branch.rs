//! Branch listing and lifecycle: create, checkout, delete, rename.

use git2::build::CheckoutBuilder;
use git2::{BranchType, Repository};

use super::dto::BranchInfo;
use crate::error::CommitmentError;

/// List local and remote-tracking branches.
pub fn list_branches(repo: &Repository) -> Result<Vec<BranchInfo>, CommitmentError> {
    let mut out = Vec::new();
    for kind in [BranchType::Local, BranchType::Remote] {
        for item in repo.branches(Some(kind))? {
            let (branch, _) = item?;
            let is_remote = kind == BranchType::Remote;
            let name = branch.name()?.unwrap_or_default().to_string();
            if name.is_empty() {
                continue;
            }
            let shorthand = branch.get().shorthand().unwrap_or(&name).to_string();
            let upstream = if is_remote {
                None
            } else {
                branch
                    .upstream()
                    .ok()
                    .and_then(|u| u.name().ok().flatten().map(str::to_string))
            };
            out.push(BranchInfo {
                name: name.clone(),
                shorthand,
                is_head: branch.is_head(),
                is_remote,
                upstream,
                target_oid: branch.get().target().map(|o| o.to_string()),
            });
        }
    }
    out.sort_by(|a, b| {
        a.is_remote
            .cmp(&b.is_remote)
            .then_with(|| a.shorthand.cmp(&b.shorthand))
    });
    Ok(out)
}

/// Create a new local branch. `start_point` is a revspec (branch name, oid, or
/// ref); when `None` the branch is created at HEAD.
pub fn create_branch(
    repo: &Repository,
    name: &str,
    start_point: Option<&str>,
) -> Result<BranchInfo, CommitmentError> {
    let target = match start_point {
        Some(rev) => repo.revparse_single(rev)?.peel_to_commit()?,
        None => repo.head()?.peel_to_commit()?,
    };
    let branch = repo.branch(name, &target, false)?;
    Ok(BranchInfo {
        name: branch.name()?.unwrap_or(name).to_string(),
        shorthand: branch.get().shorthand().unwrap_or(name).to_string(),
        is_head: branch.is_head(),
        is_remote: false,
        upstream: None,
        target_oid: branch.get().target().map(|o| o.to_string()),
    })
}

/// Check out a local branch: update the working tree then point HEAD at it.
pub fn checkout_branch(repo: &Repository, name: &str) -> Result<(), CommitmentError> {
    let branch = repo.find_branch(name, BranchType::Local)?;
    let reference = branch.get();
    let ref_name = reference
        .name()
        .ok_or_else(|| CommitmentError::InvalidPath(name.into()))?
        .to_string();
    let tree = reference.peel_to_tree()?;

    let mut checkout = CheckoutBuilder::new();
    // Safe checkout: refuse to overwrite conflicting local modifications.
    checkout.safe();
    repo.checkout_tree(tree.as_object(), Some(&mut checkout))?;
    repo.set_head(&ref_name)?;
    Ok(())
}

/// Delete a local branch. Errors if it is the current HEAD.
pub fn delete_branch(repo: &Repository, name: &str) -> Result<(), CommitmentError> {
    let mut branch = repo.find_branch(name, BranchType::Local)?;
    if branch.is_head() {
        return Err(CommitmentError::InvalidPath(format!(
            "cannot delete the checked-out branch {name}"
        )));
    }
    branch.delete()?;
    Ok(())
}

/// Rename a local branch. `force` overwrites an existing branch of the new name.
pub fn rename_branch(
    repo: &Repository,
    old: &str,
    new: &str,
    force: bool,
) -> Result<(), CommitmentError> {
    let mut branch = repo.find_branch(old, BranchType::Local)?;
    branch.rename(new, force)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::status::current_branch;
    use crate::git::test_support::{commit_file, init_repo};

    #[test]
    fn list_includes_the_default_branch() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a", "x", "init");
        let branches = list_branches(&repo).unwrap();
        assert_eq!(branches.len(), 1);
        assert!(branches[0].is_head);
        assert!(!branches[0].is_remote);
    }

    #[test]
    fn create_and_checkout_branch() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a", "x", "init");

        create_branch(&repo, "feature", None).unwrap();
        let branches = list_branches(&repo).unwrap();
        assert_eq!(branches.len(), 2);

        checkout_branch(&repo, "feature").unwrap();
        let (branch, _) = current_branch(&repo).unwrap();
        assert_eq!(branch.as_deref(), Some("feature"));
    }

    #[test]
    fn cannot_delete_current_branch() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a", "x", "init");
        let head = current_branch(&repo).unwrap().0.unwrap();
        let err = delete_branch(&repo, &head).unwrap_err();
        assert!(matches!(err, CommitmentError::InvalidPath(_)));
    }

    #[test]
    fn delete_non_current_branch() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a", "x", "init");
        create_branch(&repo, "temp", None).unwrap();
        delete_branch(&repo, "temp").unwrap();
        assert_eq!(list_branches(&repo).unwrap().len(), 1);
    }

    #[test]
    fn rename_branch_changes_name() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a", "x", "init");
        create_branch(&repo, "old-name", None).unwrap();
        rename_branch(&repo, "old-name", "new-name", false).unwrap();
        let names: Vec<String> = list_branches(&repo)
            .unwrap()
            .into_iter()
            .map(|b| b.shorthand)
            .collect();
        assert!(names.contains(&"new-name".to_string()));
        assert!(!names.contains(&"old-name".to_string()));
    }
}
