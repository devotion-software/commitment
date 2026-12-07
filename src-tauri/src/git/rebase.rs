//! Interactive rebase engine.
//!
//! libgit2 has no interactive-rebase primitive, so this implements one directly:
//! given a `base` commit and a todo list (in the desired final order), each
//! commit is replayed onto a growing tip via in-memory cherry-pick
//! (`cherrypick_commit` + `write_tree_to`), supporting pick / reword / squash /
//! fixup / drop and arbitrary reordering. Nothing touches the branch ref or
//! working tree until every step succeeds, so a conflict cleanly aborts with no
//! side effects (in-rebase conflict resolution arrives in M5).

use git2::{Commit, Repository};
use serde::Deserialize;

use super::commit::commit_info;
use super::dto::CommitInfo;
use crate::error::CommitmentError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RebaseAction {
    Pick,
    Reword,
    Squash,
    Fixup,
    Drop,
}

/// One entry in a rebase todo list.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RebaseTodo {
    pub oid: String,
    pub action: RebaseAction,
    /// New message for reword, or the squash message.
    pub message: Option<String>,
}

/// Result of a completed rebase.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RebaseResult {
    pub new_tip: String,
    pub rewritten: usize,
}

fn committer(repo: &Repository) -> Result<git2::Signature<'static>, CommitmentError> {
    match repo.signature() {
        Ok(s) => Ok(s.to_owned()),
        Err(_) => Ok(git2::Signature::now("Commitment", "commitment@localhost")?),
    }
}

/// List the commits in `base..HEAD` in apply order (oldest first) — the default
/// todo list the UI presents for editing.
pub fn rebase_todo(repo: &Repository, base_oid: &str) -> Result<Vec<CommitInfo>, CommitmentError> {
    let base = git2::Oid::from_str(base_oid)?;
    let mut walk = repo.revwalk()?;
    walk.push_head()?;
    walk.hide(base)?;
    let mut commits: Vec<CommitInfo> = Vec::new();
    for oid in walk {
        let oid = oid?;
        commits.push(commit_info(&repo.find_commit(oid)?));
    }
    commits.reverse(); // oldest first
    Ok(commits)
}

