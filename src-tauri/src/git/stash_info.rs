//! What the Stashes view (SPEC §6) shows about each stash: where it was made,
//! what it holds, and — by a dry run that never touches the working tree —
//! whether restoring it onto the current HEAD would conflict. Plus the
//! actions the stash module doesn't cover: switch-and-restore, make a branch
//! from a stash, and rename.

use std::collections::BTreeSet;

use git2::{build::CheckoutBuilder, BranchType, Commit, Diff, Oid, Repository, Tree};
use serde::Serialize;

use super::branch::checkout_branch;
use super::branch_actions::checkout_remote_branch;
use super::branch_stats::{ahead_behind, stash_branch};
use super::diff::build_all_file_diffs;
use super::dto::{FileDiff, FileStatus};
use super::memo::Memo;
use super::stash::{stash_apply, stash_save};
use crate::error::CommitmentError;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StashFile {
    pub path: String,
    pub status: FileStatus,
    pub additions: usize,
    pub deletions: usize,
    /// Restoring onto HEAD would conflict in this file.
    pub conflicts: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StashInfo {
    pub index: usize,
    pub oid: String,
    /// The user's message, without git's "WIP on <branch>:" / "On <branch>:".
    pub summary: String,
    /// The branch it was made on, from its message.
    pub branch: Option<String>,
    pub timestamp: i64,
    /// The commit it was made on top of.
    pub base_oid: String,
    pub base_summary: String,
    /// Commits the branch has gained since (None if the branch is gone).
    pub branch_commits_since: Option<usize>,
    /// When the branch is gone here but a remote still has it (`origin/x`):
    /// switching to it makes the local branch again.
    pub remote_branch: Option<String>,
    pub has_staged: bool,
    pub has_unstaged: bool,
    /// Untracked (new) files saved with it.
    pub new_files: usize,
    pub files: Vec<StashFile>,
    /// Files where restoring onto HEAD would conflict (dry run).
    pub conflicts: Vec<String>,
}

/// What a stash holds — its files (+/− counts), how many are new, and
/// whether it has staged / unstaged edits — fixed for a stash commit.
type StashContents = (Vec<StashFile>, usize, bool, bool);
static CONTENTS: Memo<Oid, StashContents> = Memo::new(2_000);
/// Its dry-run conflicts, fixed for (stash, HEAD's tree).
static CONFLICTS: Memo<(Oid, Oid), Vec<String>> = Memo::new(2_000);

/// Files bigger than this count as binary for the +/− counts.
const STASH_MAX_FILE_BYTES: i64 = 1024 * 1024;

fn status_of(d: git2::Delta) -> FileStatus {
    match d {
        git2::Delta::Added | git2::Delta::Untracked => FileStatus::New,
        git2::Delta::Deleted => FileStatus::Deleted,
        git2::Delta::Renamed => FileStatus::Renamed,
        _ => FileStatus::Modified,
    }
}

fn files_of(diff: &Diff, out: &mut Vec<StashFile>, force_new: bool) -> Result<(), CommitmentError> {
    for idx in 0..diff.deltas().len() {
        let Some(delta) = diff.get_delta(idx) else {
            continue;
        };
        let Some(path) = delta.new_file().path().or_else(|| delta.old_file().path()) else {
            continue;
        };
        let (additions, deletions) = match git2::Patch::from_diff(diff, idx)? {
            Some(p) => {
                let (_, a, d) = p.line_stats()?;
                (a, d)
            }
            None => (0, 0),
        };
        out.push(StashFile {
            path: path.to_string_lossy().into_owned(),
            status: if force_new {
                FileStatus::New
            } else {
                status_of(delta.status())
            },
            additions,
            deletions,
            conflicts: false,
        });
    }
    Ok(())
}

/// The stash's untracked-files commit (its third parent), if it saved any.
fn untracked_tree<'r>(stash: &Commit<'r>) -> Option<Tree<'r>> {
    stash.parent(2).ok().and_then(|c| c.tree().ok())
}

