//! Move commits to another branch (Changes › Committed › Move…): copy them
//! onto an existing branch, or a new one started where they began, and take
//! them off the current branch. It all happens in memory first, so if any
//! step would conflict — or would overwrite uncommitted changes — nothing
//! changes and the user is told why.

use std::collections::HashSet;

use git2::{build::CheckoutBuilder, Commit, Oid, Repository, Signature};
use serde::Serialize;

use super::{branch_stats, commit_actions, rebase};
use crate::error::CommitmentError;

/// How far down the branch to look for the commits to move.
const SEARCH_DEPTH: usize = 2000;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MovedCommits {
    /// How many were moved.
    pub moved: usize,
    pub branch: String,
    /// The branch was made for them.
    pub created: bool,
}

fn committer(repo: &Repository) -> Result<Signature<'static>, CommitmentError> {
    Ok(match repo.signature() {
        Ok(s) => s.to_owned(),
        Err(_) => Signature::now("Commitment", "commitment@localhost")?,
    })
}

/// Replay `commits` (oldest first) onto `onto`, in memory. None if one
/// conflicts. A commit whose change is already there is skipped.
fn replay<'r>(
    repo: &'r Repository,
    commits: &[Commit<'r>],
    onto: Commit<'r>,
    sig: &Signature,
) -> Result<Option<Commit<'r>>, CommitmentError> {
    let mut tip = onto;
    for c in commits {
        let mut index = repo.cherrypick_commit(c, &tip, 0, None)?;
        if index.has_conflicts() {
            return Ok(None);
        }
        let tree_id = index.write_tree_to(repo)?;
        if tree_id == tip.tree_id() {
            continue;
        }
        let tree = repo.find_tree(tree_id)?;
        let oid = repo.commit(
            None,
            &c.author(),
            sig,
            c.message().unwrap_or_default(),
            &tree,
            &[&tip],
        )?;
        tip = repo.find_commit(oid)?;
    }
    Ok(Some(tip))
}

fn refuse<T>(msg: impl Into<String>) -> Result<T, CommitmentError> {
    Err(CommitmentError::Refused(msg.into()))
}

