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
use serde::{Deserialize, Serialize};

use super::commit::commit_info;
use super::dto::CommitInfo;
use crate::error::CommitmentError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RebaseAction {
    Pick,
    Reword,
    Squash,
    Fixup,
    Drop,
    /// Stop with this commit's changes applied but not yet committed, to
    /// change them; Continue commits them (with its message) and goes on.
    Edit,
}

/// One entry in a rebase todo list.
#[derive(Debug, Clone, Serialize, Deserialize)]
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
    /// Stopped on a conflict, waiting for it to be resolved.
    pub paused: Option<RebaseProgress>,
}

fn committer(repo: &Repository) -> Result<git2::Signature<'static>, CommitmentError> {
    super::commit::user_signature(repo)
}

/// The commit `rev` names: a commit id, or a branch / ref (`refs/heads/main`,
/// `origin/main`), so a rebase can go onto another branch's tip.
fn resolve(repo: &Repository, rev: &str) -> Result<git2::Oid, CommitmentError> {
    if let Ok(oid) = git2::Oid::from_str(rev) {
        if rev.len() == 40 {
            return Ok(oid);
        }
    }
    Ok(repo.revparse_single(rev)?.peel_to_commit()?.id())
}

/// List the commits in `base..HEAD` in apply order (oldest first) — the default
/// todo list the UI presents for editing. With a branch as `base`, these are
/// the commits on HEAD that branch doesn't have: what a rebase onto it moves.
pub fn rebase_todo(repo: &Repository, base_oid: &str) -> Result<Vec<CommitInfo>, CommitmentError> {
    let base = resolve(repo, base_oid)?;
    let mut walk = repo.revwalk()?;
    walk.push_head()?;
    walk.hide(base)?;
    let mut commits: Vec<CommitInfo> = Vec::new();
    for oid in walk {
        let commit = repo.find_commit(oid?)?;
        // Like `git rebase`: merge commits aren't replayed, the commits they
        // brought in are (the history comes out straight).
        if commit.parent_count() > 1 {
            continue;
        }
        commits.push(commit_info(&commit));
    }
    commits.reverse(); // oldest first
    Ok(commits)
}