/// Replay `todos` (in order) onto `base`, then move the current branch to the
/// result. Errors (without side effects) if any step conflicts.
pub fn run_rebase(
    repo: &Repository,
    base_oid: &str,
    todos: &[RebaseTodo],
) -> Result<RebaseResult, CommitmentError> {
    if todos.is_empty() {
        return Err(CommitmentError::InvalidPath("empty rebase todo".into()));
    }
    // The first *effective* (non-drop) action cannot be squash/fixup — there
    // must be a picked commit to meld into. A leading Drop before a squash/fixup
    // would otherwise re-parent the squash onto the base's parent, silently
    // rewriting the rebase base.
    match todos.iter().find(|t| t.action != RebaseAction::Drop) {
        Some(t) if matches!(t.action, RebaseAction::Squash | RebaseAction::Fixup) => {
            return Err(CommitmentError::InvalidPath(
                "the first kept commit cannot be squash/fixup — nothing to squash into".into(),
            ));
        }
        None => {
            return Err(CommitmentError::InvalidPath(
                "rebase todo drops every commit — nothing to do".into(),
            ));
        }
        _ => {}
    }

    // Capture the branch to move at the end.
    let head = repo.head()?;
    if !head.is_branch() {
        return Err(CommitmentError::DetachedHead);
    }
    let branch_ref = head
        .name()
        .ok_or_else(|| CommitmentError::InvalidPath("HEAD has no name".into()))?
        .to_string();

    let base = repo.find_commit(git2::Oid::from_str(base_oid)?)?;
    let sig = committer(repo)?;

    let mut tip: Commit = base;
    let mut rewritten = 0usize;

    for todo in todos {
        let oid = git2::Oid::from_str(&todo.oid)?;
        let commit = repo.find_commit(oid)?;

        match todo.action {
            RebaseAction::Drop => continue,
            RebaseAction::Pick | RebaseAction::Reword => {
                // A blank/whitespace-only message keeps the original (matching
                // git, which aborts a reword rather than writing an empty msg).
                let message = match &todo.message {
                    Some(m) if !m.trim().is_empty() => m.clone(),
                    _ => commit.message().unwrap_or("").to_string(),
                };
                tip = replay_onto(repo, &tip, &commit, &message, &sig)?;
                rewritten += 1;
            }
            RebaseAction::Squash | RebaseAction::Fixup => {
                // Must have a picked commit to meld into (guarded above, but be
                // defensive: never re-parent the base itself).
                if rewritten == 0 {
                    return Err(CommitmentError::InvalidPath(
                        "nothing to squash into — no commit has been picked yet".into(),
                    ));
                }
                // Meld `commit` into the current tip, replacing it in place.
                let mut index = repo.cherrypick_commit(&commit, &tip, 0, None)?;
                if index.has_conflicts() {
                    return Err(conflict_err(&commit));
                }
                let tree_id = index.write_tree_to(repo)?;
                let tree = repo.find_tree(tree_id)?;
                let parent = tip.parent(0)?;
                let message = if todo.action == RebaseAction::Fixup {
                    tip.message().unwrap_or("").to_string()
                } else {
                    let extra = todo
                        .message
                        .clone()
                        .unwrap_or_else(|| commit.message().unwrap_or("").to_string());
                    format!("{}\n\n{}", tip.message().unwrap_or(""), extra)
                };
                let new_oid =
                    repo.commit(None, &tip.author(), &sig, &message, &tree, &[&parent])?;
                tip = repo.find_commit(new_oid)?;
            }
        }
    }

    // Move the branch to the rebased tip and update the working tree.
    let new_tip = tip.id();
    // Safe checkout first: uncommitted edits to files the rebase doesn't touch
    // stay, and if one would be overwritten nothing moves.
    let mut opts = git2::build::CheckoutBuilder::new();
    opts.safe();
    repo.checkout_tree(tip.as_object(), Some(&mut opts))
        .map_err(super::branch_actions::refuse_on_conflict)?;
    let mut reference = repo.find_reference(&branch_ref)?;
    reference.set_target(new_tip, "rebase")?;

    Ok(RebaseResult {
        new_tip: new_tip.to_string(),
        rewritten,
    })
}

/// Cherry-pick `commit` onto `tip`, returning the new commit (HEAD untouched).
fn replay_onto<'a>(
    repo: &'a Repository,
    tip: &Commit,
    commit: &Commit,
    message: &str,
    sig: &git2::Signature,
) -> Result<Commit<'a>, CommitmentError> {
    let mut index = repo.cherrypick_commit(commit, tip, 0, None)?;
    if index.has_conflicts() {
        return Err(conflict_err(commit));
    }
    let tree_id = index.write_tree_to(repo)?;
    let tree = repo.find_tree(tree_id)?;
    let new_oid = repo.commit(None, &commit.author(), sig, message, &tree, &[tip])?;
    Ok(repo.find_commit(new_oid)?)
}

