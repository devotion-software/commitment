//! The reflog: where HEAD and each branch have pointed, newest first, and
//! putting one back where it was (Restore to here, and Undo last operation).

use git2::{Oid, Repository, ResetType};
use serde::Serialize;

use crate::error::CommitmentError;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReflogEntry {
    /// 0 is the newest.
    pub index: usize,
    /// Where it pointed after this step, and before it (None when it was made).
    pub oid: String,
    pub old_oid: Option<String>,
    /// What git calls the step: "commit", "commit (amend)", "reset",
    /// "rebase (finish)", "merge feature", "checkout", "pull"…
    pub action: String,
    /// The rest of git's message ("moving from main to fix", the commit's subject…).
    pub detail: String,
    /// The summary of the commit it pointed to ("" if it's gone).
    pub summary: String,
    /// Unix seconds.
    pub timestamp: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LastOperation {
    /// The branch it moved (None: HEAD, detached).
    pub branch: Option<String>,
    pub entry: ReflogEntry,
    /// Undoing it keeps the files as they are (a commit or amend: its changes
    /// come back staged); otherwise the files go back too, which needs no
    /// uncommitted changes.
    pub keeps_changes: bool,
}

fn refname(name: &str) -> String {
    if name == "HEAD" || name.starts_with("refs/") {
        name.to_string()
    } else {
        format!("refs/heads/{name}")
    }
}

/// The reflog of `name` (`HEAD` or a local branch), newest first, at most `limit`.
pub fn reflog(
    repo: &Repository,
    name: &str,
    limit: usize,
) -> Result<Vec<ReflogEntry>, CommitmentError> {
    let log = repo.reflog(&refname(name))?;
    Ok(log
        .iter()
        .take(limit)
        .enumerate()
        .map(|(index, e)| {
            let message = e.message().unwrap_or("");
            let (action, detail) = match message.split_once(": ") {
                Some((a, d)) => (a.to_string(), d.to_string()),
                None => (message.to_string(), String::new()),
            };
            let old = e.id_old();
            ReflogEntry {
                index,
                oid: e.id_new().to_string(),
                old_oid: (!old.is_zero()).then(|| old.to_string()),
                action,
                detail,
                summary: repo
                    .find_commit(e.id_new())
                    .ok()
                    .and_then(|c| c.summary().map(str::to_string))
                    .unwrap_or_default(),
                timestamp: e.committer().when().seconds(),
            }
        })
        .collect())
}

/// The last step of the branch checked out (or of HEAD, when detached), if
/// it can be undone: it moved the branch from somewhere.
pub fn last_operation(repo: &Repository) -> Result<Option<LastOperation>, CommitmentError> {
    let head = match repo.head() {
        Ok(h) => h,
        Err(e) if e.code() == git2::ErrorCode::UnbornBranch => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let branch = head
        .is_branch()
        .then(|| head.shorthand().unwrap_or("").to_string());
    let Some(entry) = reflog(repo, branch.as_deref().unwrap_or("HEAD"), 1)?
        .into_iter()
        .next()
    else {
        return Ok(None);
    };
    // A stale log (the ref moved without one) or a step that made the branch.
    if entry.old_oid.is_none() || head.target().map(|o| o.to_string()) != Some(entry.oid.clone()) {
        return Ok(None);
    }
    let keeps_changes = entry.action == "commit" || entry.action == "commit (amend)";
    Ok(Some(LastOperation {
        branch,
        entry,
        keeps_changes,
    }))
}

/// Put `name` (`HEAD` or a local branch) back at `oid`. For the branch
/// checked out (or a detached HEAD) the files follow, so that refuses with
/// uncommitted changes, unless `keep_changes` (a soft reset: the files stay,
/// the difference shows as staged).
pub fn restore(
    repo: &Repository,
    name: &str,
    oid: &str,
    keep_changes: bool,
) -> Result<(), CommitmentError> {
    if super::rebase::operation_in_progress(repo) {
        return Err(CommitmentError::Refused(
            "Finish or abort the operation under way first.".into(),
        ));
    }
    let oid = Oid::from_str(oid)?;
    let commit = repo.find_commit(oid).map_err(|_| {
        CommitmentError::Refused("That commit is gone: git has cleaned it up.".into())
    })?;
    let full = refname(name);
    let head = repo.head().ok();
    let head_branch = head
        .as_ref()
        .filter(|h| h.is_branch())
        .and_then(|h| h.name())
        .map(str::to_string);
    let is_checked_out = full == "HEAD" || head_branch.as_deref() == Some(full.as_str());
    if !is_checked_out {
        let short = full.trim_start_matches("refs/heads/");
        // Checked out in another worktree: moving it here would leave that
        // worktree's files at the old commit, out of step with its branch.
        if let Some(dir) = super::branch::checked_out_elsewhere(repo, short) {
            return Err(CommitmentError::Refused(format!(
                "{short} is checked out in another worktree ({dir}). Restore it from there."
            )));
        }
        repo.find_reference(&full)?.set_target(
            oid,
            &format!("restore: {short} back to {}", &oid.to_string()[..7]),
        )?;
        return Ok(());
    }
    if !keep_changes && super::rebase::has_uncommitted_changes(repo) {
        return Err(CommitmentError::Refused(
            "You have uncommitted changes, and going back would overwrite them: commit or stash them first."
                .into(),
        ));
    }
    if !keep_changes {
        let in_the_way = untracked_in_the_way(repo, &commit.tree()?)?;
        if !in_the_way.is_empty() {
            let (n, them) = if in_the_way.len() == 1 {
                ("a file", "it")
            } else {
                ("files", "them")
            };
            return Err(CommitmentError::Refused(format!(
                "Going back would overwrite {n} you haven't committed ({}): move {them} or commit {them} first.",
                list_some(&in_the_way),
            )));
        }
    }
    let kind = if keep_changes {
        ResetType::Soft
    } else {
        ResetType::Hard
    };
    repo.reset(commit.as_object(), kind, None)?;
    Ok(())
}

/// Untracked files (not ignored ones) at paths `tree` has a file: a hard
/// reset to it would overwrite them without asking.
pub(crate) fn untracked_in_the_way(
    repo: &Repository,
    tree: &git2::Tree,
) -> Result<Vec<String>, CommitmentError> {
    let mut opts = git2::StatusOptions::new();
    opts.include_untracked(true)
        .recurse_untracked_dirs(true)
        .include_ignored(false);
    let mut out = Vec::new();
    for s in repo.statuses(Some(&mut opts))?.iter() {
        if !s.status().contains(git2::Status::WT_NEW) {
            continue;
        }
        let Some(path) = s.path() else { continue };
        if tree.get_path(std::path::Path::new(path)).is_ok() {
            out.push(path.to_string());
        }
    }
    Ok(out)
}

/// "a.txt, b.txt and 3 more".
fn list_some(paths: &[String]) -> String {
    match paths {
        [one] => one.clone(),
        [a, b] => format!("{a} and {b}"),
        [a, b, rest @ ..] => format!("{a}, {b} and {} more", rest.len()),
        [] => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::test_support::{commit_file, init_repo};

    #[test]
    fn lists_steps_and_puts_a_branch_back() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let first = commit_file(&repo, "a.txt", "one\n", "First");
        let second = commit_file(&repo, "a.txt", "two\n", "Second");
        let branch = repo.head().unwrap().shorthand().unwrap().to_string();

        let log = reflog(&repo, "HEAD", 10).unwrap();
        assert_eq!(log[0].oid, second);
        assert_eq!(log[0].old_oid.as_deref(), Some(first.as_str()));
        assert_eq!(log[0].summary, "Second");
        assert_eq!(log[0].action, "commit");

        // Undo the last commit: its changes stay.
        let last = last_operation(&repo).unwrap().unwrap();
        assert!(last.keeps_changes);
        assert_eq!(last.branch.as_deref(), Some(branch.as_str()));
        restore(&repo, &branch, last.entry.old_oid.as_deref().unwrap(), true).unwrap();
        assert_eq!(repo.head().unwrap().target().unwrap().to_string(), first);
        assert!(crate::git::rebase::has_uncommitted_changes(&repo));

        // A hard restore refuses with uncommitted changes, then goes back.
        assert!(matches!(
            restore(&repo, "HEAD", &second, false),
            Err(CommitmentError::Refused(_))
        ));
        let last = last_operation(&repo).unwrap().unwrap();
        assert_eq!(last.entry.action, "reset");
        assert!(!last.keeps_changes);
        restore(&repo, "HEAD", &second, true).unwrap();
        assert_eq!(repo.head().unwrap().target().unwrap().to_string(), second);

        // A branch not checked out just moves.
        repo.branch(
            "side",
            &repo.find_commit(Oid::from_str(&second).unwrap()).unwrap(),
            false,
        )
        .unwrap();
        restore(&repo, "side", &first, false).unwrap();
        let side = repo.find_branch("side", git2::BranchType::Local).unwrap();
        assert_eq!(side.get().target().unwrap().to_string(), first);
        assert_eq!(reflog(&repo, "side", 10).unwrap()[0].action, "restore");
    }

    #[test]
    fn a_hard_restore_never_overwrites_an_untracked_file() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let first = commit_file(&repo, "a.txt", "one\n", "First");
        let with_b = commit_file(&repo, "b.txt", "committed\n", "Add b");
        let branch = repo.head().unwrap().shorthand().unwrap().to_string();
        // Go back before b.txt, then make an untracked b.txt of your own.
        restore(&repo, &branch, &first, false).unwrap();
        let root = repo.workdir().unwrap().to_path_buf();
        std::fs::write(root.join("b.txt"), "mine\n").unwrap();
        let err = restore(&repo, &branch, &with_b, false).unwrap_err();
        assert!(err.to_string().contains("b.txt"), "{err}");
        assert_eq!(
            std::fs::read_to_string(root.join("b.txt")).unwrap(),
            "mine\n"
        );
        // Out of the way, it goes.
        std::fs::remove_file(root.join("b.txt")).unwrap();
        restore(&repo, &branch, &with_b, false).unwrap();
    }

    #[test]
    fn a_branch_checked_out_in_another_worktree_is_not_moved() {
        let (tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let first = commit_file(&repo, "a.txt", "one\n", "First");
        commit_file(&repo, "a.txt", "two\n", "Second");
        let head = repo.head().unwrap().peel_to_commit().unwrap();
        let side = repo.branch("side", &head, false).unwrap();
        let mut opts = git2::WorktreeAddOptions::new();
        opts.reference(Some(side.get()));
        let wt_dir = tmp.path().parent().unwrap().join(format!(
            "wt-side-{}",
            tmp.path().file_name().unwrap().to_string_lossy()
        ));
        repo.worktree("wt-side", &wt_dir, Some(&opts)).unwrap();
        let err = restore(&repo, "side", &first, false).unwrap_err();
        let _ = std::fs::remove_dir_all(&wt_dir);
        assert!(err.to_string().contains("another worktree"), "{err}");
        let side = repo.find_branch("side", git2::BranchType::Local).unwrap();
        assert_eq!(side.get().target().unwrap(), head.id());
    }
}