/// Move `oids` (unpushed commits on the current branch) to `target`, making
/// it first when `create` (from where the oldest of them began).
pub fn move_commits(
    repo: &Repository,
    oids: &[String],
    target: &str,
    create: bool,
) -> Result<MovedCommits, CommitmentError> {
    let target = target.trim();
    if oids.is_empty() {
        return refuse("Pick at least one commit to move.");
    }
    if rebase::operation_in_progress(repo) {
        return refuse("Finish or abort what's in progress first.");
    }
    let head = repo.head()?;
    if !head.is_branch() {
        return Err(CommitmentError::DetachedHead);
    }
    let current = head.shorthand().unwrap_or_default().to_string();
    let branch_ref = head
        .name()
        .ok_or_else(|| CommitmentError::InvalidPath("HEAD has no name".into()))?
        .to_string();
    if target.is_empty() {
        return refuse("Pick a branch to move them to.");
    }
    if target == current {
        return refuse(format!("They're already on {current}."));
    }
    if create {
        if !git2::Branch::name_is_valid(target)? {
            return refuse(format!("“{target}” isn't a valid branch name."));
        }
        if repo.find_branch(target, git2::BranchType::Local).is_ok() {
            return refuse(format!("There's already a branch called {target}."));
        }
    } else {
        repo.find_branch(target, git2::BranchType::Local)
            .map_err(|_| CommitmentError::Refused(format!("There's no branch called {target}.")))?;
        if let Some((dir, _)) = branch_stats::checkouts(repo).get(target) {
            return refuse(format!(
                "{target} is checked out in another worktree ({dir}). Move them from there, or switch it to another branch first."
            ));
        }
    }

    // The branch's own line of commits, newest first, down to the oldest
    // one to move.
    let mut wanted: HashSet<Oid> = HashSet::new();
    for o in oids {
        wanted.insert(Oid::from_str(o)?);
    }
    let mut line: Vec<Commit> = Vec::new();
    let mut found = 0;
    let mut c = Some(head.peel_to_commit()?);
    while let Some(commit) = c {
        if line.len() >= SEARCH_DEPTH {
            break;
        }
        if wanted.contains(&commit.id()) {
            found += 1;
        }
        let next = commit.parent(0).ok();
        line.push(commit);
        if found == wanted.len() {
            break;
        }
        c = next;
    }
    if found < wanted.len() {
        return refuse(format!("Only commits on {current} can be moved from it."));
    }
    for commit in &line {
        if commit.parent_count() > 1 {
            return refuse(if wanted.contains(&commit.id()) {
                "A merge commit can't be moved.".to_string()
            } else {
                format!("There's a merge commit among them on {current}, so they can't be moved.")
            });
        }
    }
    for id in &wanted {
        if commit_actions::is_pushed(repo, *id)? {
            return refuse(
                "Some of them are already pushed. Only commits that aren't on the remote yet can be moved.",
            );
        }
    }
    let oldest = line.last().expect("found at least one");
    let base = oldest.parent(0).map_err(|_| {
        CommitmentError::Refused(format!("The first commit on {current} can't be moved."))
    })?;

    // Oldest first.
    let (mut moving, mut keeping): (Vec<Commit>, Vec<Commit>) =
        line.into_iter().partition(|c| wanted.contains(&c.id()));
    moving.reverse();
    keeping.reverse();

    let sig = committer(repo)?;
    let onto = if create {
        base.clone()
    } else {
        repo.find_branch(target, git2::BranchType::Local)?
            .get()
            .peel_to_commit()?
    };
    let Some(new_target) = replay(repo, &moving, onto, &sig)? else {
        return refuse(format!(
            "Moving them onto {target} would conflict. Switch to {target} and copy them there (History › Copy to branch…) to resolve it."
        ));
    };
    let Some(new_current) = replay(repo, &keeping, base, &sig)? else {
        return refuse(format!(
            "The commits left on {current} depend on the ones you're moving, so taking them off would conflict. Move those too, or move them in a rebase."
        ));
    };

    // The working tree follows the current branch. A safe checkout touches
    // only files the move changes, and refuses if one has uncommitted edits.
    let mut cb = CheckoutBuilder::new();
    cb.safe();
    if let Err(e) = repo.checkout_tree(new_current.as_object(), Some(&mut cb)) {
        if e.code() == git2::ErrorCode::Conflict {
            return refuse(
                "Uncommitted changes to files these commits touch would be overwritten. Commit or stash them first.",
            );
        }
        return Err(e.into());
    }
    repo.reference(
        &branch_ref,
        new_current.id(),
        true,
        "Commitment: move commits",
    )?;
    if create {
        repo.branch(target, &new_target, false)?;
    } else {
        repo.reference(
            &format!("refs/heads/{target}"),
            new_target.id(),
            true,
            "Commitment: move commits",
        )?;
    }
    Ok(MovedCommits {
        moved: moving.len(),
        branch: target.to_string(),
        created: create,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::branch::create_branch;
    use crate::git::test_support::{commit_file, init_repo, write_file};

    fn read(repo: &Repository, rel: &str) -> Option<String> {
        std::fs::read_to_string(repo.workdir().unwrap().join(rel)).ok()
    }
    fn tip(repo: &Repository, branch: &str) -> Oid {
        repo.find_branch(branch, git2::BranchType::Local)
            .unwrap()
            .get()
            .target()
            .unwrap()
    }
    fn summaries(repo: &Repository, branch: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut c = repo.find_commit(tip(repo, branch)).ok();
        while let Some(commit) = c {
            out.push(commit.summary().unwrap_or_default().to_string());
            c = commit.parent(0).ok();
        }
        out
    }
    fn main_name(repo: &Repository) -> String {
        repo.head().unwrap().shorthand().unwrap().to_string()
    }

    #[test]
    fn moves_the_latest_commits_to_a_new_branch() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "a\n", "a");
        commit_file(&repo, "b.txt", "b\n", "b");
        let c = commit_file(&repo, "c.txt", "c\n", "c");
        let main = main_name(&repo);
        // Something unrelated, uncommitted, stays.
        write_file(repo.workdir().unwrap(), "notes.txt", "mine\n");

        let moved = move_commits(&repo, &[c], "feature", true).unwrap();
        assert_eq!(
            moved,
            MovedCommits {
                moved: 1,
                branch: "feature".into(),
                created: true
            }
        );
        assert_eq!(summaries(&repo, &main), ["b", "a"]);
        assert_eq!(summaries(&repo, "feature"), ["c", "b", "a"]);
        assert_eq!(read(&repo, "c.txt"), None);
        assert_eq!(read(&repo, "notes.txt").as_deref(), Some("mine\n"));
        assert_eq!(main_name(&repo), main);
    }

    #[test]
    fn moves_several_commits_from_the_middle_to_an_existing_branch() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "a\n", "a");
        create_branch(&repo, "other", None).unwrap();
        let b = commit_file(&repo, "b.txt", "b\n", "b");
        commit_file(&repo, "c.txt", "c\n", "c");
        let d = commit_file(&repo, "d.txt", "d\n", "d");
        commit_file(&repo, "e.txt", "e\n", "e");
        let main = main_name(&repo);

        let moved = move_commits(&repo, &[d, b], "other", false).unwrap();
        assert_eq!(moved.moved, 2);
        assert_eq!(summaries(&repo, &main), ["e", "c", "a"]);
        assert_eq!(summaries(&repo, "other"), ["d", "b", "a"]);
        assert_eq!(read(&repo, "b.txt"), None);
        assert_eq!(read(&repo, "e.txt").as_deref(), Some("e\n"));
        // The working tree matches the branch: nothing left changed.
        let statuses = repo.statuses(None).unwrap();
        assert_eq!(statuses.len(), 0);
    }

    #[test]
    fn refuses_with_nothing_changed_when_what_stays_depends_on_what_moves() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "one\n", "a");
        let b = commit_file(&repo, "a.txt", "one\ntwo\n", "b");
        let c = commit_file(&repo, "a.txt", "one\ntwo\nthree\n", "c");
        let main = main_name(&repo);
        let err = move_commits(&repo, &[b], "feature", true).unwrap_err();
        assert!(matches!(err, CommitmentError::Refused(_)), "{err}");
        assert_eq!(tip(&repo, &main).to_string(), c);
        assert!(repo
            .find_branch("feature", git2::BranchType::Local)
            .is_err());
    }

    #[test]
    fn refuses_when_uncommitted_changes_would_be_overwritten() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "a\n", "a");
        let b = commit_file(&repo, "b.txt", "b\n", "b");
        write_file(repo.workdir().unwrap(), "b.txt", "edited\n");
        let err = move_commits(&repo, std::slice::from_ref(&b), "feature", true).unwrap_err();
        assert!(matches!(err, CommitmentError::Refused(_)), "{err}");
        assert_eq!(tip(&repo, &main_name(&repo)).to_string(), b);
        assert!(repo
            .find_branch("feature", git2::BranchType::Local)
            .is_err());
        assert_eq!(read(&repo, "b.txt").as_deref(), Some("edited\n"));
    }

    #[test]
    fn refuses_pushed_commits_the_current_branch_and_unknown_branches() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "a\n", "a");
        let b = commit_file(&repo, "b.txt", "b\n", "b");
        let main = main_name(&repo);
        for (target, create) in [(main.as_str(), false), ("nope", false), ("bad..name", true)] {
            let err = move_commits(&repo, std::slice::from_ref(&b), target, create).unwrap_err();
            assert!(
                matches!(err, CommitmentError::Refused(_)),
                "{target}: {err}"
            );
        }
        repo.reference(
            "refs/remotes/origin/main",
            Oid::from_str(&b).unwrap(),
            true,
            "test",
        )
        .unwrap();
        let err = move_commits(&repo, &[b], "feature", true).unwrap_err();
        assert!(err.to_string().contains("pushed"), "{err}");
    }
}