fn conflict_err(commit: &Commit) -> CommitmentError {
    CommitmentError::InvalidPath(format!(
        "rebase halted: conflict applying {} ({})",
        &commit.id().to_string()[..7],
        commit.summary().unwrap_or("")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::test_support::{commit_file, init_repo};

    /// Count commits in base..HEAD.
    fn count_since(repo: &Repository, base: &str) -> usize {
        let mut walk = repo.revwalk().unwrap();
        walk.push_head().unwrap();
        walk.hide(git2::Oid::from_str(base).unwrap()).unwrap();
        walk.count()
    }

    fn setup() -> (tempfile::TempDir, Repository, String, String, String) {
        let (tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let c1 = commit_file(&repo, "a.txt", "a\n", "c1 base");
        let c2 = commit_file(&repo, "b.txt", "b\n", "c2 add b");
        let c3 = commit_file(&repo, "c.txt", "c\n", "c3 add c");
        (tmp, repo, c1, c2, c3)
    }

    #[test]
    fn identity_rebase_preserves_tree() {
        let (_tmp, repo, c1, c2, c3) = setup();
        let todos = vec![
            RebaseTodo {
                oid: c2,
                action: RebaseAction::Pick,
                message: None,
            },
            RebaseTodo {
                oid: c3,
                action: RebaseAction::Pick,
                message: None,
            },
        ];
        let result = run_rebase(&repo, &c1, &todos).unwrap();
        assert_eq!(result.rewritten, 2);
        assert_eq!(count_since(&repo, &c1), 2);
        assert!(repo.workdir().unwrap().join("b.txt").exists());
        assert!(repo.workdir().unwrap().join("c.txt").exists());
    }

    #[test]
    fn rebase_keeps_uncommitted_changes() {
        let (_tmp, repo, c1, c2, c3) = setup();
        let root = repo.workdir().unwrap().to_path_buf();
        std::fs::write(root.join("a.txt"), "my edit\n").unwrap();
        let todos = vec![
            RebaseTodo {
                oid: c2,
                action: RebaseAction::Drop,
                message: None,
            },
            RebaseTodo {
                oid: c3,
                action: RebaseAction::Pick,
                message: None,
            },
        ];
        run_rebase(&repo, &c1, &todos).unwrap();
        assert!(!root.join("b.txt").exists());
        assert_eq!(
            std::fs::read_to_string(root.join("a.txt")).unwrap(),
            "my edit\n"
        );
    }

    #[test]
    fn rebase_refuses_to_overwrite_an_edited_file() {
        let (_tmp, repo, c1, c2, c3) = setup();
        let root = repo.workdir().unwrap().to_path_buf();
        let before = repo.head().unwrap().target().unwrap();
        std::fs::write(root.join("b.txt"), "my edit\n").unwrap();
        let todos = vec![
            RebaseTodo {
                oid: c2,
                action: RebaseAction::Drop,
                message: None,
            },
            RebaseTodo {
                oid: c3,
                action: RebaseAction::Pick,
                message: None,
            },
        ];
        let err = run_rebase(&repo, &c1, &todos).unwrap_err();
        assert!(matches!(err, CommitmentError::Refused(_)));
        assert_eq!(repo.head().unwrap().target().unwrap(), before);
        assert_eq!(
            std::fs::read_to_string(root.join("b.txt")).unwrap(),
            "my edit\n"
        );
    }

    #[test]
    fn drop_removes_a_commit() {
        let (_tmp, repo, c1, c2, c3) = setup();
        let todos = vec![
            RebaseTodo {
                oid: c2,
                action: RebaseAction::Drop,
                message: None,
            },
            RebaseTodo {
                oid: c3,
                action: RebaseAction::Pick,
                message: None,
            },
        ];
        run_rebase(&repo, &c1, &todos).unwrap();
        assert_eq!(count_since(&repo, &c1), 1);
        assert!(!repo.workdir().unwrap().join("b.txt").exists());
        assert!(repo.workdir().unwrap().join("c.txt").exists());
    }

    #[test]
    fn squash_melds_into_previous() {
        let (_tmp, repo, c1, c2, c3) = setup();
        let todos = vec![
            RebaseTodo {
                oid: c2,
                action: RebaseAction::Pick,
                message: None,
            },
            RebaseTodo {
                oid: c3,
                action: RebaseAction::Squash,
                message: None,
            },
        ];
        run_rebase(&repo, &c1, &todos).unwrap();
        assert_eq!(count_since(&repo, &c1), 1);
        // Both files present in the single squashed commit.
        assert!(repo.workdir().unwrap().join("b.txt").exists());
        assert!(repo.workdir().unwrap().join("c.txt").exists());
    }

    #[test]
    fn reword_changes_message() {
        let (_tmp, repo, c1, c2, c3) = setup();
        let todos = vec![
            RebaseTodo {
                oid: c2,
                action: RebaseAction::Reword,
                message: Some("c2 reworded".into()),
            },
            RebaseTodo {
                oid: c3,
                action: RebaseAction::Pick,
                message: None,
            },
        ];
        run_rebase(&repo, &c1, &todos).unwrap();
        let messages: Vec<String> = {
            let mut walk = repo.revwalk().unwrap();
            walk.push_head().unwrap();
            walk.hide(git2::Oid::from_str(&c1).unwrap()).unwrap();
            walk.map(|o| {
                repo.find_commit(o.unwrap())
                    .unwrap()
                    .summary()
                    .unwrap_or("")
                    .to_string()
            })
            .collect()
        };
        assert!(messages.contains(&"c2 reworded".to_string()));
    }

    #[test]
    fn reorder_swaps_commit_order() {
        let (_tmp, repo, c1, c2, c3) = setup();
        // Apply c3 before c2 (they touch different files → no conflict).
        let todos = vec![
            RebaseTodo {
                oid: c3,
                action: RebaseAction::Pick,
                message: None,
            },
            RebaseTodo {
                oid: c2,
                action: RebaseAction::Pick,
                message: None,
            },
        ];
        run_rebase(&repo, &c1, &todos).unwrap();
        assert_eq!(count_since(&repo, &c1), 2);
        // HEAD is now the re-applied c2.
        let head_summary = repo
            .head()
            .unwrap()
            .peel_to_commit()
            .unwrap()
            .summary()
            .unwrap()
            .to_string();
        assert_eq!(head_summary, "c2 add b");
    }

    #[test]
    fn empty_todo_errors() {
        let (_tmp, repo, c1, _c2, _c3) = setup();
        assert!(run_rebase(&repo, &c1, &[]).is_err());
    }

    #[test]
    fn drop_before_squash_is_rejected_not_corrupting_base() {
        let (_tmp, repo, c1, c2, c3) = setup();
        let head_before = repo.head().unwrap().target().unwrap();
        // Dropping c2 then squashing c3 would, without the guard, re-parent the
        // squash onto c1's parent and lose c1. It must be rejected instead.
        let todos = vec![
            RebaseTodo {
                oid: c2,
                action: RebaseAction::Drop,
                message: None,
            },
            RebaseTodo {
                oid: c3,
                action: RebaseAction::Squash,
                message: None,
            },
        ];
        let err = run_rebase(&repo, &c1, &todos).unwrap_err();
        assert!(matches!(err, CommitmentError::InvalidPath(_)));
        // HEAD is untouched — no partial corruption.
        assert_eq!(repo.head().unwrap().target().unwrap(), head_before);
    }

    #[test]
    fn all_drops_is_rejected() {
        let (_tmp, repo, c1, c2, c3) = setup();
        let todos = vec![
            RebaseTodo {
                oid: c2,
                action: RebaseAction::Drop,
                message: None,
            },
            RebaseTodo {
                oid: c3,
                action: RebaseAction::Drop,
                message: None,
            },
        ];
        assert!(run_rebase(&repo, &c1, &todos).is_err());
    }

    #[test]
    fn drop_then_pick_then_squash_works() {
        // A valid sequence: drop c2, pick c3 — c3 becomes the first kept commit.
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let c1 = commit_file(&repo, "a.txt", "a\n", "c1 base");
        let c2 = commit_file(&repo, "b.txt", "b\n", "c2");
        let c3 = commit_file(&repo, "c.txt", "c\n", "c3");
        let c4 = commit_file(&repo, "d.txt", "d\n", "c4");
        let todos = vec![
            RebaseTodo {
                oid: c2,
                action: RebaseAction::Drop,
                message: None,
            },
            RebaseTodo {
                oid: c3,
                action: RebaseAction::Pick,
                message: None,
            },
            RebaseTodo {
                oid: c4,
                action: RebaseAction::Squash,
                message: None,
            },
        ];
        run_rebase(&repo, &c1, &todos).unwrap();
        // base c1 is preserved as the parent chain.
        let mut walk = repo.revwalk().unwrap();
        walk.push_head().unwrap();
        walk.hide(git2::Oid::from_str(&c1).unwrap()).unwrap();
        // One squashed commit (c3+c4), c2 dropped.
        assert_eq!(walk.count(), 1);
        assert!(!repo.workdir().unwrap().join("b.txt").exists());
        assert!(repo.workdir().unwrap().join("c.txt").exists());
        assert!(repo.workdir().unwrap().join("d.txt").exists());
    }

    #[test]
    fn rebase_todo_lists_oldest_first() {
        let (_tmp, repo, c1, _c2, _c3) = setup();
        let todo = rebase_todo(&repo, &c1).unwrap();
        assert_eq!(todo.len(), 2);
        assert_eq!(todo[0].summary, "c2 add b");
        assert_eq!(todo[1].summary, "c3 add c");
    }
}
