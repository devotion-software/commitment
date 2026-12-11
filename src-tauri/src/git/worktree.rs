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
    let existed = target.exists();
    if existed
        && target
            .read_dir()
            .map(|mut d| d.next().is_some())
            .unwrap_or(true)
    {
        return Err(CommitmentError::InvalidPath(format!(
            "{path} already exists and isn't empty. Pick a new folder for the worktree."
        )));
    }
    // A branch made here (new, or the local copy of a remote one) is deleted
    // again if the worktree can't be added, so a failure changes nothing.
    let mut made_branch = create;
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
                made_branch = true;
                if let Err(e) = b.set_upstream(Some(branch)) {
                    let _ = b.delete();
                    return Err(e.into());
                }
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
    let added = name_for(repo, &local_name).and_then(|name| {
        // libgit2 makes the folder itself and refuses one that exists, even
        // empty (checked above): take the empty one away first, and put it
        // back if adding fails.
        if existed {
            std::fs::remove_dir(target)?;
        }
        let mut opts = WorktreeAddOptions::new();
        opts.reference(Some(local.get()));
        let added = repo.worktree(&name, target, Some(&opts));
        if added.is_err() && existed && !target.exists() {
            let _ = std::fs::create_dir(target);
        }
        Ok((name, added?))
    });
    let (name, wt) = match added {
        Ok(ok) => ok,
        Err(e) => {
            if made_branch {
                if let Ok(mut b) = repo.find_branch(&local_name, BranchType::Local) {
                    let _ = b.delete();
                }
            }
            return Err(e);
        }
    };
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
        match checkout_state(&path) {
            (_, _, Some(0)) => {}
            (_, _, Some(n)) => {
                return Err(CommitmentError::InvalidPath(format!(
                    "The worktree {name} has uncommitted changes in {n} file{}. Commit or stash them there first, or remove it anyway.",
                    if n == 1 { "" } else { "s" }
                )));
            }
            // Its status couldn't be read: it may hold changes, so don't
            // delete it unasked.
            (_, _, None) => {
                return Err(CommitmentError::InvalidPath(format!(
                    "Couldn't check the worktree {name} for uncommitted changes. Look there first, or remove it anyway."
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

    /// A repo with one commit, plus a separate temp dir to put worktrees in
    /// (so they're cleaned up even when a test fails).
    fn repo_and_wt_dir() -> (tempfile::TempDir, Repository, tempfile::TempDir) {
        let (tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "hi\n", "init");
        (tmp, repo, tempfile::tempdir().unwrap())
    }

    fn new_branch(repo: &Repository, name: &str) {
        let tip = repo.head().unwrap().peel_to_commit().unwrap();
        repo.branch(name, &tip, false).unwrap();
    }

    #[test]
    fn add_refuses_a_folder_that_isnt_empty() {
        let (_tmp, repo, dir) = repo_and_wt_dir();
        new_branch(&repo, "side");
        write_file(dir.path(), "occupied/keep.txt", "mine");
        let target = dir.path().join("occupied");

        let err = add_worktree(&repo, target.to_str().unwrap(), "side", false, None).unwrap_err();
        assert!(matches!(err, CommitmentError::InvalidPath(_)));
        assert!(err.to_string().contains("isn't empty"));
        // Nothing was registered and the folder's contents are untouched.
        assert!(repo.worktrees().unwrap().is_empty());
        assert!(target.join("keep.txt").exists());
    }

    /// Documents current behaviour: add_worktree's own check lets an existing
    /// empty folder through, but libgit2 then refuses it ("directory exists"),
    /// so only a folder that doesn't exist yet works. Nothing is registered.
    #[test]
    fn add_into_an_existing_empty_folder_works() {
        let (_tmp, repo, dir) = repo_and_wt_dir();
        new_branch(&repo, "side");
        let target = dir.path().join("empty");
        std::fs::create_dir(&target).unwrap();

        let wt = add_worktree(&repo, target.to_str().unwrap(), "side", false, None).unwrap();
        assert_eq!(wt.branch.as_deref(), Some("side"));
        assert!(target.join(".git").exists());
        assert_eq!(repo.worktrees().unwrap().len(), 1);
    }

    #[test]
    fn a_failed_add_leaves_no_branch_behind() {
        let (_tmp, repo, dir) = repo_and_wt_dir();
        // Under a file, so libgit2 can't make the folder.
        std::fs::write(dir.path().join("file"), "x").unwrap();
        let target = dir.path().join("file").join("wt");
        let target = target.to_str().unwrap();

        assert!(add_worktree(&repo, target, "fresh", true, None).is_err());
        assert!(repo.find_branch("fresh", BranchType::Local).is_err());

        // The local copy made for a remote branch goes too.
        let head = repo.head().unwrap().peel_to_commit().unwrap();
        repo.reference("refs/remotes/origin/theirs", head.id(), false, "test")
            .unwrap();
        assert!(add_worktree(&repo, target, "origin/theirs", false, None).is_err());
        assert!(repo.find_branch("theirs", BranchType::Local).is_err());
        assert!(repo.worktrees().unwrap().is_empty());
    }

    #[test]
    fn add_names_are_last_branch_part_made_unique_and_safe() {
        let (_tmp, repo, dir) = repo_and_wt_dir();
        let first = add_worktree(
            &repo,
            dir.path().join("one").to_str().unwrap(),
            "alice/login",
            true,
            None,
        )
        .unwrap();
        let second = add_worktree(
            &repo,
            dir.path().join("two").to_str().unwrap(),
            "bob/login",
            true,
            None,
        )
        .unwrap();
        let third = add_worktree(
            &repo,
            dir.path().join("three").to_str().unwrap(),
            "carol/login",
            true,
            None,
        )
        .unwrap();
        assert_eq!(first.name, "login");
        assert_eq!(second.name, "login-2");
        assert_eq!(third.name, "login-3");

        // Characters other than letters, digits, '-' and '_' become '-'.
        let dotted = add_worktree(
            &repo,
            dir.path().join("four").to_str().unwrap(),
            "fix.v1@home",
            true,
            None,
        )
        .unwrap();
        assert_eq!(dotted.name, "fix-v1-home");
        assert_eq!(dotted.branch.as_deref(), Some("fix.v1@home"));
    }

    #[test]
    fn add_with_create_starts_the_branch_at_base() {
        let (_tmp, repo, dir) = repo_and_wt_dir();
        let first = repo.head().unwrap().target().unwrap().to_string();
        commit_file(&repo, "b.txt", "later\n", "second");

        let target = dir.path().join("old");
        let info =
            add_worktree(&repo, target.to_str().unwrap(), "old", true, Some(&first)).unwrap();
        assert_eq!(info.head.as_deref(), Some(&first[..7]));
        assert_eq!(info.changes, Some(0));
        let branch = repo.find_branch("old", BranchType::Local).unwrap();
        assert_eq!(branch.get().target().unwrap().to_string(), first);
        assert!(target.join("a.txt").exists());
        assert!(!target.join("b.txt").exists());
    }

    #[test]
    fn add_with_create_refuses_an_existing_branch_or_bad_base() {
        let (_tmp, repo, dir) = repo_and_wt_dir();
        new_branch(&repo, "taken");
        let target = dir.path().join("wt");
        assert!(add_worktree(&repo, target.to_str().unwrap(), "taken", true, None).is_err());
        assert!(add_worktree(
            &repo,
            target.to_str().unwrap(),
            "fresh",
            true,
            Some("no-such-rev")
        )
        .is_err());
        // A bad base doesn't leave a branch behind.
        assert!(repo.find_branch("fresh", BranchType::Local).is_err());
        assert!(repo.worktrees().unwrap().is_empty());
    }

    #[test]
    fn add_unknown_branch_without_create_is_an_error() {
        let (_tmp, repo, dir) = repo_and_wt_dir();
        let target = dir.path().join("wt");
        assert!(add_worktree(&repo, target.to_str().unwrap(), "nope", false, None).is_err());
        assert!(repo.worktrees().unwrap().is_empty());
        assert!(!target.exists());
    }

    #[test]
    fn add_from_a_remote_branch_makes_a_tracking_local_copy() {
        let (_tmp, repo, dir) = repo_and_wt_dir();
        let tip = repo.head().unwrap().target().unwrap();
        repo.remote("origin", "https://example.com/r.git").unwrap();
        repo.reference("refs/remotes/origin/team/topic", tip, true, "test")
            .unwrap();

        let target = dir.path().join("topic");
        let info = add_worktree(
            &repo,
            target.to_str().unwrap(),
            "origin/team/topic",
            false,
            None,
        )
        .unwrap();
        // Only the remote name is stripped; the name comes from the last part.
        assert_eq!(info.branch.as_deref(), Some("team/topic"));
        assert_eq!(info.name, "topic");
        let local = repo.find_branch("team/topic", BranchType::Local).unwrap();
        assert_eq!(
            local.upstream().unwrap().name().unwrap(),
            Some("origin/team/topic")
        );
    }

    #[test]
    fn a_branch_in_one_worktree_cant_be_added_to_another() {
        let (_tmp, repo, dir) = repo_and_wt_dir();
        new_branch(&repo, "side");
        add_worktree(
            &repo,
            dir.path().join("one").to_str().unwrap(),
            "side",
            false,
            None,
        )
        .unwrap();
        assert!(add_worktree(
            &repo,
            dir.path().join("two").to_str().unwrap(),
            "side",
            false,
            None
        )
        .is_err());
        assert_eq!(repo.worktrees().unwrap().len(), 1);
    }

    #[test]
    fn list_sorts_linked_worktrees_by_name_and_reports_their_state() {
        let (tmp, repo, dir) = repo_and_wt_dir();
        for b in ["zeta", "alpha", "mid"] {
            new_branch(&repo, b);
            add_worktree(&repo, dir.path().join(b).to_str().unwrap(), b, false, None).unwrap();
        }
        // Two uncommitted files in one of them (an edit and an untracked file).
        write_file(&dir.path().join("mid"), "a.txt", "edited\n");
        write_file(&dir.path().join("mid"), "new.txt", "new\n");
        // An uncommitted file in the main checkout counts there.
        write_file(tmp.path(), "scratch.txt", "x");

        let list = list_worktrees(&repo).unwrap();
        let names: Vec<&str> = list.iter().map(|w| w.name.as_str()).collect();
        let main_name = tmp.path().file_name().unwrap().to_string_lossy();
        assert_eq!(names, vec![main_name.as_ref(), "alpha", "mid", "zeta"]);
        assert!(list[0].main);
        assert_eq!(list[0].changes, Some(1));
        assert!(list[1..].iter().all(|w| !w.main && !w.locked));
        assert_eq!(list[2].changes, Some(2));
        assert_eq!(list[1].changes, Some(0));
        let head = repo.head().unwrap().target().unwrap().to_string();
        assert!(list.iter().all(|w| w.head.as_deref() == Some(&head[..7])));
        assert_eq!(list[3].branch.as_deref(), Some("zeta"));
    }

    #[test]
    fn list_reports_no_branch_for_a_detached_worktree() {
        let (_tmp, repo, dir) = repo_and_wt_dir();
        new_branch(&repo, "side");
        let target = dir.path().join("side");
        add_worktree(&repo, target.to_str().unwrap(), "side", false, None).unwrap();
        let linked = Repository::open(&target).unwrap();
        let tip = linked.head().unwrap().target().unwrap();
        linked.set_head_detached(tip).unwrap();

        let list = list_worktrees(&repo).unwrap();
        assert_eq!(list[1].branch, None);
        assert_eq!(list[1].head.as_deref(), Some(&tip.to_string()[..7]));
    }

    #[test]
    fn remove_names_the_number_of_uncommitted_files() {
        let (_tmp, repo, dir) = repo_and_wt_dir();
        new_branch(&repo, "side");
        let target = dir.path().join("side");
        add_worktree(&repo, target.to_str().unwrap(), "side", false, None).unwrap();

        write_file(&target, "one.txt", "1");
        let err = remove_worktree(&repo, "side", false).unwrap_err();
        assert!(err.to_string().contains("in 1 file."), "{err}");

        write_file(&target, "two.txt", "2");
        let err = remove_worktree(&repo, "side", false).unwrap_err();
        assert!(err.to_string().contains("in 2 files."), "{err}");
        // Still there, files and all.
        assert!(target.join("one.txt").exists());
        assert_eq!(repo.worktrees().unwrap().len(), 1);
    }

    #[test]
    fn remove_refuses_a_worktree_whose_status_cant_be_read() {
        let (_tmp, repo, dir) = repo_and_wt_dir();
        new_branch(&repo, "side");
        let target = dir.path().join("side");
        add_worktree(&repo, target.to_str().unwrap(), "side", false, None).unwrap();
        write_file(&target, "work.txt", "unsaved");
        // Its `.git` link is broken, so it can't be opened to check.
        std::fs::write(target.join(".git"), "gitdir: /nowhere\n").unwrap();

        let err = remove_worktree(&repo, "side", false).unwrap_err();
        assert!(err.to_string().contains("Couldn't check"), "{err}");
        assert!(target.join("work.txt").exists());
        remove_worktree(&repo, "side", true).unwrap();
        assert!(!target.exists());
    }

    #[test]
    fn force_remove_unlocks_and_removes_a_locked_worktree() {
        let (_tmp, repo, dir) = repo_and_wt_dir();
        new_branch(&repo, "side");
        let target = dir.path().join("side");
        add_worktree(&repo, target.to_str().unwrap(), "side", false, None).unwrap();
        set_worktree_locked(&repo, "side", true, None).unwrap();

        let err = remove_worktree(&repo, "side", false).unwrap_err();
        assert!(err.to_string().contains("locked"));
        assert!(target.exists());

        remove_worktree(&repo, "side", true).unwrap();
        assert!(!target.exists());
        assert!(repo.worktrees().unwrap().is_empty());
        assert!(repo.find_branch("side", BranchType::Local).is_ok());
    }

    #[test]
    fn lock_with_a_blank_reason_stores_no_reason() {
        let (_tmp, repo, dir) = repo_and_wt_dir();
        new_branch(&repo, "side");
        add_worktree(
            &repo,
            dir.path().join("side").to_str().unwrap(),
            "side",
            false,
            None,
        )
        .unwrap();

        set_worktree_locked(&repo, "side", true, Some("   ")).unwrap();
        let list = list_worktrees(&repo).unwrap();
        assert!(list[1].locked);
        assert_eq!(list[1].lock_reason, None);

        set_worktree_locked(&repo, "side", false, None).unwrap();
        let list = list_worktrees(&repo).unwrap();
        assert!(!list[1].locked);
    }

    #[test]
    fn unknown_worktree_names_are_errors() {
        let (_tmp, repo, _dir) = repo_and_wt_dir();
        assert!(remove_worktree(&repo, "ghost", true).is_err());
        assert!(set_worktree_locked(&repo, "ghost", true, None).is_err());
        assert!(set_worktree_locked(&repo, "ghost", false, None).is_err());
    }
}
