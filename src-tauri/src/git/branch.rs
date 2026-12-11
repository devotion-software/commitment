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

/// Reads of the branch names [`branches`] makes at most.
const BRANCH_READS: usize = 4;

/// Every branch of `kind`, safe against git repacking refs meanwhile.
///
/// libgit2 lists the loose ref files and snapshots `packed-refs` when a
/// listing starts; a ref that `git gc` / `git pack-refs` (often run on its
/// own after a fetch) packs after that is gone from both by the time the
/// listing reaches it, and is skipped without an error. So a listing could
/// silently miss `main` or any other branch. Here the names are read until
/// two reads agree, everything any read saw is kept, and each branch is then
/// looked up by name (which does find a just-packed ref); one deleted for
/// real meanwhile just isn't found.
pub(crate) fn branches(
    repo: &Repository,
    kind: BranchType,
) -> Result<Vec<git2::Branch<'_>>, CommitmentError> {
    let read = || -> Result<Vec<String>, CommitmentError> {
        let mut names = Vec::new();
        for item in repo.branches(Some(kind))? {
            let (branch, _) = item?;
            if let Ok(Some(name)) = branch.name() {
                names.push(name.to_string());
            }
        }
        names.sort();
        Ok(names)
    };
    let mut seen = read()?;
    for _ in 1..BRANCH_READS {
        let again = read()?;
        let same = again == seen;
        seen.extend(again);
        seen.sort();
        seen.dedup();
        if same {
            break;
        }
    }
    Ok(seen
        .iter()
        .filter_map(|name| repo.find_branch(name, kind).ok())
        .collect())
}

/// List local and remote-tracking branches.
pub fn list_branches(repo: &Repository) -> Result<Vec<BranchInfo>, CommitmentError> {
    let checkouts = last_checkouts(repo);
    let mut out = Vec::new();
    for kind in [BranchType::Local, BranchType::Remote] {
        for branch in branches(repo, kind)? {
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
    if super::rebase::paused(repo).is_some() {
        return Err(CommitmentError::Refused(
            "A rebase is paused on conflicts. Continue or abort it first.".into(),
        ));
    }
    // A merge, cherry-pick or revert under way would carry over onto the
    // other branch (MERGE_HEAD and all).
    if super::rebase::operation_in_progress(repo) {
        return Err(CommitmentError::Refused(format!(
            "A {} is under way. Finish or abort it before switching branch.",
            operation_word(repo.state())
        )));
    }
    let branch = repo.find_branch(name, BranchType::Local)?;
    // Checked out in another worktree: git won't move HEAD there, and doing
    // the files first would leave them at the other branch's commit.
    if let Some(dir) = checked_out_elsewhere(repo, name) {
        return Err(CommitmentError::Refused(format!(
            "{name} is checked out in another worktree ({dir}). Open it there, or switch that worktree to another branch first."
        )));
    }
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

/// Where `branch` is checked out, when that's another worktree than `repo`'s.
pub(crate) fn checked_out_elsewhere(repo: &Repository, branch: &str) -> Option<String> {
    let here = repo.workdir().and_then(|d| std::fs::canonicalize(d).ok());
    let dir = super::branch_stats::checkout_paths(repo).remove(branch)?;
    let there = std::fs::canonicalize(&dir).ok();
    (there.is_none() || there != here).then_some(dir)
}

/// A plain word for an operation under way.
pub(crate) fn operation_word(state: git2::RepositoryState) -> &'static str {
    use git2::RepositoryState as S;
    match state {
        S::Merge => "merge",
        S::Revert | S::RevertSequence => "revert",
        S::CherryPick | S::CherryPickSequence => "copy to branch (cherry-pick)",
        S::Bisect => "bisect",
        S::Rebase | S::RebaseInteractive | S::RebaseMerge => "rebase",
        S::ApplyMailbox | S::ApplyMailboxOrRebase => "patch apply",
        S::Clean => "rebase",
    }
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
    fn switching_refuses_a_merge_under_way_and_another_worktrees_branch() {
        let (tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "a\n", "init");
        create_branch(&repo, "side", None).unwrap();
        create_branch(&repo, "wt-branch", None).unwrap();

        // Checked out in a linked worktree.
        let wt_dir = tmp.path().join("linked");
        let wt_ref = repo.find_reference("refs/heads/wt-branch").unwrap();
        let mut opts = git2::WorktreeAddOptions::new();
        opts.reference(Some(&wt_ref));
        repo.worktree("linked", &wt_dir, Some(&opts)).unwrap();
        let err = checkout_branch(&repo, "wt-branch").unwrap_err().to_string();
        assert!(err.contains("another worktree"), "{err}");
        assert_ne!(current(&repo), "wt-branch");

        // A merge under way.
        let head = repo.head().unwrap().target().unwrap();
        std::fs::write(repo.path().join("MERGE_HEAD"), format!("{head}\n")).unwrap();
        let err = checkout_branch(&repo, "side").unwrap_err().to_string();
        assert!(err.contains("merge is under way"), "{err}");
        std::fs::remove_file(repo.path().join("MERGE_HEAD")).unwrap();
        checkout_branch(&repo, "side").unwrap();
    }

    fn current(repo: &Repository) -> String {
        repo.head().unwrap().shorthand().unwrap().to_string()
    }

    /// What `git pack-refs --all` does: every branch into `packed-refs`, then
    /// the loose files removed.
    fn pack_refs(repo: &Repository) {
        let mut packed = String::from("# pack-refs with: peeled fully-peeled sorted \n");
        let mut loose = Vec::new();
        for item in repo.branches(Some(BranchType::Local)).unwrap() {
            let (b, _) = item.unwrap();
            let r = b.get();
            packed.push_str(&format!("{} {}\n", r.target().unwrap(), r.name().unwrap()));
            loose.push(repo.path().join(r.name().unwrap()));
        }
        std::fs::write(repo.path().join("packed-refs"), packed).unwrap();
        for f in loose {
            let _ = std::fs::remove_file(f);
        }
    }

    fn local_names(repo: &Repository) -> Vec<String> {
        let mut names: Vec<String> = branches(repo, BranchType::Local)
            .unwrap()
            .iter()
            .map(|b| b.name().unwrap().unwrap().to_string())
            .collect();
        names.sort();
        names
    }

    /// Why [`branches`] exists: libgit2's listing drops branches packed while
    /// it runs. If this ever fails, libgit2 fixed it.
    #[test]
    fn libgit2_listing_skips_refs_packed_meanwhile() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "one\n", "first");
        for name in ["b1", "b2", "b3"] {
            create_branch(&repo, name, None).unwrap();
        }
        let name = |i: Result<(git2::Branch, BranchType), git2::Error>| {
            i.unwrap().0.name().unwrap().unwrap().to_string()
        };
        let mut iter = repo.branches(Some(BranchType::Local)).unwrap();
        let mut seen = vec![name(iter.next().unwrap())];
        pack_refs(&Repository::open(&path).unwrap());
        seen.extend(iter.map(name));
        assert!(seen.len() < 4, "saw {seen:?}");
    }

    #[test]
    fn branches_finds_loose_and_packed_refs() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "one\n", "first");
        create_branch(&repo, "packed", None).unwrap();
        pack_refs(&repo);
        create_branch(&repo, "loose", None).unwrap();
        let main = current_branch(&repo).unwrap().0.unwrap();
        let mut want = vec!["loose".to_string(), "packed".to_string(), main];
        want.sort();
        assert_eq!(local_names(&repo), want);
        assert_eq!(list_branches(&repo).unwrap().len(), 3);
    }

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