/// Files where applying `stash` onto HEAD would conflict, without touching
/// the working tree: a three-way merge of trees (base → HEAD vs base →
/// stash), plus saved new files that already exist in HEAD.
fn dry_run_conflicts(repo: &Repository, stash: &Commit) -> Result<Vec<String>, CommitmentError> {
    let Ok(head) = repo.head().and_then(|h| h.peel_to_tree()) else {
        return Ok(Vec::new());
    };
    let base = stash.parent(0)?.tree()?;
    let theirs = stash.tree()?;
    let index = repo.merge_trees(&base, &head, &theirs, None)?;
    let mut out = BTreeSet::new();
    if index.has_conflicts() {
        for c in index.conflicts()? {
            let c = c?;
            let entry = c.our.or(c.their).or(c.ancestor);
            if let Some(e) = entry {
                out.insert(String::from_utf8_lossy(&e.path).into_owned());
            }
        }
    }
    if let Some(untracked) = untracked_tree(stash) {
        untracked.walk(git2::TreeWalkMode::PreOrder, |dir, entry| {
            if entry.kind() == Some(git2::ObjectType::Blob) {
                let path = format!("{dir}{}", entry.name().unwrap_or_default());
                if head.get_path(std::path::Path::new(&path)).is_ok() {
                    out.insert(path);
                }
            }
            git2::TreeWalkResult::Ok
        })?;
    }
    Ok(out.into_iter().collect())
}

/// Everything the Stashes view shows, for every stash (newest first).
pub fn stash_overview(repo: &mut Repository) -> Result<Vec<StashInfo>, CommitmentError> {
    let mut entries = Vec::new();
    repo.stash_foreach(|index, message, oid| {
        entries.push((index, message.to_string(), *oid));
        true
    })?;
    let repo = &*repo;

    let mut out = Vec::new();
    for (index, message, oid) in entries {
        let stash = repo.find_commit(oid)?;
        let base = stash.parent(0)?;
        let (mut files, new_files, has_staged, has_unstaged) =
            CONTENTS.get_or(oid, || stash_contents(repo, &stash).unwrap_or_default());

        let summary = stash_summary(&message);
        let branch = stash_branch(&message)
            .or_else(|| desktop_marker(&message))
            .map(str::to_string);
        let branch_commits_since = branch.as_deref().and_then(|b| {
            let tip = repo
                .find_branch(b, git2::BranchType::Local)
                .ok()?
                .get()
                .target()?;
            ahead_behind(repo, tip, base.id()).map(|(ahead, _)| ahead)
        });

        let head_tree = repo
            .head()
            .and_then(|h| h.peel_to_tree())
            .map(|t| t.id())
            .unwrap_or_else(|_| Oid::zero());
        let conflicts = CONFLICTS.get_or((oid, head_tree), || {
            dry_run_conflicts(repo, &stash).unwrap_or_default()
        });
        for f in files.iter_mut() {
            f.conflicts = conflicts.contains(&f.path);
        }

        let remote_branch = match (&branch, branch_commits_since) {
            (Some(b), None) => remote_copy(repo, b),
            _ => None,
        };

        out.push(StashInfo {
            index,
            oid: oid.to_string(),
            summary,
            branch,
            timestamp: stash.time().seconds(),
            base_oid: base.id().to_string(),
            base_summary: base.summary().unwrap_or_default().to_string(),
            branch_commits_since,
            remote_branch,
            has_staged,
            has_unstaged,
            new_files,
            files,
            conflicts,
        });
    }
    Ok(out)
}

/// What to call a stash: the user's message without git's "On main:" /
/// "WIP on main: abc1234" prefix. Stashes GitHub Desktop makes carry a marker
/// in place of a message ("!!GitHub_Desktop<branch>"), which reads as words.
fn stash_summary(message: &str) -> String {
    let rest = message
        .split_once(": ")
        .map(|(_, rest)| {
            if message.starts_with("WIP on ") {
                rest.split_once(' ').map(|(_, s)| s).unwrap_or(rest)
            } else {
                rest
            }
        })
        .unwrap_or(message);
    if desktop_marker(rest).is_some() {
        return "Changes saved by GitHub Desktop".into();
    }
    rest.to_string()
}

/// The branch named in GitHub Desktop's stash marker, anywhere in a stash's
/// message ("On x: !!GitHub_Desktop<x>", or the marker alone).
fn desktop_marker(message: &str) -> Option<&str> {
    let start = message.find("!!GitHub_Desktop<")? + "!!GitHub_Desktop<".len();
    let rest = &message[start..];
    let branch = &rest[..rest.find('>')?];
    (!branch.is_empty()).then_some(branch)
}

/// A remote's copy of `branch` (`origin/x`, else another remote's), for when
/// the local branch is gone.
fn remote_copy(repo: &Repository, branch: &str) -> Option<String> {
    let remotes = repo.remotes().ok()?;
    let mut found = None;
    for remote in remotes.iter().flatten() {
        let name = format!("{remote}/{branch}");
        if repo.find_branch(&name, BranchType::Remote).is_ok() {
            if remote == "origin" {
                return Some(name);
            }
            found.get_or_insert(name);
        }
    }
    found
}