/// Replay `todos` (in order) onto `base`, then move the current branch to the
/// result. Nothing moves until every step has applied; if a step conflicts the
/// rebase *pauses* instead (see [`PausedRebase`]): the conflicting commit is
/// applied to the working tree with conflict markers for the resolver, and
/// [`continue_rebase`] / [`abort_rebase`] finish or undo it. With uncommitted
/// changes there's nowhere safe to put the markers, so a conflict then stops
/// the rebase with nothing changed, as before.
pub fn run_rebase(
    repo: &Repository,
    base_oid: &str,
    todos: &[RebaseTodo],
) -> Result<RebaseResult, CommitmentError> {
    if todos.is_empty() {
        return Err(CommitmentError::InvalidPath("empty rebase todo".into()));
    }
    if paused(repo).is_some() {
        return Err(CommitmentError::Refused(
            "A rebase is already paused. Continue or abort it first.".into(),
        ));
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

    // An Edit stop needs somewhere clean to put the commit's changes.
    if todos.iter().any(|t| t.action == RebaseAction::Edit) && has_uncommitted_changes(repo) {
        return Err(CommitmentError::Refused(
            "Commit or stash your uncommitted changes first: a commit to edit is put back in your files."
                .into(),
        ));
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
    let orig_head = head.peel_to_commit()?.id();

    let base = repo.find_commit(resolve(repo, base_oid)?)?;
    let sig = committer(repo)?;

    match replay(repo, base, todos, 0, &sig)? {
        Replayed::Done { tip, rewritten } => {
            // Move the branch to the rebased tip and update the working tree.
            // Safe checkout first: uncommitted edits to files the rebase
            // doesn't touch stay, and if one would be overwritten nothing moves.
            let new_tip = tip.id();
            let mut opts = git2::build::CheckoutBuilder::new();
            opts.safe();
            repo.checkout_tree(tip.as_object(), Some(&mut opts))
                .map_err(super::branch_actions::refuse_on_conflict)?;
            let mut reference = repo.find_reference(&branch_ref)?;
            reference.set_target(new_tip, "rebase")?;
            Ok(RebaseResult {
                new_tip: new_tip.to_string(),
                rewritten,
                paused: None,
            })
        }
        Replayed::Conflict { tip, at, rewritten } => {
            if has_uncommitted_changes(repo) {
                return Err(CommitmentError::InvalidPath(format!(
                    "{} Commit or stash your uncommitted changes, then rebase again to resolve it.",
                    conflict_err(&repo.find_commit(git2::Oid::from_str(&todos[at].oid)?)?)
                )));
            }
            let state = PausedRebase {
                branch_ref,
                orig_head: orig_head.to_string(),
                onto: base_oid.to_string(),
                todos: todos.to_vec(),
                at,
                rewritten,
            };
            pause(repo, &tip, &state)?;
            Ok(RebaseResult {
                new_tip: tip.id().to_string(),
                rewritten,
                paused: Some(progress(repo, &state)?),
            })
        }
    }
}

/// How a replay ended: every step applied, or stopped by a conflict at `at`
/// with `tip` being everything applied before it.
enum Replayed<'a> {
    Done {
        tip: Commit<'a>,
        rewritten: usize,
    },
    Conflict {
        tip: Commit<'a>,
        at: usize,
        rewritten: usize,
    },
}

/// Apply `todos[from..]` onto `tip` in memory (no refs, index or files touched).
fn replay<'a>(
    repo: &'a Repository,
    mut tip: Commit<'a>,
    todos: &[RebaseTodo],
    from: usize,
    sig: &git2::Signature,
) -> Result<Replayed<'a>, CommitmentError> {
    let mut rewritten = todos[..from]
        .iter()
        .filter(|t| {
            matches!(
                t.action,
                RebaseAction::Pick | RebaseAction::Reword | RebaseAction::Edit
            )
        })
        .count();
    for (i, todo) in todos.iter().enumerate().skip(from) {
        let oid = git2::Oid::from_str(&todo.oid)?;
        let commit = repo.find_commit(oid)?;

        match todo.action {
            RebaseAction::Drop => continue,
            // Stop here: `pause` applies it to the files, like a conflict.
            RebaseAction::Edit => {
                return Ok(Replayed::Conflict {
                    tip,
                    at: i,
                    rewritten,
                })
            }
            RebaseAction::Pick | RebaseAction::Reword => {
                let mut index = repo.cherrypick_commit(&commit, &tip, mainline(&commit), None)?;
                if index.has_conflicts() {
                    return Ok(Replayed::Conflict {
                        tip,
                        at: i,
                        rewritten,
                    });
                }
                let tree = repo.find_tree(index.write_tree_to(repo)?)?;
                // Its change is already there (upstream has it): like git,
                // drop it rather than make an empty commit. One that was
                // empty to begin with is kept.
                if tree.id() == tip.tree_id() && !was_empty(&commit) {
                    continue;
                }
                let message = pick_message(todo, &commit);
                let new_oid = super::signing::write_commit(
                    repo,
                    None,
                    &commit.author(),
                    sig,
                    &message,
                    &tree,
                    &[&tip],
                )?;
                tip = repo.find_commit(new_oid)?;
                rewritten += 1;
            }
            RebaseAction::Squash | RebaseAction::Fixup => {
                // Must have a picked commit to meld into (guarded by the
                // caller, but be defensive: never re-parent the base itself).
                if rewritten == 0 {
                    return Err(CommitmentError::InvalidPath(
                        "nothing to squash into — no commit has been picked yet".into(),
                    ));
                }
                // Meld `commit` into the current tip, replacing it in place.
                let mut index = repo.cherrypick_commit(&commit, &tip, mainline(&commit), None)?;
                if index.has_conflicts() {
                    return Ok(Replayed::Conflict {
                        tip,
                        at: i,
                        rewritten,
                    });
                }
                let tree = repo.find_tree(index.write_tree_to(repo)?)?;
                tip = meld(repo, &tip, &commit, todo, &tree, sig)?;
            }
        }
    }
    Ok(Replayed::Done { tip, rewritten })
}

/// Which parent a commit's change is taken against: the first for a merge
/// (its change relative to the branch it was merged into), none otherwise.
fn mainline(commit: &Commit) -> u32 {
    if commit.parent_count() > 1 {
        1
    } else {
        0
    }
}

