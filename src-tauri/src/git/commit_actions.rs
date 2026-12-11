//! The History view's commit actions (SPEC §4): look at a commit's code
//! (detached checkout), undo it (revert), and copy it to a branch
//! (cherry-pick, onto another branch without switching to it).

use git2::{build::CheckoutBuilder, Oid, Repository, ResetType, Signature};

use super::cherrypick;
use crate::error::CommitmentError;

fn committer(repo: &Repository) -> Result<Signature<'static>, CommitmentError> {
    super::commit::user_signature(repo)
}

/// Check out `oid` as a detached HEAD: look at the code as it was, without
/// moving any branch. Uncommitted changes come along when they don't clash;
/// if they would be overwritten, nothing changes and the user is told why.
pub fn checkout_commit(repo: &Repository, oid_str: &str) -> Result<(), CommitmentError> {
    let oid = Oid::from_str(oid_str)?;
    let commit = repo.find_commit(oid)?;
    // Mid-merge (or rebase, cherry-pick, revert) the half-done work would be
    // left behind on the wrong commit.
    if super::rebase::operation_in_progress(repo) {
        return Err(CommitmentError::Refused(
            "Finish or abort the merge, rebase or cherry-pick in progress first.".into(),
        ));
    }
    let mut opts = CheckoutBuilder::new();
    opts.safe();
    if let Err(e) = repo.checkout_tree(commit.as_object(), Some(&mut opts)) {
        if e.code() == git2::ErrorCode::Conflict {
            return Err(CommitmentError::Refused(
                "Your uncommitted changes would be overwritten. Commit or stash them first.".into(),
            ));
        }
        return Err(e.into());
    }
    repo.set_head_detached(oid)?;
    Ok(())
}

/// Undo `oid` by adding a new commit that reverses it (`git revert`). Returns
/// the new commit, or `None` when the revert stopped on conflicts (left in the
/// working tree for the conflict view, with REVERT_HEAD set).
pub fn revert_commit(repo: &Repository, oid_str: &str) -> Result<Option<String>, CommitmentError> {
    let oid = Oid::from_str(oid_str)?;
    let commit = repo.find_commit(oid)?;
    if commit.parent_count() > 1 {
        return Err(CommitmentError::Refused(
            "Undoing a merge commit isn't supported yet.".into(),
        ));
    }
    super::conflict::refuse_if_staged(repo, "undoing a commit")?;
    repo.revert(&commit, None)?;
    let mut index = repo.index()?;
    if index.has_conflicts() {
        return Ok(None);
    }
    let tree = repo.find_tree(index.write_tree()?)?;
    let head = repo.head()?.peel_to_commit()?;
    if tree.id() == head.tree_id() {
        repo.cleanup_state()?;
        return Err(CommitmentError::Refused(
            "Nothing to undo: this commit's changes aren't on this branch.".into(),
        ));
    }
    let message = format!(
        "Revert \"{}\"\n\nThis reverts commit {}.\n",
        commit.summary().unwrap_or_default(),
        commit.id()
    );
    let sig = committer(repo)?;
    let new_oid =
        super::signing::write_commit(repo, Some("HEAD"), &sig, &sig, &message, &tree, &[&head])?;
    repo.cleanup_state()?;
    Ok(Some(new_oid.to_string()))
}