/// A stash's files, new-file count and whether it has staged / unstaged edits.
fn stash_contents(repo: &Repository, stash: &Commit) -> Result<StashContents, CommitmentError> {
    let base_tree = stash.parent(0)?.tree()?;
    let index_tree = stash.parent(1).ok().and_then(|c| c.tree().ok());
    let mut opts = git2::DiffOptions::new();
    opts.max_size(STASH_MAX_FILE_BYTES);
    let mut files = Vec::new();
    let tracked =
        repo.diff_tree_to_tree(Some(&base_tree), Some(&stash.tree()?), Some(&mut opts))?;
    files_of(&tracked, &mut files, false)?;
    let mut new_files = 0;
    if let Some(untracked) = untracked_tree(stash) {
        let mut opts = git2::DiffOptions::new();
        opts.max_size(STASH_MAX_FILE_BYTES);
        let d = repo.diff_tree_to_tree(None, Some(&untracked), Some(&mut opts))?;
        let before = files.len();
        files_of(&d, &mut files, true)?;
        new_files = files.len() - before;
    }
    let has_staged = index_tree
        .as_ref()
        .is_some_and(|t| t.id() != base_tree.id());
    let has_unstaged = index_tree
        .as_ref()
        .map(|t| t.id() != stash.tree_id())
        .unwrap_or(true);
    Ok((files, new_files, has_staged, has_unstaged))
}

/// One file's change in a stash (for the details panel's preview).
pub fn stash_file_diff(
    repo: &Repository,
    oid: &str,
    path: &str,
) -> Result<Option<FileDiff>, CommitmentError> {
    let stash = repo.find_commit(Oid::from_str(oid)?)?;
    let base = stash.parent(0)?.tree()?;
    let mut opts = git2::DiffOptions::new();
    opts.pathspec(path)
        .disable_pathspec_match(true)
        .context_lines(3);
    let d = repo.diff_tree_to_tree(Some(&base), Some(&stash.tree()?), Some(&mut opts))?;
    if let Some(f) = build_all_file_diffs(&d)?.into_iter().next() {
        return Ok(Some(f));
    }
    if let Some(untracked) = untracked_tree(&stash) {
        let mut opts = git2::DiffOptions::new();
        opts.pathspec(path).disable_pathspec_match(true);
        let d = repo.diff_tree_to_tree(None, Some(&untracked), Some(&mut opts))?;
        return Ok(build_all_file_diffs(&d)?.into_iter().next());
    }
    Ok(None)
}

/// Where the stash `oid` is in the list now. Positions shift whenever a stash
/// is made or dropped (from a terminal too), so actions name the stash by oid
/// and look its position up at the last moment.
pub(crate) fn index_of(repo: &mut Repository, oid: Oid) -> Result<usize, CommitmentError> {
    let mut found = None;
    repo.stash_foreach(|i, _, o| {
        if *o == oid {
            found = Some(i);
            false
        } else {
            true
        }
    })?;
    found.ok_or_else(|| CommitmentError::Refused("That stash no longer exists.".into()))
}

fn is_dirty(repo: &Repository) -> Result<bool, CommitmentError> {
    let mut opts = git2::StatusOptions::new();
    opts.include_untracked(true).include_ignored(false);
    Ok(!repo.statuses(Some(&mut opts))?.is_empty())
}

/// "Switch to <branch> and restore": stash the current changes (if any) so
/// nothing is lost, switch to the branch the stash was made on, then restore
/// it (keeping the stash).
pub fn stash_switch_and_restore(
    repo: &mut Repository,
    oid: &str,
    branch: &str,
) -> Result<(), CommitmentError> {
    let oid = Oid::from_str(oid)?;
    // The branch, or a remote's copy of it to make it again from.
    let remote = if repo.find_branch(branch, BranchType::Local).is_ok() {
        None
    } else {
        Some(remote_copy(repo, branch).ok_or_else(|| {
            CommitmentError::Refused(format!(
                "{branch} no longer exists, here or on a remote. Make a new branch from the stash instead."
            ))
        })?)
    };
    if is_dirty(repo)? {
        let current = repo
            .head()
            .ok()
            .and_then(|h| h.shorthand().map(str::to_string))
            .unwrap_or_else(|| "HEAD".into());
        stash_save(
            repo,
            Some(&format!(
                "Changes on {current} before switching to {branch}"
            )),
            true,
        )?;
    }
    match remote {
        None => checkout_branch(repo, branch)?,
        Some(remote) => {
            checkout_remote_branch(repo, &remote)?;
        }
    }
    let index = index_of(repo, oid)?;
    stash_apply(repo, index)
}