/// A commit that changed nothing (made with `--allow-empty`).
fn was_empty(commit: &Commit) -> bool {
    match commit.parent(0) {
        Ok(p) => p.tree_id() == commit.tree_id(),
        Err(_) => commit.tree().map(|t| t.is_empty()).unwrap_or(false),
    }
}

/// A pick / reword's message: a blank/whitespace-only reword keeps the
/// original (matching git, which aborts a reword rather than writing an empty
/// message).
fn pick_message(todo: &RebaseTodo, commit: &Commit) -> String {
    match &todo.message {
        Some(m) if !m.trim().is_empty() => m.clone(),
        _ => commit.message().unwrap_or("").to_string(),
    }
}

/// Squash / fixup `commit` into `tip` with `tree`: a commit replacing `tip`.
fn meld<'a>(
    repo: &'a Repository,
    tip: &Commit<'a>,
    commit: &Commit,
    todo: &RebaseTodo,
    tree: &git2::Tree,
    sig: &git2::Signature,
) -> Result<Commit<'a>, CommitmentError> {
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
        super::signing::write_commit(repo, None, &tip.author(), sig, &message, tree, &[&parent])?;
    Ok(repo.find_commit(new_oid)?)
}

// ── Pausing on a conflict ────────────────────────────────────────────────────

/// A rebase stopped on a conflict, saved in the git folder so it survives a
/// restart. HEAD is detached at the commits replayed so far, and the
/// conflicting commit (`todos[at]`) is applied to the index and working tree
/// with conflict markers. The branch itself hasn't moved.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PausedRebase {
    /// The branch being rebased (`refs/heads/…`).
    pub branch_ref: String,
    /// Where it pointed before, for Abort.
    pub orig_head: String,
    /// What it's being rebased onto, as given (a branch ref or commit id).
    pub onto: String,
    pub todos: Vec<RebaseTodo>,
    /// The step that conflicted.
    pub at: usize,
    /// Commits replayed before it.
    pub rewritten: usize,
}

/// Where a paused rebase stands, for the conflict banner.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RebaseProgress {
    /// The branch being rebased, e.g. `feature/x`.
    pub branch: String,
    /// What it's going onto, e.g. `origin/main` (or a short commit id).
    pub onto: String,
    /// The step that stopped (1-based) and how many there are (drops excluded).
    pub step: usize,
    pub steps: usize,
    pub commit: String,
    pub summary: String,
    /// Stopped to edit this commit (an Edit step), not on a conflict.
    pub editing: bool,
}

const STATE_FILE: &str = "commitment-rebase.json";

fn state_path(repo: &Repository) -> std::path::PathBuf {
    repo.path().join(STATE_FILE)
}

/// Whether a merge, rebase (git's or a paused one of ours), cherry-pick or
/// revert is under way: checking out or rewriting commits would strand it.
pub fn operation_in_progress(repo: &Repository) -> bool {
    repo.state() != git2::RepositoryState::Clean || paused(repo).is_some()
}

/// The paused rebase, if there is one.
pub fn paused(repo: &Repository) -> Option<PausedRebase> {
    let raw = std::fs::read_to_string(state_path(repo)).ok()?;
    serde_json::from_str(&raw).ok()
}

pub fn progress(
    repo: &Repository,
    state: &PausedRebase,
) -> Result<RebaseProgress, CommitmentError> {
    let commit = repo.find_commit(git2::Oid::from_str(&state.todos[state.at].oid)?)?;
    let kept = |t: &&RebaseTodo| t.action != RebaseAction::Drop;
    let onto = state
        .onto
        .strip_prefix("refs/heads/")
        .or_else(|| state.onto.strip_prefix("refs/remotes/"))
        .map(str::to_string)
        .unwrap_or_else(|| state.onto.chars().take(7).collect());
    Ok(RebaseProgress {
        branch: state
            .branch_ref
            .strip_prefix("refs/heads/")
            .unwrap_or(&state.branch_ref)
            .to_string(),
        onto,
        step: state.todos[..=state.at].iter().filter(kept).count(),
        steps: state.todos.iter().filter(kept).count(),
        commit: commit.id().to_string()[..7].to_string(),
        summary: commit.summary().unwrap_or("").to_string(),
        editing: state.todos[state.at].action == RebaseAction::Edit
            && !repo.index().map(|i| i.has_conflicts()).unwrap_or(false),
    })
}