/// Whether `oid` is on a remote: on the branch's upstream, or (with none) on
/// any remote-tracking branch.
pub(crate) fn is_pushed(repo: &Repository, oid: Oid) -> Result<bool, CommitmentError> {
    let head = repo.head()?;
    let upstream = head
        .shorthand()
        .and_then(|name| repo.find_branch(name, git2::BranchType::Local).ok())
        .and_then(|b| b.upstream().ok())
        .and_then(|u| u.get().target());
    let on = |r: Oid| r == oid || repo.graph_descendant_of(r, oid).unwrap_or(false);
    if let Some(u) = upstream {
        return Ok(on(u));
    }
    for r in repo.references_glob("refs/remotes/*")?.flatten() {
        if r.target().is_some_and(on) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Undo the branch's latest commit, if it hasn't been pushed, as if it had
/// never been made (`git reset --soft HEAD^`): the branch steps back to its
/// parent and the commit's changes are left staged, with anything you had
/// staged or changed since untouched. Returns the commit's message, to put
/// back in the commit box.
pub fn undo_last_commit(repo: &Repository, oid_str: &str) -> Result<String, CommitmentError> {
    let oid = Oid::from_str(oid_str)?;
    let head = repo.head()?;
    if !head.is_branch() {
        return Err(CommitmentError::Refused(
            "Undo works on a branch's latest commit; you're not on a branch.".into(),
        ));
    }
    let commit = head.peel_to_commit()?;
    if commit.id() != oid {
        return Err(CommitmentError::Refused(
            "Only the branch's latest commit can be undone. Use Revert commit for this one.".into(),
        ));
    }
    if commit.parent_count() == 0 {
        return Err(CommitmentError::Refused(
            "This is the repository's first commit, so there's nothing to go back to.".into(),
        ));
    }
    if commit.parent_count() > 1 {
        return Err(CommitmentError::Refused(
            "Undoing a merge commit isn't supported. Use Revert commit instead.".into(),
        ));
    }
    if is_pushed(repo, oid)? {
        return Err(CommitmentError::Refused(
            "It's already been pushed. Use Revert commit, which adds a commit that reverses it."
                .into(),
        ));
    }
    if super::rebase::operation_in_progress(repo) {
        return Err(CommitmentError::Refused(
            "Finish or abort the merge, rebase or cherry-pick in progress first.".into(),
        ));
    }
    let message = commit.message().unwrap_or_default().trim_end().to_string();
    let parent = commit.parent(0)?;
    repo.reset(parent.as_object(), ResetType::Soft, None)?;
    Ok(message)
}

/// Copy `oid` onto `branch` (`git cherry-pick`). Onto the current branch it
/// applies to the working tree as usual (conflicts are left to resolve).
/// Onto another branch it's done in memory, without switching: if that would
/// conflict, nothing changes and the user is told to switch and copy there.
/// Returns the new commit, or `None` when it stopped on conflicts or the
/// change was already there.
pub fn cherry_pick_onto(
    repo: &Repository,
    oid_str: &str,
    branch: &str,
) -> Result<Option<String>, CommitmentError> {
    let current = repo
        .head()
        .ok()
        .filter(|h| h.is_branch())
        .and_then(|h| h.shorthand().map(str::to_string));
    if current.as_deref() == Some(branch) {
        return cherrypick::cherry_pick(repo, oid_str);
    }

    // Its own worktree's files would be left behind by the branch moving.
    if let Some(dir) = super::branch::checked_out_elsewhere(repo, branch) {
        return Err(CommitmentError::Refused(format!(
            "{branch} is checked out in another worktree ({dir}). Copy it there instead."
        )));
    }
    let commit = repo.find_commit(Oid::from_str(oid_str)?)?;
    let target = repo.find_branch(branch, git2::BranchType::Local)?;
    let onto = target.get().peel_to_commit()?;
    let mut index = repo.cherrypick_commit(&commit, &onto, 0, None)?;
    if index.has_conflicts() {
        return Err(CommitmentError::Refused(format!(
            "Copying it onto {branch} would conflict. Switch to {branch} and copy it there to resolve the conflict."
        )));
    }
    let tree = repo.find_tree(index.write_tree_to(repo)?)?;
    if tree.id() == onto.tree_id() {
        return Ok(None);
    }
    let new_oid = super::signing::write_commit(
        repo,
        Some(&format!("refs/heads/{branch}")),
        &commit.author(),
        &committer(repo)?,
        commit.message().unwrap_or_default(),
        &tree,
        &[&onto],
    )?;
    Ok(Some(new_oid.to_string()))
}

/// What resetting the current branch to a commit would do, for the dialog
/// to spell out before anything moves.
#[derive(Debug, Clone, serde::Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ResetPreview {
    /// The branch that would move (None when not on one).
    pub branch: Option<String>,
    /// Commits the branch would no longer include.
    pub leaving: usize,
    /// Of those, how many are pushed (resetting past them rewrites history
    /// others may have).
    pub leaving_pushed: usize,
    /// Commits it would gain (a target that isn't behind it).
    pub gaining: usize,
    /// Tracked files with uncommitted changes (a hard reset loses them).
    pub uncommitted: Vec<String>,
}

/// See [`ResetPreview`].
pub fn reset_preview(repo: &Repository, oid_str: &str) -> Result<ResetPreview, CommitmentError> {
    let target = repo.find_commit(Oid::from_str(oid_str)?)?.id();
    let head_ref = repo.head()?;
    let branch = head_ref
        .is_branch()
        .then(|| head_ref.shorthand().map(str::to_string))
        .flatten();
    let head = head_ref.peel_to_commit()?.id();
    let walk = |from: Oid, hide: Oid| -> Result<Vec<Oid>, CommitmentError> {
        let mut w = repo.revwalk()?;
        w.push(from)?;
        w.hide(hide)?;
        Ok(w.collect::<Result<Vec<_>, _>>()?)
    };
    let leaving = walk(head, target)?;
    let mut leaving_pushed = 0;
    for oid in &leaving {
        if is_pushed(repo, *oid)? {
            leaving_pushed += 1;
        }
    }
    let gaining = walk(target, head)?.len();
    let mut opts = git2::StatusOptions::new();
    opts.include_untracked(false).include_ignored(false);
    let uncommitted = repo
        .statuses(Some(&mut opts))?
        .iter()
        .filter_map(|e| e.path().map(str::to_string))
        .collect();
    Ok(ResetPreview {
        branch,
        leaving: leaving.len(),
        leaving_pushed,
        gaining,
        uncommitted,
    })
}

/// Move the current branch to commit `oid` (`git reset`): `soft` keeps
/// everything since as staged changes, `mixed` as unstaged ones, `hard`
/// throws it away (and any uncommitted changes to tracked files; untracked
/// files stay).
pub fn reset_to_commit(
    repo: &Repository,
    oid_str: &str,
    mode: &str,
) -> Result<(), CommitmentError> {
    let kind = match mode {
        "soft" => ResetType::Soft,
        "mixed" => ResetType::Mixed,
        "hard" => ResetType::Hard,
        _ => {
            return Err(CommitmentError::Refused(format!(
                "Unknown reset mode “{mode}”."
            )))
        }
    };
    if super::rebase::operation_in_progress(repo) {
        return Err(CommitmentError::Refused(
            "Finish or abort the operation under way before resetting.".into(),
        ));
    }
    let commit = repo.find_commit(Oid::from_str(oid_str)?)?;
    repo.reset(commit.as_object(), kind, None)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::branch::{checkout_branch, create_branch};
    use crate::git::status::current_branch;
    use crate::git::test_support::{commit_file, init_repo, write_file};

    fn read(repo: &Repository, rel: &str) -> String {
        std::fs::read_to_string(repo.workdir().unwrap().join(rel)).unwrap()
    }

    #[test]
    fn checkout_commit_detaches_at_the_commit() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let first = commit_file(&repo, "a.txt", "one\n", "first");
        commit_file(&repo, "a.txt", "two\n", "second");
        checkout_commit(&repo, &first).unwrap();
        assert!(repo.head_detached().unwrap());
        assert_eq!(read(&repo, "a.txt"), "one\n");
    }

    #[test]
    fn checkout_commit_refuses_to_overwrite_uncommitted_changes() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let first = commit_file(&repo, "a.txt", "one\n", "first");
        commit_file(&repo, "a.txt", "two\n", "second");
        write_file(repo.workdir().unwrap(), "a.txt", "mine\n");
        let err = checkout_commit(&repo, &first).unwrap_err();
        assert!(matches!(err, CommitmentError::Refused(_)));
        assert!(!repo.head_detached().unwrap());
        assert_eq!(read(&repo, "a.txt"), "mine\n");
    }

    #[test]
    fn undo_steps_back_leaving_the_changes_staged() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let first = commit_file(&repo, "a.txt", "one\n", "first");
        let second = commit_file(&repo, "a.txt", "two\n", "second\n\nwhy");
        // Something else changed meanwhile stays as it is.
        write_file(repo.workdir().unwrap(), "b.txt", "new\n");
        let message = undo_last_commit(&repo, &second).unwrap();
        assert_eq!(message, "second\n\nwhy");
        assert_eq!(repo.head().unwrap().target().unwrap().to_string(), first);
        assert_eq!(read(&repo, "a.txt"), "two\n");
        assert_eq!(read(&repo, "b.txt"), "new\n");
        let statuses = repo.statuses(None).unwrap();
        let a = statuses.iter().find(|s| s.path() == Some("a.txt")).unwrap();
        assert!(a.status().contains(git2::Status::INDEX_MODIFIED));
    }

    #[test]
    fn undo_refuses_a_pushed_older_first_or_detached_commit() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let first = commit_file(&repo, "a.txt", "one\n", "first");
        // The first commit has nothing to go back to.
        assert!(matches!(
            undo_last_commit(&repo, &first),
            Err(CommitmentError::Refused(_))
        ));
        let second = commit_file(&repo, "a.txt", "two\n", "second");
        let third = commit_file(&repo, "a.txt", "three\n", "third");
        // Not the latest.
        assert!(matches!(
            undo_last_commit(&repo, &second),
            Err(CommitmentError::Refused(_))
        ));
        // Already on a remote.
        let oid = Oid::from_str(&third).unwrap();
        repo.reference("refs/remotes/origin/main", oid, true, "test")
            .unwrap();
        let err = undo_last_commit(&repo, &third).unwrap_err();
        assert!(matches!(err, CommitmentError::Refused(ref m) if m.contains("pushed")));
        assert_eq!(repo.head().unwrap().target().unwrap(), oid);
        // A remote branch that's behind doesn't count as pushed.
        repo.reference(
            "refs/remotes/origin/main",
            Oid::from_str(&second).unwrap(),
            true,
            "t",
        )
        .unwrap();
        assert!(undo_last_commit(&repo, &third).is_ok());
        // Detached: not on a branch. (The undone changes are dropped first, or
        // the checkout would rightly refuse to overwrite them.)
        let head = repo.head().unwrap().peel_to_commit().unwrap();
        repo.reset(head.as_object(), ResetType::Hard, None).unwrap();
        checkout_commit(&repo, &first).unwrap();
        assert!(matches!(
            undo_last_commit(&repo, &first),
            Err(CommitmentError::Refused(_))
        ));
    }

    #[test]
    fn revert_adds_a_commit_that_reverses_it() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "one\n", "first");
        let second = commit_file(&repo, "a.txt", "two\n", "second");
        let new = revert_commit(&repo, &second).unwrap().unwrap();
        let c = repo.find_commit(Oid::from_str(&new).unwrap()).unwrap();
        assert_eq!(c.summary().unwrap(), "Revert \"second\"");
        assert_eq!(read(&repo, "a.txt"), "one\n");
    }

    #[test]
    fn copy_to_another_branch_without_switching() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "one\n", "first");
        let main = current_branch(&repo).unwrap().0.unwrap();
        create_branch(&repo, "release", None).unwrap();
        let fix = commit_file(&repo, "b.txt", "fix\n", "fix on main");
        let new = cherry_pick_onto(&repo, &fix, "release").unwrap().unwrap();
        // Still on main; release now has the copy.
        assert_eq!(current_branch(&repo).unwrap().0.unwrap(), main);
        let release = repo
            .find_branch("release", git2::BranchType::Local)
            .unwrap();
        assert_eq!(release.get().target().unwrap().to_string(), new);
        checkout_branch(&repo, "release").unwrap();
        assert_eq!(read(&repo, "b.txt"), "fix\n");
    }

    #[test]
    fn copy_to_another_branch_refuses_when_it_would_conflict() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "one\n", "first");
        create_branch(&repo, "release", None).unwrap();
        let change = commit_file(&repo, "a.txt", "main\n", "on main");
        checkout_branch(&repo, "release").unwrap();
        commit_file(&repo, "a.txt", "release\n", "on release");
        let main = repo
            .branches(Some(git2::BranchType::Local))
            .unwrap()
            .flatten()
            .map(|(b, _)| b.name().unwrap().unwrap().to_string())
            .find(|n| n != "release")
            .unwrap();
        checkout_branch(&repo, &main).unwrap();
        let err = cherry_pick_onto(&repo, &change, "release").unwrap_err();
        assert!(matches!(err, CommitmentError::Refused(_)));
    }
}