/// "Make a new branch from it" (`git stash branch`): a branch at the commit
/// the stash was made on, checked out, with the stash restored — and dropped
/// once it applies cleanly.
pub fn stash_to_branch(
    repo: &mut Repository,
    oid: &str,
    name: &str,
) -> Result<(), CommitmentError> {
    let oid = Oid::from_str(oid)?;
    if is_dirty(repo)? {
        return Err(CommitmentError::Refused(
            "Commit or stash your current changes first, so they don't mix with this stash.".into(),
        ));
    }
    {
        let base = repo.find_commit(oid)?.parent(0)?;
        repo.branch(name, &base, false)?;
        let tree = base.tree()?;
        let mut co = CheckoutBuilder::new();
        co.safe();
        repo.checkout_tree(tree.as_object(), Some(&mut co))?;
    }
    repo.set_head(&format!("refs/heads/{name}"))?;
    let index = index_of(repo, oid)?;
    stash_apply(repo, index)?;
    repo.stash_drop(index)?;
    Ok(())
}

/// Rename a stash: rewrite its reflog entry's message, keeping the order.
pub fn stash_rename(
    repo: &mut Repository,
    oid: &str,
    message: &str,
) -> Result<(), CommitmentError> {
    let oid = Oid::from_str(oid)?;
    let mut reflog = repo.reflog("refs/stash")?;
    let entries: Vec<(Oid, git2::Signature<'static>, String)> = reflog
        .iter()
        .map(|e| {
            let msg = e.message().unwrap_or_default().to_string();
            (e.id_new(), e.committer().to_owned(), msg)
        })
        .collect();
    let Some(pos) = entries.iter().position(|e| e.0 == oid) else {
        return Err(CommitmentError::Refused(
            "That stash no longer exists.".into(),
        ));
    };
    let branch = stash_branch(&entries[pos].2)
        .unwrap_or("(no branch)")
        .to_string();
    while !reflog.is_empty() {
        reflog.remove(0, false)?;
    }
    for (i, (id, sig, msg)) in entries.iter().enumerate().rev() {
        let msg = if i == pos {
            format!("On {branch}: {message}")
        } else {
            msg.clone()
        };
        reflog.append(*id, sig, Some(&msg))?;
    }
    reflog.write()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::branch::create_branch;
    use crate::git::stash::stash_list;
    use crate::git::status::current_branch;
    use crate::git::test_support::{commit_file, init_repo, write_file};

    fn setup() -> (tempfile::TempDir, Repository, String) {
        let (tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "one\ntwo\nthree\n", "init");
        let main = current_branch(&repo).unwrap().0.unwrap();
        (tmp, repo, main)
    }

    #[test]
    fn github_desktop_stashes_read_as_words() {
        assert_eq!(
            stash_summary("On feature/x: !!GitHub_Desktop<feature/x>"),
            "Changes saved by GitHub Desktop"
        );
        assert_eq!(
            desktop_marker("!!GitHub_Desktop<feature/x>"),
            Some("feature/x")
        );
        assert_eq!(stash_summary("On main: try a thing"), "try a thing");
        assert_eq!(stash_summary("WIP on main: abc1234 subject"), "subject");
        assert_eq!(desktop_marker("On main: try a thing"), None);
    }

    #[test]
    fn switches_to_a_branch_only_a_remote_still_has() {
        let (_tmp, mut repo, main) = setup();
        let dir = repo.workdir().unwrap().to_path_buf();
        create_branch(&repo, "feature", None).unwrap();
        checkout_branch(&repo, "feature").unwrap();
        write_file(&dir, "a.txt", "one\nTWO\nthree\n");
        stash_save(&mut repo, Some("wip"), true).unwrap();
        checkout_branch(&repo, &main).unwrap();
        // Only origin/feature is left.
        let tip = repo.head().unwrap().peel_to_commit().unwrap().id();
        repo.reference("refs/remotes/origin/feature", tip, true, "test")
            .unwrap();
        repo.remote("origin", "https://example.com/r.git").unwrap();
        repo.find_branch("feature", BranchType::Local)
            .unwrap()
            .delete()
            .unwrap();

        let s = &stash_overview(&mut repo).unwrap()[0];
        assert_eq!(s.branch.as_deref(), Some("feature"));
        assert_eq!(s.branch_commits_since, None);
        assert_eq!(s.remote_branch.as_deref(), Some("origin/feature"));

        let oid = s.oid.clone();
        stash_switch_and_restore(&mut repo, &oid, "feature").unwrap();
        assert_eq!(current_branch(&repo).unwrap().0.as_deref(), Some("feature"));
        let text = std::fs::read_to_string(dir.join("a.txt")).unwrap();
        assert!(text.contains("TWO"));
    }

    #[test]
    fn overview_describes_a_clean_stash() {
        let (_tmp, mut repo, main) = setup();
        let dir = repo.workdir().unwrap().to_path_buf();
        write_file(&dir, "a.txt", "one\nTWO\nthree\n");
        write_file(&dir, "new.txt", "x\n");
        stash_save(&mut repo, Some("try a thing"), true).unwrap();

        let list = stash_overview(&mut repo).unwrap();
        assert_eq!(list.len(), 1);
        let s = &list[0];
        assert_eq!(s.summary, "try a thing");
        assert_eq!(s.branch.as_deref(), Some(main.as_str()));
        assert_eq!(s.base_summary, "init");
        assert_eq!(s.new_files, 1);
        assert!(s.has_unstaged);
        assert!(s.conflicts.is_empty());
        let a = s.files.iter().find(|f| f.path == "a.txt").unwrap();
        assert_eq!((a.additions, a.deletions), (1, 1));
        assert!(s
            .files
            .iter()
            .any(|f| f.path == "new.txt" && f.status == FileStatus::New));
        assert_eq!(s.branch_commits_since, Some(0));
    }

    #[test]
    fn dry_run_finds_conflicts_without_touching_the_tree() {
        let (_tmp, mut repo, _main) = setup();
        let dir = repo.workdir().unwrap().to_path_buf();
        write_file(&dir, "a.txt", "one\nstash\nthree\n");
        stash_save(&mut repo, None, false).unwrap();
        // HEAD changes the same line after the stash was made.
        commit_file(&repo, "a.txt", "one\nhead\nthree\n", "later");

        let s = &stash_overview(&mut repo).unwrap()[0];
        assert_eq!(s.conflicts, vec!["a.txt".to_string()]);
        assert!(s.files[0].conflicts);
        assert_eq!(s.branch_commits_since, Some(1));
        // Nothing was applied.
        assert_eq!(
            std::fs::read_to_string(dir.join("a.txt")).unwrap(),
            "one\nhead\nthree\n"
        );
    }

    #[test]
    fn switch_and_restore_keeps_current_changes_in_a_stash() {
        let (_tmp, mut repo, main) = setup();
        let dir = repo.workdir().unwrap().to_path_buf();
        create_branch(&repo, "spike", None).unwrap();
        checkout_branch(&repo, "spike").unwrap();
        write_file(&dir, "s.txt", "spike work\n");
        let oid = stash_save(&mut repo, Some("spike work"), true).unwrap();
        checkout_branch(&repo, &main).unwrap();
        write_file(&dir, "a.txt", "one\nmain edit\nthree\n");

        stash_switch_and_restore(&mut repo, &oid, "spike").unwrap();
        assert_eq!(current_branch(&repo).unwrap().0.unwrap(), "spike");
        assert!(dir.join("s.txt").exists());
        // The main edit was put aside, not lost.
        let list = stash_list(&mut repo).unwrap();
        assert!(list
            .iter()
            .any(|e| e.message.contains("before switching to spike")));
    }

    #[test]
    fn stash_to_branch_restores_and_drops() {
        let (_tmp, mut repo, _main) = setup();
        let dir = repo.workdir().unwrap().to_path_buf();
        write_file(&dir, "a.txt", "one\nidea\nthree\n");
        let oid = stash_save(&mut repo, Some("idea"), false).unwrap();
        stash_to_branch(&mut repo, &oid, "idea").unwrap();
        assert_eq!(current_branch(&repo).unwrap().0.unwrap(), "idea");
        assert_eq!(
            std::fs::read_to_string(dir.join("a.txt")).unwrap(),
            "one\nidea\nthree\n"
        );
        assert!(stash_list(&mut repo).unwrap().is_empty());
    }

    #[test]
    fn rename_changes_the_message_and_keeps_the_order() {
        let (_tmp, mut repo, main) = setup();
        let dir = repo.workdir().unwrap().to_path_buf();
        write_file(&dir, "a.txt", "1\n");
        let older = stash_save(&mut repo, Some("older"), false).unwrap();
        write_file(&dir, "a.txt", "2\n");
        stash_save(&mut repo, Some("newer"), false).unwrap();
        stash_rename(&mut repo, &older, "renamed").unwrap();
        let list = stash_list(&mut repo).unwrap();
        assert_eq!(list.len(), 2);
        assert!(list[0].message.ends_with("newer"));
        assert_eq!(list[1].message, format!("On {main}: renamed"));
        assert_eq!(list[1].oid, older);
    }
}
