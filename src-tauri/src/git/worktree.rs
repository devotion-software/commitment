//! Worktree management: list (the main checkout and linked ones), add from an
//! existing or new branch, lock / unlock, and remove (or forget a missing one).

use std::path::{Path, PathBuf};

use git2::{BranchType, Repository, StatusOptions, WorktreeAddOptions, WorktreePruneOptions};

use super::dto::WorktreeInfo;
use crate::error::CommitmentError;

/// A path in a stable form for comparing (resolving symlinks such as macOS's
/// /var → /private/var), without a trailing slash.
fn canon(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

/// The main checkout's folder (None for a bare repository). A linked
/// worktree's git folder is `<main>/.git/worktrees/<name>/`.
fn main_workdir(repo: &Repository) -> Option<PathBuf> {
    if repo.is_worktree() {
        let gitdir: PathBuf = repo.path().components().collect();
        return gitdir.ancestors().nth(3).map(Path::to_path_buf);
    }
    repo.workdir().map(|p| p.components().collect())
}

/// Branch, head and uncommitted-file count of the checkout at `path`.
fn checkout_state(path: &Path) -> (Option<String>, Option<String>, Option<usize>) {
    let Ok(wt) = Repository::open(path) else {
        return (None, None, None);
    };
    let (branch, head) = match wt.head() {
        Ok(h) => (
            h.is_branch()
                .then(|| h.shorthand().map(str::to_string))
                .flatten(),
            h.target().map(|o| o.to_string()[..7].to_string()),
        ),
        Err(_) => (None, None),
    };
    let mut opts = StatusOptions::new();
    opts.include_untracked(true).recurse_untracked_dirs(false);
    let changes = wt.statuses(Some(&mut opts)).ok().map(|s| s.len());
    (branch, head, changes)
}

/// The main checkout plus every linked worktree, main first, then by name.
pub fn list_worktrees(repo: &Repository) -> Result<Vec<WorktreeInfo>, CommitmentError> {
    let here = repo.workdir().map(canon);
    let mut out = Vec::new();
    let names = repo.worktrees()?;
    if names.is_empty() {
        // No linked worktrees: nothing to show (the main checkout alone isn't
        // worth a list).
        return Ok(out);
    }
    if let Some(main) = main_workdir(repo) {
        let (branch, head, changes) = checkout_state(&main);
        out.push(WorktreeInfo {
            name: main
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            path: main.to_string_lossy().into_owned(),
            locked: false,
            lock_reason: None,
            main: true,
            current: here.as_deref() == Some(canon(&main).as_path()),
            missing: false,
            branch,
            head,
            changes,
        });
    }
    let mut linked = Vec::new();
    for name in names.iter().flatten() {
        let wt = repo.find_worktree(name)?;
        let (locked, lock_reason) = match wt.is_locked()? {
            git2::WorktreeLockStatus::Locked(reason) => (true, reason.filter(|r| !r.is_empty())),
            git2::WorktreeLockStatus::Unlocked => (false, None),
        };
        let path = wt.path().to_path_buf();
        let missing = !path.exists();
        let (branch, head, changes) = if missing {
            (None, None, None)
        } else {
            checkout_state(&path)
        };
        linked.push(WorktreeInfo {
            name: name.to_string(),
            path: path.to_string_lossy().into_owned(),
            locked,
            lock_reason,
            main: false,
            current: here.as_deref() == Some(canon(&path).as_path()),
            missing,
            branch,
            head,
            changes,
        });
    }
    linked.sort_by(|a, b| a.name.cmp(&b.name));
    out.extend(linked);
    Ok(out)
}

/// A worktree name for `branch`: its last part, made unique among the
/// existing worktrees (`feature/login` → `login`, then `login-2`, …).
fn name_for(repo: &Repository, branch: &str) -> Result<String, CommitmentError> {
    let base: String = branch
        .rsplit('/')
        .next()
        .unwrap_or(branch)
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let base = if base.is_empty() {
        "worktree".to_string()
    } else {
        base
    };
    let taken: Vec<String> = repo
        .worktrees()?
        .iter()
        .flatten()
        .map(str::to_string)
        .collect();
    let mut name = base.clone();
    let mut n = 2;
    while taken.contains(&name) {
        name = format!("{base}-{n}");
        n += 1;
    }
    Ok(name)
}

/// Add a worktree at `path` with `branch` checked out. With `create`, the
/// branch is made first from `base` (a branch, remote branch or commit;
/// HEAD when None). git refuses a branch that's already checked out
/// somewhere, so each branch is in at most one worktree.
pub fn add_worktree(
    repo: &Repository,
    path: &str,
    branch: &str,
    create: bool,
    base: Option<&str>,
) -> Result<WorktreeInfo, CommitmentError> {
    let target = Path::new(path);
    if target.exists()
        && target
            .read_dir()
            .map(|mut d| d.next().is_some())
            .unwrap_or(true)
    {
        return Err(CommitmentError::InvalidPath(format!(
            "{path} already exists and isn't empty. Pick a new folder for the worktree."
        )));
    }
    let local = if create {
        let commit = match base {
            Some(b) => repo.revparse_single(b)?.peel_to_commit()?,
            None => repo.head()?.peel_to_commit()?,
        };
        repo.branch(branch, &commit, false)?
    } else {
        match repo.find_branch(branch, BranchType::Local) {
            Ok(b) => b,
            // A teammate's branch: make the local copy that tracks it.
            Err(_) => {
                let remote = repo.find_branch(branch, BranchType::Remote)?;
                let short = branch.split_once('/').map(|(_, b)| b).unwrap_or(branch);
                let commit = remote.get().peel_to_commit()?;
                let mut b = repo.branch(short, &commit, false)?;
                b.set_upstream(Some(branch))?;
                b
            }
        }
    };
    let local_name = local.name()?.unwrap_or(branch).to_string();
    if local.is_head() {
        return Err(CommitmentError::InvalidPath(format!(
            "{local_name} is checked out here. A worktree needs a branch that isn't checked out anywhere else."
        )));
    }
    let name = name_for(repo, &local_name)?;
    let mut opts = WorktreeAddOptions::new();
    opts.reference(Some(local.get()));
    let wt = repo.worktree(&name, target, Some(&opts))?;
    let (branch, head, changes) = checkout_state(wt.path());
    Ok(WorktreeInfo {
        name,
        path: wt.path().to_string_lossy().into_owned(),
        locked: false,
        lock_reason: None,
        main: false,
        current: false,
        missing: false,
        branch,
        head,
        changes,
    })
}

/// Remove a linked worktree and delete its folder. Refuses one with
/// uncommitted changes unless `force`. Its branch is kept.
pub fn remove_worktree(repo: &Repository, name: &str, force: bool) -> Result<(), CommitmentError> {
    let wt = repo.find_worktree(name)?;
    let path = wt.path().to_path_buf();
    if path.exists() && !force {
        if let (_, _, Some(n)) = checkout_state(&path) {
            if n > 0 {
                return Err(CommitmentError::InvalidPath(format!(
                    "The worktree {name} has uncommitted changes in {n} file{}. Commit or stash them there first, or remove it anyway.",
                    if n == 1 { "" } else { "s" }
                )));
            }
        }
    }
    if matches!(wt.is_locked()?, git2::WorktreeLockStatus::Locked(_)) {
        if !force {
            return Err(CommitmentError::InvalidPath(format!(
                "The worktree {name} is locked. Unlock it first."
            )));
        }
        wt.unlock()?;
    }
    let mut opts = WorktreePruneOptions::new();
    opts.valid(true).working_tree(true);
    wt.prune(Some(&mut opts))?;
    Ok(())
}

/// Lock a worktree (so it isn't pruned, e.g. on a removable drive), with an
/// optional reason; or unlock it.
pub fn set_worktree_locked(
    repo: &Repository,
    name: &str,
    locked: bool,
    reason: Option<&str>,
) -> Result<(), CommitmentError> {
    let wt = repo.find_worktree(name)?;
    if locked {
        wt.lock(reason.filter(|r| !r.trim().is_empty()))?;
    } else {
        wt.unlock()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::test_support::{commit_file, init_repo, write_file};

    #[test]
    fn add_list_remove_worktree() {
        let (tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "hi", "init");

        assert!(list_worktrees(&repo).unwrap().is_empty());

        let wt_path = tmp.path().parent().unwrap().join(format!(
            "wt-feature-{}",
            tmp.path().file_name().unwrap().to_string_lossy()
        ));
        let info = add_worktree(&repo, wt_path.to_str().unwrap(), "feature/x", true, None).unwrap();
        assert_eq!(info.name, "x");
        assert_eq!(info.branch.as_deref(), Some("feature/x"));
        assert!(wt_path.exists());

        let list = list_worktrees(&repo).unwrap();
        assert_eq!(list.len(), 2);
        assert!(list[0].main && list[0].current);
        assert_eq!(list[1].name, "x");
        assert!(!list[1].current && !list[1].missing);
        assert_eq!(list[1].changes, Some(0));

        // From the linked worktree, it's the current one and main is listed.
        let linked = Repository::open(&wt_path).unwrap();
        let from_linked = list_worktrees(&linked).unwrap();
        assert!(from_linked[0].main && !from_linked[0].current);
        assert_eq!(canon(Path::new(&from_linked[0].path)), canon(tmp.path()));
        assert!(from_linked[1].current);

        // Uncommitted changes stop a plain remove.
        write_file(&wt_path, "b.txt", "new");
        let err = remove_worktree(&repo, "x", false).unwrap_err();
        assert!(err.to_string().contains("uncommitted"));
        remove_worktree(&repo, "x", true).unwrap();
        assert!(list_worktrees(&repo).unwrap().is_empty());
        assert!(!wt_path.exists());
        // The branch stays.
        assert!(repo.find_branch("feature/x", BranchType::Local).is_ok());
    }

    #[test]
    fn existing_branch_lock_and_forget() {
        let (tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "hi", "init");
        let tip = repo.head().unwrap().peel_to_commit().unwrap();
        repo.branch("side", &tip, false).unwrap();
        let head_branch = repo.head().unwrap().shorthand().unwrap().to_string();
        let parent = tmp.path().parent().unwrap();
        let tag = tmp
            .path()
            .file_name()
            .unwrap()
            .to_string_lossy()
            .to_string();

        // The checked-out branch can't go in a worktree.
        let p0 = parent.join(format!("wt-head-{tag}"));
        assert!(add_worktree(&repo, p0.to_str().unwrap(), &head_branch, false, None).is_err());

        let p1 = parent.join(format!("wt-side-{tag}"));
        let info = add_worktree(&repo, p1.to_str().unwrap(), "side", false, None).unwrap();
        assert_eq!(info.name, "side");

        set_worktree_locked(&repo, "side", true, Some("on a USB drive")).unwrap();
        let list = list_worktrees(&repo).unwrap();
        assert!(list[1].locked);
        assert_eq!(list[1].lock_reason.as_deref(), Some("on a USB drive"));
        assert!(remove_worktree(&repo, "side", false).is_err());
        set_worktree_locked(&repo, "side", false, None).unwrap();

        // Folder deleted behind git's back: missing, then pruned.
        std::fs::remove_dir_all(&p1).unwrap();
        let list = list_worktrees(&repo).unwrap();
        assert!(list[1].missing);
        // Forget (what the app does for a missing one).
        remove_worktree(&repo, "side", true).unwrap();
        assert!(list_worktrees(&repo).unwrap().is_empty());
    }
}