/// Checking out a commit (History › Check out) in the situations it meets.
#[cfg(test)]
mod checkout_tests {
    use super::*;
    use crate::git::branch::{checkout_branch, create_branch};
    use crate::git::status::{current_branch, get_status};
    use crate::git::test_support::{commit_file, init_repo, write_file};
    use std::path::Path;

    fn read(repo: &Repository, rel: &str) -> Option<String> {
        std::fs::read_to_string(repo.workdir().unwrap().join(rel)).ok()
    }
    fn stage(repo: &Repository, rel: &str) {
        let mut index = repo.index().unwrap();
        index.add_path(Path::new(rel)).unwrap();
        index.write().unwrap();
    }
    fn remove_and_commit(repo: &Repository, rel: &str, message: &str) -> String {
        std::fs::remove_file(repo.workdir().unwrap().join(rel)).unwrap();
        let mut index = repo.index().unwrap();
        index.remove_path(Path::new(rel)).unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let head = repo.head().unwrap().peel_to_commit().unwrap();
        let sig = crate::git::test_support::sig();
        repo.commit(Some("HEAD"), &sig, &sig, message, &tree, &[&head])
            .unwrap()
            .to_string()
    }
    fn clean(repo: &Repository) -> bool {
        let s = get_status(repo).unwrap();
        s.staged.is_empty() && s.unstaged.is_empty()
    }

