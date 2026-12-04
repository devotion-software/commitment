//! Branch listing and lifecycle: create, checkout, delete, rename.

use std::collections::HashMap;

use git2::build::CheckoutBuilder;
use git2::{BranchType, Repository};

use super::dto::BranchInfo;
use crate::error::CommitmentError;

/// When each branch was last checked out (unix seconds), read from HEAD's
/// reflog ("checkout: moving from a to b"). Newest entry per branch wins.
pub fn last_checkouts(repo: &Repository) -> HashMap<String, i64> {
    let mut out = HashMap::new();
    let Ok(reflog) = repo.reflog("HEAD") else {
        return out;
    };
    // Entries run newest first.
    for entry in reflog.iter() {
        let Some(msg) = entry.message() else { continue };
        let Some(rest) = msg.strip_prefix("checkout: moving from ") else {
            continue;
        };
        let Some((_, to)) = rest.rsplit_once(" to ") else {
            continue;
        };
        out.entry(to.trim().to_string())
            .or_insert_with(|| entry.committer().when().seconds());
    }
    out
}

/// List local and remote-tracking branches.
pub fn list_branches(repo: &Repository) -> Result<Vec<BranchInfo>, CommitmentError> {
    let checkouts = last_checkouts(repo);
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
                last_checkout: if is_remote {
                    None
                } else {
                    checkouts.get(&name).copied()
                },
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
        last_checkout: None,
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
    fn branches_know_when_they_were_last_checked_out() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a", "x", "init");
        create_branch(&repo, "feature", None).unwrap();
        create_branch(&repo, "untouched", None).unwrap();
        checkout_branch(&repo, "feature").unwrap();

        let branches = list_branches(&repo).unwrap();
        let at = |n: &str| branches.iter().find(|b| b.name == n).unwrap().last_checkout;
        assert!(at("feature").is_some());
        assert_eq!(at("untouched"), None);
    }

    #[test]
    fn the_newest_checkout_of_a_branch_wins() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let oid = git2::Oid::from_str(&commit_file(&repo, "a", "x", "init")).unwrap();
        let mut reflog = repo.reflog("HEAD").unwrap();
        for (secs, msg) in [
            (100, "checkout: moving from main to a"),
            (200, "checkout: moving from a to b"),
            (300, "checkout: moving from b to a"),
            (400, "commit: not a checkout"),
        ] {
            let sig = git2::Signature::new("t", "t@t", &git2::Time::new(secs, 0)).unwrap();
            reflog.append(oid, &sig, Some(msg)).unwrap();
        }
        reflog.write().unwrap();

        let map = last_checkouts(&repo);
        assert_eq!(map.get("a"), Some(&300));
        assert_eq!(map.get("b"), Some(&200));
        assert_eq!(map.get("main"), None);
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