/// Tracked files with changes (untracked ones don't count: they're left be).
fn has_uncommitted_changes(repo: &Repository) -> bool {
    let mut opts = git2::StatusOptions::new();
    opts.include_untracked(false).include_ignored(false);
    repo.statuses(Some(&mut opts))
        .map(|s| !s.is_empty())
        .unwrap_or(true)
}

/// Stop at `tip` with `state.todos[state.at]` applied with conflict markers,
/// and save the state. Requires a clean working tree.
fn pause(repo: &Repository, tip: &Commit, state: &PausedRebase) -> Result<(), CommitmentError> {
    let commit = repo.find_commit(git2::Oid::from_str(&state.todos[state.at].oid)?)?;
    let mut opts = git2::build::CheckoutBuilder::new();
    opts.safe();
    repo.checkout_tree(tip.as_object(), Some(&mut opts))
        .map_err(super::branch_actions::refuse_on_conflict)?;
    repo.set_head_detached(tip.id())?;
    // Apply the commit to the index and files, conflicts and all; git's own
    // cherry-pick bookkeeping is cleared (this rebase keeps its own).
    let mut pick = git2::CherrypickOptions::new();
    pick.mainline(mainline(&commit));
    let mut co = git2::build::CheckoutBuilder::new();
    co.allow_conflicts(true).conflict_style_merge(true);
    pick.checkout_builder(co);
    repo.cherrypick(&commit, Some(&mut pick))?;
    repo.cleanup_state()?;
    let json = serde_json::to_string_pretty(state)
        .map_err(|e| CommitmentError::InvalidPath(e.to_string()))?;
    std::fs::write(state_path(repo), json).map_err(CommitmentError::Io)?;
    Ok(())
}

/// Finish the conflicted step with what's staged (every conflict resolved),
/// then replay the rest. Pauses again on the next conflict; otherwise moves
/// the branch to the result and checks it out. Returns the new tip.
pub fn continue_rebase(repo: &Repository) -> Result<RebaseResult, CommitmentError> {
    let mut state =
        paused(repo).ok_or_else(|| CommitmentError::InvalidPath("no rebase is paused".into()))?;
    let mut index = repo.index()?;
    index.read(false)?;
    if index.has_conflicts() {
        return Err(CommitmentError::InvalidPath(
            "resolve all conflicts before continuing".into(),
        ));
    }
    // Stopped to edit: what's in the files now is the commit (edited in any
    // app, staged or not), like `git add -A`.
    if state.todos[state.at].action == RebaseAction::Edit {
        index.add_all(["*"].iter(), git2::IndexAddOption::DEFAULT, None)?;
        index.update_all(["*"].iter(), None)?;
        index.write()?;
    }
    let sig = committer(repo)?;
    let tree = repo.find_tree(index.write_tree()?)?;
    let head = repo.head()?.peel_to_commit()?;
    let todo = state.todos[state.at].clone();
    let commit = repo.find_commit(git2::Oid::from_str(&todo.oid)?)?;

    let mut rewritten = state.rewritten;
    let tip = match todo.action {
        // Resolved to nothing new: like git, the commit is dropped.
        _ if tree.id() == head.tree_id() && todo.action != RebaseAction::Fixup => head,
        RebaseAction::Pick | RebaseAction::Reword | RebaseAction::Edit => {
            let message = pick_message(&todo, &commit);
            let oid = super::signing::write_commit(
                repo,
                None,
                &commit.author(),
                &sig,
                &message,
                &tree,
                &[&head],
            )?;
            rewritten += 1;
            repo.find_commit(oid)?
        }
        RebaseAction::Squash | RebaseAction::Fixup => {
            meld(repo, &head, &commit, &todo, &tree, &sig)?
        }
        RebaseAction::Drop => head,
    };
    repo.set_head_detached(tip.id())?;
    state.rewritten = rewritten;

    match replay(repo, tip, &state.todos, state.at + 1, &sig)? {
        Replayed::Done { tip, rewritten } => {
            // The working tree holds the resolved step; bring it to the tip,
            // then put the branch there and back on it.
            let mut opts = git2::build::CheckoutBuilder::new();
            opts.safe();
            repo.checkout_tree(tip.as_object(), Some(&mut opts))
                .map_err(super::branch_actions::refuse_on_conflict)?;
            let mut reference = repo.find_reference(&state.branch_ref)?;
            reference.set_target(tip.id(), "rebase: finished")?;
            repo.set_head(&state.branch_ref)?;
            let _ = std::fs::remove_file(state_path(repo));
            Ok(RebaseResult {
                new_tip: tip.id().to_string(),
                rewritten,
                paused: None,
            })
        }
        Replayed::Conflict { tip, at, rewritten } => {
            state.at = at;
            state.rewritten = rewritten;
            pause(repo, &tip, &state)?;
            Ok(RebaseResult {
                new_tip: tip.id().to_string(),
                rewritten,
                paused: Some(progress(repo, &state)?),
            })
        }
    }
}