    #[test]
    fn files_added_later_go_and_files_deleted_later_come_back() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let first = commit_file(&repo, "keep.txt", "k\n", "first");
        commit_file(&repo, "dir/new.txt", "n\n", "add");
        remove_and_commit(&repo, "keep.txt", "remove");
        checkout_commit(&repo, &first).unwrap();
        assert_eq!(read(&repo, "keep.txt").as_deref(), Some("k\n"));
        assert_eq!(read(&repo, "dir/new.txt"), None);
        assert!(!repo.workdir().unwrap().join("dir").exists());
        assert!(clean(&repo), "index and tree match the commit");
    }

    #[test]
    fn changes_that_dont_clash_come_along_staged_or_not() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "other.txt", "o\n", "base");
        let first = commit_file(&repo, "a.txt", "one\n", "first");
        commit_file(&repo, "a.txt", "two\n", "second");
        commit_file(&repo, "staged.txt", "s\n", "third");
        // Hmm: staged.txt is new since `first`, so put the staged change on
        // a file both commits share.
        write_file(repo.workdir().unwrap(), "other.txt", "mine\n");
        stage(&repo, "other.txt");
        write_file(repo.workdir().unwrap(), "untracked.txt", "u\n");
        checkout_commit(&repo, &first).unwrap();
        assert!(repo.head_detached().unwrap());
        assert_eq!(read(&repo, "a.txt").as_deref(), Some("one\n"));
        assert_eq!(read(&repo, "other.txt").as_deref(), Some("mine\n"));
        assert_eq!(read(&repo, "untracked.txt").as_deref(), Some("u\n"));
        let s = get_status(&repo).unwrap();
        assert!(
            s.staged.iter().any(|e| e.path == "other.txt"),
            "still staged"
        );
    }

    #[test]
    fn a_staged_change_that_clashes_is_refused_and_nothing_moves() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let first = commit_file(&repo, "a.txt", "one\n", "first");
        let second = commit_file(&repo, "a.txt", "two\n", "second");
        write_file(repo.workdir().unwrap(), "a.txt", "mine\n");
        stage(&repo, "a.txt");
        assert!(matches!(
            checkout_commit(&repo, &first),
            Err(CommitmentError::Refused(_))
        ));
        assert_eq!(repo.head().unwrap().target().unwrap().to_string(), second);
        assert!(!repo.head_detached().unwrap());
        assert_eq!(read(&repo, "a.txt").as_deref(), Some("mine\n"));
    }

    #[test]
    fn an_untracked_file_in_the_way_is_refused_not_overwritten() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "base.txt", "b\n", "base");
        let with_file = commit_file(&repo, "x.txt", "theirs\n", "add x");
        remove_and_commit(&repo, "x.txt", "remove x");
        write_file(repo.workdir().unwrap(), "x.txt", "my untracked\n");
        let err = checkout_commit(&repo, &with_file);
        assert!(matches!(err, Err(CommitmentError::Refused(_))), "{err:?}");
        assert!(!repo.head_detached().unwrap());
        assert_eq!(read(&repo, "x.txt").as_deref(), Some("my untracked\n"));
    }

    #[test]
    fn a_commit_on_another_branch_and_back_again() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "main\n", "first");
        let main = current_branch(&repo).unwrap().0.unwrap();
        create_branch(&repo, "feature", None).unwrap();
        checkout_branch(&repo, "feature").unwrap();
        let feat = commit_file(&repo, "f.txt", "feature\n", "on feature");
        checkout_branch(&repo, &main).unwrap();
        commit_file(&repo, "a.txt", "main 2\n", "main moves on");
        checkout_commit(&repo, &feat).unwrap();
        assert_eq!(read(&repo, "f.txt").as_deref(), Some("feature\n"));
        assert_eq!(read(&repo, "a.txt").as_deref(), Some("main\n"));
        let (_, detached) = current_branch(&repo).unwrap();
        assert!(detached);
        // Switching back to the branch from there restores it.
        checkout_branch(&repo, &main).unwrap();
        assert_eq!(read(&repo, "f.txt"), None);
        assert_eq!(read(&repo, "a.txt").as_deref(), Some("main 2\n"));
        assert_eq!(current_branch(&repo).unwrap(), (Some(main), false));
        assert!(clean(&repo));
    }

    #[test]
    fn the_current_commit_just_detaches() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let head = commit_file(&repo, "a.txt", "one\n", "first");
        write_file(repo.workdir().unwrap(), "a.txt", "editing\n");
        checkout_commit(&repo, &head).unwrap();
        assert!(repo.head_detached().unwrap());
        assert_eq!(read(&repo, "a.txt").as_deref(), Some("editing\n"));
    }

    #[test]
    fn refused_mid_merge_or_rebase() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let first = commit_file(&repo, "a.txt", "one\n", "first");
        let second = commit_file(&repo, "a.txt", "two\n", "second");
        // A merge in progress (MERGE_HEAD present).
        std::fs::write(repo.path().join("MERGE_HEAD"), format!("{second}\n")).unwrap();
        let err = checkout_commit(&repo, &first);
        assert!(matches!(err, Err(CommitmentError::Refused(_))), "{err:?}");
        assert!(!repo.head_detached().unwrap());
    }

    #[test]
    fn a_folder_and_a_file_swapping_places() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let first = commit_file(&repo, "thing/inner.txt", "inner\n", "folder");
        remove_and_commit(&repo, "thing/inner.txt", "drop folder");
        std::fs::remove_dir_all(repo.workdir().unwrap().join("thing")).ok();
        let second = commit_file(&repo, "thing", "now a file\n", "file");
        checkout_commit(&repo, &first).unwrap();
        assert_eq!(read(&repo, "thing/inner.txt").as_deref(), Some("inner\n"));
        checkout_commit(&repo, &second).unwrap();
        assert_eq!(read(&repo, "thing").as_deref(), Some("now a file\n"));
        assert!(clean(&repo));
    }

    #[test]
    fn an_unknown_commit_is_an_error_and_nothing_moves() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let head = commit_file(&repo, "a.txt", "one\n", "first");
        assert!(checkout_commit(&repo, "0123456789abcdef0123456789abcdef01234567").is_err());
        assert!(checkout_commit(&repo, "not-a-sha").is_err());
        assert_eq!(repo.head().unwrap().target().unwrap().to_string(), head);
    }

    #[test]
    fn reset_preview_and_the_three_modes() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let first = commit_file(&repo, "a.txt", "one\n", "first");
        commit_file(&repo, "a.txt", "two\n", "second");
        commit_file(&repo, "b.txt", "b\n", "third");
        std::fs::write(repo.workdir().unwrap().join("a.txt"), "edited\n").unwrap();

        let p = reset_preview(&repo, &first).unwrap();
        assert_eq!(p.leaving, 2);
        assert_eq!(p.leaving_pushed, 0);
        assert_eq!(p.gaining, 0);
        assert_eq!(p.uncommitted, vec!["a.txt".to_string()]);
        assert!(p.branch.is_some());

        // Soft: the branch moves, the changes since stay staged.
        let tip = repo.head().unwrap().target().unwrap();
        reset_to_commit(&repo, &first, "soft").unwrap();
        assert_eq!(repo.head().unwrap().target().unwrap().to_string(), first);
        assert_eq!(read(&repo, "a.txt").as_deref(), Some("edited\n"));
        let staged = repo.statuses(None).unwrap();
        assert!(staged
            .iter()
            .any(|s| s.path() == Some("b.txt") && s.status().contains(git2::Status::INDEX_NEW)));

        // Mixed: unstaged instead.
        repo.reset(
            repo.find_commit(tip).unwrap().as_object(),
            ResetType::Soft,
            None,
        )
        .unwrap();
        reset_to_commit(&repo, &first, "mixed").unwrap();
        let st = repo.statuses(None).unwrap();
        assert!(st
            .iter()
            .any(|s| s.path() == Some("b.txt") && s.status().contains(git2::Status::WT_NEW)));

        // Hard: gone, and the edit too.
        reset_to_commit(&repo, &first, "hard").unwrap();
        assert_eq!(read(&repo, "a.txt").as_deref(), Some("one\n"));
        assert!(reset_to_commit(&repo, &first, "sideways").is_err());
    }
}