/// Undo a paused rebase: back on the branch, exactly as it was (the branch
/// never moved), with the conflict work thrown away.
pub fn abort_rebase(repo: &Repository) -> Result<(), CommitmentError> {
    let state =
        paused(repo).ok_or_else(|| CommitmentError::InvalidPath("no rebase is paused".into()))?;
    let orig = repo.find_commit(git2::Oid::from_str(&state.orig_head)?)?;
    repo.set_head(&state.branch_ref)?;
    repo.reset(orig.as_object(), git2::ResetType::Hard, None)?;
    let _ = repo.cleanup_state();
    let _ = std::fs::remove_file(state_path(repo));
    Ok(())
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
    fn edit_stops_with_the_commit_in_the_files_and_continue_keeps_the_change() {
        let (_tmp, repo, c1, c2, c3) = setup();
        let todos = vec![
            RebaseTodo {
                oid: c2.clone(),
                action: RebaseAction::Edit,
                message: None,
            },
            RebaseTodo {
                oid: c3,
                action: RebaseAction::Pick,
                message: None,
            },
        ];
        let out = run_rebase(&repo, &c1, &todos).unwrap();
        let p = out.paused.expect("stopped to edit");
        assert!(p.editing);
        assert_eq!(p.step, 1);
        let dir = repo.workdir().unwrap().to_path_buf();
        // Its change is in the files, uncommitted; the next isn't there yet.
        assert!(dir.join("b.txt").exists());
        assert!(!dir.join("c.txt").exists());
        // Edited in another app, not staged; and a new file.
        std::fs::write(dir.join("b.txt"), "edited\n").unwrap();
        std::fs::write(dir.join("new.txt"), "new\n").unwrap();

        let done = continue_rebase(&repo).unwrap();
        assert!(done.paused.is_none());
        assert_eq!(count_since(&repo, &c1), 2);
        assert_eq!(
            std::fs::read_to_string(dir.join("b.txt")).unwrap(),
            "edited\n"
        );
        assert!(dir.join("c.txt").exists());
        assert!(paused(&repo).is_none());
        let edited = repo
            .head()
            .unwrap()
            .peel_to_commit()
            .unwrap()
            .parent(0)
            .unwrap();
        let tree = edited.tree().unwrap();
        assert!(tree.get_name("new.txt").is_some());
        let blob = repo
            .find_blob(tree.get_name("b.txt").unwrap().id())
            .unwrap();
        assert_eq!(blob.content(), b"edited\n");
        assert!(repo.statuses(None).unwrap().is_empty());
    }

    #[test]
    fn edit_is_refused_with_uncommitted_changes() {
        let (_tmp, repo, c1, c2, _c3) = setup();
        std::fs::write(repo.workdir().unwrap().join("a.txt"), "dirty\n").unwrap();
        let todos = vec![RebaseTodo {
            oid: c2,
            action: RebaseAction::Edit,
            message: None,
        }];
        assert!(run_rebase(&repo, &c1, &todos).is_err());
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
    fn rebases_onto_another_branch_by_name() {
        let (_tmp, repo, c1, _c2, _c3) = setup();
        let main_ref = repo.head().unwrap().name().unwrap().to_string();
        // "other" starts at c1 and gets a commit of its own.
        let c1_commit = repo.find_commit(git2::Oid::from_str(&c1).unwrap()).unwrap();
        repo.branch("other", &c1_commit, false).unwrap();
        repo.set_head("refs/heads/other").unwrap();
        repo.checkout_head(Some(git2::build::CheckoutBuilder::new().force()))
            .unwrap();
        let other_tip = commit_file(&repo, "o.txt", "o\n", "on other");
        repo.set_head(&main_ref).unwrap();
        repo.checkout_head(Some(git2::build::CheckoutBuilder::new().force()))
            .unwrap();

        // The commits main has that other doesn't: c2 and c3.
        let todo = rebase_todo(&repo, "refs/heads/other").unwrap();
        assert_eq!(todo.len(), 2);
        let todos: Vec<RebaseTodo> = todo
            .iter()
            .map(|c| RebaseTodo {
                oid: c.oid.clone(),
                action: RebaseAction::Pick,
                message: None,
            })
            .collect();
        run_rebase(&repo, "refs/heads/other", &todos).unwrap();
        let head = repo.head().unwrap().peel_to_commit().unwrap();
        let other = git2::Oid::from_str(&other_tip).unwrap();
        assert_eq!(head.parent(0).unwrap().parent_id(0).unwrap(), other);
        assert!(head.tree().unwrap().get_name("o.txt").is_some());
        assert_eq!(count_since(&repo, &other_tip), 2);
    }

    #[test]
    fn a_pick_already_upstream_is_dropped_and_merges_are_left_out_of_the_todo() {
        let (_tmp, repo, c1, _c2, _c3) = setup();
        let main_ref = repo.head().unwrap().name().unwrap().to_string();
        let main_tip = repo.head().unwrap().peel_to_commit().unwrap();
        // "other" starts at c1 and already has c2's change (b.txt).
        let c1_commit = repo.find_commit(git2::Oid::from_str(&c1).unwrap()).unwrap();
        repo.branch("other", &c1_commit, false).unwrap();
        repo.set_head("refs/heads/other").unwrap();
        repo.checkout_head(Some(git2::build::CheckoutBuilder::new().force()))
            .unwrap();
        let c2_blob = main_tip.tree().unwrap().get_name("b.txt").unwrap().id();
        let content = repo.find_blob(c2_blob).unwrap().content().to_vec();
        let other_tip = commit_file(
            &repo,
            "b.txt",
            std::str::from_utf8(&content).unwrap(),
            "same as c2",
        );
        // ...and a merge commit of its own, which a todo of it leaves out.
        let side = commit_file(&repo, "s.txt", "s\n", "side");
        let side = repo
            .find_commit(git2::Oid::from_str(&side).unwrap())
            .unwrap();
        let back = repo
            .find_commit(git2::Oid::from_str(&other_tip).unwrap())
            .unwrap();
        let sig = git2::Signature::now("t", "t@example.com").unwrap();
        let merge = repo
            .commit(
                None,
                &sig,
                &sig,
                "merge",
                &side.tree().unwrap(),
                &[&back, &side],
            )
            .unwrap();
        let listed = rebase_todo(&repo, &c1).unwrap();
        assert!(listed.iter().all(|c| c.oid != merge.to_string()));
        repo.set_head(&main_ref).unwrap();
        repo.checkout_head(Some(git2::build::CheckoutBuilder::new().force()))
            .unwrap();

        let todos: Vec<RebaseTodo> = rebase_todo(&repo, "refs/heads/other")
            .unwrap()
            .iter()
            .map(|c| RebaseTodo {
                oid: c.oid.clone(),
                action: RebaseAction::Pick,
                message: None,
            })
            .collect();
        assert_eq!(todos.len(), 2);
        run_rebase(&repo, "refs/heads/other", &todos).unwrap();
        // c3 is replayed; c2's change was already on other, so it's gone.
        assert_eq!(count_since(&repo, &merge.to_string()), 1);
        let head = repo.head().unwrap().peel_to_commit().unwrap();
        assert_ne!(head.tree_id(), head.parent(0).unwrap().tree_id());
    }

    /// main: c1 (a.txt "a"), c2 (a.txt "ours"), c3 (b.txt). other: c1 then
    /// a.txt "theirs". Rebasing main onto other conflicts on c2.
    fn conflicting() -> (tempfile::TempDir, Repository, String, Vec<RebaseTodo>) {
        let (tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let c1 = commit_file(&repo, "a.txt", "a\n", "c1");
        let main_ref = repo.head().unwrap().name().unwrap().to_string();
        {
            let c1c = repo.find_commit(git2::Oid::from_str(&c1).unwrap()).unwrap();
            repo.branch("other", &c1c, false).unwrap();
        }
        repo.set_head("refs/heads/other").unwrap();
        repo.checkout_head(Some(git2::build::CheckoutBuilder::new().force()))
            .unwrap();
        commit_file(&repo, "a.txt", "theirs\n", "theirs");
        repo.set_head(&main_ref).unwrap();
        repo.checkout_head(Some(git2::build::CheckoutBuilder::new().force()))
            .unwrap();
        commit_file(&repo, "a.txt", "ours\n", "c2 ours");
        commit_file(&repo, "b.txt", "b\n", "c3 add b");
        let todos = rebase_todo(&repo, "refs/heads/other")
            .unwrap()
            .iter()
            .map(|c| RebaseTodo {
                oid: c.oid.clone(),
                action: RebaseAction::Pick,
                message: None,
            })
            .collect();
        (tmp, repo, main_ref, todos)
    }

    #[test]
    fn a_conflict_pauses_then_continue_finishes() {
        let (_tmp, repo, main_ref, todos) = conflicting();
        let before = repo.head().unwrap().peel_to_commit().unwrap().id();
        let out = run_rebase(&repo, "refs/heads/other", &todos).unwrap();
        let p = out.paused.expect("paused");
        assert_eq!((p.step, p.steps), (1, 2));
        assert_eq!(p.summary, "c2 ours");
        assert_eq!(p.onto, "other");
        // The branch hasn't moved; HEAD is detached with the conflict staged.
        assert!(repo.head_detached().unwrap());
        assert_eq!(
            repo.find_reference(&main_ref).unwrap().target(),
            Some(before)
        );
        let op = crate::git::conflict::operation_state(&repo).unwrap();
        assert_eq!(op.kind, "rebase");
        assert_eq!(op.conflicted, vec!["a.txt".to_string()]);
        // Continuing with the conflict unresolved is refused.
        assert!(crate::git::conflict::continue_operation(&repo).is_err());

        crate::git::conflict::resolve_file(&repo, "a.txt", "both\n").unwrap();
        crate::git::conflict::continue_operation(&repo).unwrap();

        assert!(!repo.head_detached().unwrap());
        assert_eq!(repo.head().unwrap().name(), Some(main_ref.as_str()));
        assert!(paused(&repo).is_none());
        let head = repo.head().unwrap().peel_to_commit().unwrap();
        assert_eq!(head.summary(), Some("c3 add b"));
        assert_eq!(head.parent(0).unwrap().summary(), Some("c2 ours"));
        assert_eq!(
            head.parent(0).unwrap().parent(0).unwrap().summary(),
            Some("theirs")
        );
        let root = repo.workdir().unwrap();
        assert_eq!(
            std::fs::read_to_string(root.join("a.txt")).unwrap(),
            "both\n"
        );
        assert!(root.join("b.txt").exists());
        assert_eq!(
            crate::git::conflict::operation_state(&repo).unwrap().kind,
            "clean"
        );
    }

    #[test]
    fn abort_puts_the_branch_back_as_it_was() {
        let (_tmp, repo, main_ref, todos) = conflicting();
        let before = repo.head().unwrap().peel_to_commit().unwrap().id();
        run_rebase(&repo, "refs/heads/other", &todos).unwrap();
        crate::git::conflict::abort_operation(&repo).unwrap();
        assert_eq!(repo.head().unwrap().name(), Some(main_ref.as_str()));
        assert_eq!(repo.head().unwrap().peel_to_commit().unwrap().id(), before);
        assert!(paused(&repo).is_none());
        let root = repo.workdir().unwrap();
        assert_eq!(
            std::fs::read_to_string(root.join("a.txt")).unwrap(),
            "ours\n"
        );
        assert!(repo.index().unwrap().conflicts().unwrap().next().is_none());
    }

    #[test]
    fn a_conflict_with_uncommitted_changes_changes_nothing() {
        let (_tmp, repo, main_ref, todos) = conflicting();
        let root = repo.workdir().unwrap().to_path_buf();
        std::fs::write(root.join("b.txt"), "edited\n").unwrap();
        let err = run_rebase(&repo, "refs/heads/other", &todos).unwrap_err();
        assert!(err.to_string().contains("Commit or stash"));
        assert_eq!(repo.head().unwrap().name(), Some(main_ref.as_str()));
        assert!(paused(&repo).is_none());
        assert_eq!(
            std::fs::read_to_string(root.join("b.txt")).unwrap(),
            "edited\n"
        );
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
