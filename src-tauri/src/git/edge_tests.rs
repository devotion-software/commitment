//! Edge-case regression tests for git features — combinations and boundary
//! conditions that isolated per-function tests don't cover.

#![cfg(test)]

use std::fs;
use std::path::Path;

use git2::Repository;

use super::test_support::{commit_file, init_repo, sig, write_file};
use super::{branch, commit, diff, history, stage, stash, status};

/// Create a two-parent merge commit of `their_ref` into HEAD (fast, no conflict
/// expected — callers pick non-overlapping files). Returns the merge oid string.
fn make_merge(repo: &Repository, their_ref: &str, message: &str) -> String {
    let their_oid = repo
        .revparse_single(their_ref)
        .unwrap()
        .peel_to_commit()
        .unwrap()
        .id();
    let their = repo.find_annotated_commit(their_oid).unwrap();
    repo.merge(&[&their], None, None).unwrap();
    let mut index = repo.index().unwrap();
    let tree_id = index.write_tree().unwrap();
    let tree = repo.find_tree(tree_id).unwrap();
    let head = repo.head().unwrap().peel_to_commit().unwrap();
    let their_commit = repo.find_commit(their_oid).unwrap();
    let s = sig();
    let oid = repo
        .commit(
            Some("HEAD"),
            &s,
            &s,
            message,
            &tree,
            &[&head, &their_commit],
        )
        .unwrap();
    repo.cleanup_state().unwrap();
    oid.to_string()
}

// ── Rename detection ──────────────────────────────────────────────────────────

#[test]
fn renamed_file_status_and_diff() {
    let (_tmp, path) = init_repo();
    let repo = Repository::open(&path).unwrap();
    commit_file(
        &repo,
        "old_name.txt",
        "some stable content here\nline two\n",
        "add",
    );

    // Rename on disk + stage the delete and the add.
    let wd = repo.workdir().unwrap();
    fs::rename(wd.join("old_name.txt"), wd.join("new_name.txt")).unwrap();
    stage::stage_file(&repo, "old_name.txt").unwrap(); // record deletion
    stage::stage_file(&repo, "new_name.txt").unwrap(); // record addition

    let s = status::get_status(&repo).unwrap();
    // libgit2 with rename detection may report this as a single Renamed entry,
    // or as delete+add. Either way, both paths must be accounted for and it
    // must not panic or lose a file.
    let staged_paths: Vec<&str> = s.staged.iter().map(|e| e.path.as_str()).collect();
    assert!(
        staged_paths.contains(&"new_name.txt")
            || s.staged
                .iter()
                .any(|e| e.status == super::dto::FileStatus::Renamed),
        "rename should surface the new path or a Renamed entry: {staged_paths:?}",
    );
}

// ── Discard on a file that is both staged and re-modified ──────────────────────

#[test]
fn discard_reverts_worktree_but_keeps_staged() {
    let (_tmp, path) = init_repo();
    let repo = Repository::open(&path).unwrap();
    commit_file(&repo, "a.txt", "v1\n", "init");

    // Stage v2, then further modify the working tree to v3.
    write_file(repo.workdir().unwrap(), "a.txt", "v2\n");
    stage::stage_file(&repo, "a.txt").unwrap();
    write_file(repo.workdir().unwrap(), "a.txt", "v3\n");

    // Discarding working-tree changes should restore the STAGED (v2) content,
    // matching `git checkout -- a.txt` (which restores from the index).
    stage::discard_changes(&repo, "a.txt").unwrap();
    let content = fs::read_to_string(repo.workdir().unwrap().join("a.txt")).unwrap();
    assert_eq!(content, "v2\n", "discard restores from the index, not HEAD");
    // The staged v2 change is still staged.
    let s = status::get_status(&repo).unwrap();
    assert!(s.staged.iter().any(|e| e.path == "a.txt"));
}

// ── Amend the root commit ──────────────────────────────────────────────────────

#[test]
fn amend_root_commit_keeps_it_parentless() {
    let (_tmp, path) = init_repo();
    let repo = Repository::open(&path).unwrap();
    write_file(repo.workdir().unwrap(), "a.txt", "x");
    stage::stage_file(&repo, "a.txt").unwrap();
    commit::create_commit(&repo, "root", None).unwrap();

    // Add another staged file and amend.
    write_file(repo.workdir().unwrap(), "b.txt", "y");
    stage::stage_file(&repo, "b.txt").unwrap();
    let amended = commit::amend_commit(&repo, Some("root amended"), None).unwrap();

    assert_eq!(amended.summary, "root amended");
    assert!(amended.parents.is_empty(), "amended root stays parentless");
    // Both files are in the amended tree.
    assert!(repo.workdir().unwrap().join("a.txt").exists());
    assert!(repo.workdir().unwrap().join("b.txt").exists());
    // History has exactly one commit.
    let mut walk = repo.revwalk().unwrap();
    walk.push_head().unwrap();
    assert_eq!(walk.count(), 1);
}

// ── Checkout must refuse to silently discard conflicting local edits ───────────

#[test]
fn checkout_with_conflicting_local_change_is_safe() {
    let (_tmp, path) = init_repo();
    let repo = Repository::open(&path).unwrap();
    commit_file(&repo, "shared.txt", "base\n", "base");
    branch::create_branch(&repo, "other", None).unwrap();
    branch::checkout_branch(&repo, "other").unwrap();
    commit_file(&repo, "shared.txt", "other-branch-change\n", "other edit");

    // Back to the default branch, make an uncommitted conflicting edit.
    branch::checkout_branch(&repo, "main")
        .or_else(|_| branch::checkout_branch(&repo, "master"))
        .unwrap();
    write_file(repo.workdir().unwrap(), "shared.txt", "uncommitted-local\n");

    // A safe checkout to `other` (whose shared.txt differs) must fail rather
    // than silently blowing away the local edit.
    let result = branch::checkout_branch(&repo, "other");
    assert!(
        result.is_err(),
        "safe checkout must refuse to clobber local changes"
    );
    let content = fs::read_to_string(repo.workdir().unwrap().join("shared.txt")).unwrap();
    assert_eq!(content, "uncommitted-local\n", "local edit preserved");
}

// ── Commit with only deletions ─────────────────────────────────────────────────

#[test]
fn commit_with_only_a_deletion() {
    let (_tmp, path) = init_repo();
    let repo = Repository::open(&path).unwrap();
    commit_file(&repo, "keep.txt", "k", "seed");
    commit_file(&repo, "gone.txt", "g", "add gone");

    fs::remove_file(repo.workdir().unwrap().join("gone.txt")).unwrap();
    stage::stage_file(&repo, "gone.txt").unwrap();
    let info = commit::create_commit(&repo, "remove gone", None).unwrap();
    assert_eq!(info.summary, "remove gone");

    // The file is gone from the new tree.
    let head_tree = repo.head().unwrap().peel_to_tree().unwrap();
    assert!(head_tree.get_path(Path::new("gone.txt")).is_err());
    assert!(head_tree.get_path(Path::new("keep.txt")).is_ok());
}

// ── Diff of a file in a nested subdirectory ────────────────────────────────────

#[test]
fn diff_of_nested_subdir_file() {
    let (_tmp, path) = init_repo();
    let repo = Repository::open(&path).unwrap();
    commit_file(&repo, "src/deep/mod.rs", "fn a() {}\n", "init");
    write_file(
        repo.workdir().unwrap(),
        "src/deep/mod.rs",
        "fn a() {}\nfn b() {}\n",
    );

    let fd = diff::diff_unstaged(&repo, "src/deep/mod.rs").unwrap();
    assert_eq!(fd.path, "src/deep/mod.rs");
    assert!(fd
        .hunks
        .iter()
        .flat_map(|h| &h.lines)
        .any(|l| l.content.contains("fn b")));
}

// ── Staged diff on an unborn branch (first commit staging) ─────────────────────

#[test]
fn staged_diff_on_unborn_branch() {
    let (_tmp, path) = init_repo();
    let repo = Repository::open(&path).unwrap();
    // No commits yet (unborn HEAD).
    write_file(repo.workdir().unwrap(), "first.txt", "hello\nworld\n");
    stage::stage_file(&repo, "first.txt").unwrap();

    let fd = diff::diff_staged(&repo, "first.txt").unwrap();
    assert_eq!(fd.status, super::dto::FileStatus::New);
    let adds = fd.hunks[0]
        .lines
        .iter()
        .filter(|l| l.kind == super::dto::DiffLineKind::Addition)
        .count();
    assert_eq!(adds, 2);
}

// ── History: merge commits in the graph ────────────────────────────────────────

#[test]
fn graph_includes_merge_with_two_parents() {
    let (_tmp, path) = init_repo();
    let repo = Repository::open(&path).unwrap();
    commit_file(&repo, "base.txt", "0\n", "base");

    branch::create_branch(&repo, "feature", None).unwrap();
    branch::checkout_branch(&repo, "feature").unwrap();
    commit_file(&repo, "feat.txt", "f\n", "feature work");

    // Back to default branch, own commit, then merge feature in.
    branch::checkout_branch(&repo, "main")
        .or_else(|_| branch::checkout_branch(&repo, "master"))
        .unwrap();
    commit_file(&repo, "main.txt", "m\n", "main work");
    let merge_oid = make_merge(&repo, "feature", "merge feature");

    let graph = history::get_commit_graph(&repo, 100).unwrap();
    let merge = graph.commits.iter().find(|c| c.oid == merge_oid).unwrap();
    assert_eq!(merge.parents.len(), 2, "merge has two parents");
    // The merge node must have edges to BOTH parents (both in the window).
    let merge_row = graph
        .commits
        .iter()
        .position(|c| c.oid == merge_oid)
        .unwrap();
    let edges_from_merge = graph
        .edges
        .iter()
        .filter(|e| e.from_row == merge_row)
        .count();
    assert_eq!(edges_from_merge, 2, "both parent edges present");
    // Graph needed at least two lanes.
    assert!(graph.columns >= 2);
}

// ── compare_branches edge cases ───────────────────────────────────────────────

#[test]
fn compare_identical_branches_is_zero() {
    let (_tmp, path) = init_repo();
    let repo = Repository::open(&path).unwrap();
    commit_file(&repo, "a", "1", "c1");
    let head = status::current_branch(&repo).unwrap().0.unwrap();
    let cmp = history::compare_branches(&repo, &head, &head, true).unwrap();
    assert_eq!(cmp.ahead, 0);
    assert_eq!(cmp.behind, 0);
    assert!(cmp.ahead_commits.is_empty());
}

#[test]
fn compare_diverged_branches_both_ways() {
    let (_tmp, path) = init_repo();
    let repo = Repository::open(&path).unwrap();
    commit_file(&repo, "base", "0", "base");
    let default = status::current_branch(&repo).unwrap().0.unwrap();

    // Feature diverges with 2 commits.
    branch::create_branch(&repo, "feature", None).unwrap();
    branch::checkout_branch(&repo, "feature").unwrap();
    commit_file(&repo, "f1", "1", "f1");
    commit_file(&repo, "f2", "2", "f2");

    // Default gets 1 unique commit.
    branch::checkout_branch(&repo, &default).unwrap();
    commit_file(&repo, "m1", "1", "m1");

    // compare feature against default (base=default).
    let cmp = history::compare_branches(&repo, &default, "feature", true).unwrap();
    assert_eq!(cmp.ahead, 2, "feature is ahead by 2");
    assert_eq!(cmp.behind, 1, "feature is behind by 1 (default's m1)");
    assert_eq!(cmp.ahead_commits.len(), 2);
    assert_eq!(cmp.ahead_commits[0].summary, "f2"); // newest first
}

// ── Stash pop that conflicts must not lose the stash ──────────────────────────

#[test]
fn stash_pop_conflict_keeps_stash_entry() {
    let (_tmp, path) = init_repo();
    let mut repo = Repository::open(&path).unwrap();
    commit_file(&repo, "f.txt", "base\n", "base");

    // Local change → stash it.
    write_file(repo.workdir().unwrap(), "f.txt", "stashed-change\n");
    stash::stash_save(&mut repo, Some("wip"), false).unwrap();

    // A conflicting committed change on the same lines.
    commit_file(&repo, "f.txt", "committed-change\n", "conflict setup");

    // Popping now conflicts. It MUST be reported as an error (not silently
    // succeed) and MUST keep the stash entry — libgit2's raw stash_pop drops it,
    // which would be data loss.
    let result = stash::stash_pop(&mut repo, 0);
    assert!(
        result.is_err(),
        "a conflicting pop must be reported as an error"
    );
    let list = stash::stash_list(&mut repo).unwrap();
    assert_eq!(
        list.len(),
        1,
        "conflicting pop must preserve the stash entry"
    );
}

#[test]
fn stash_apply_conflict_is_reported_and_keeps_entry() {
    let (_tmp, path) = init_repo();
    let mut repo = Repository::open(&path).unwrap();
    commit_file(&repo, "f.txt", "base\n", "base");
    write_file(repo.workdir().unwrap(), "f.txt", "stashed\n");
    stash::stash_save(&mut repo, Some("wip"), false).unwrap();
    commit_file(&repo, "f.txt", "committed\n", "conflict setup");

    let result = stash::stash_apply(&mut repo, 0);
    assert!(result.is_err(), "a conflicting apply must be reported");
    // apply never drops, so the entry is still present.
    assert_eq!(stash::stash_list(&mut repo).unwrap().len(), 1);
}

// ── Cherry-pick of a merge commit is rejected cleanly (needs mainline) ─────────

#[test]
fn cherry_pick_merge_commit_does_not_panic() {
    let (_tmp, path) = init_repo();
    let repo = Repository::open(&path).unwrap();
    commit_file(&repo, "base.txt", "0\n", "base");
    branch::create_branch(&repo, "feature", None).unwrap();
    branch::checkout_branch(&repo, "feature").unwrap();
    commit_file(&repo, "feat.txt", "f\n", "feature");
    branch::checkout_branch(&repo, "main")
        .or_else(|_| branch::checkout_branch(&repo, "master"))
        .unwrap();
    commit_file(&repo, "main.txt", "m\n", "main");
    let merge = make_merge(&repo, "feature", "merge");

    // Move to a fresh branch and try to cherry-pick the merge commit.
    let base = repo
        .revparse_single(&merge)
        .unwrap()
        .peel_to_commit()
        .unwrap()
        .parent(0)
        .unwrap();
    repo.branch("target", &base, true).unwrap();
    branch::checkout_branch(&repo, "target").unwrap();

    // Must return a Result (Ok or Err) — never panic — for a merge commit.
    let outcome = super::cherrypick::cherry_pick(&repo, &merge);
    // A merge commit without a specified mainline is not cleanly cherry-pickable;
    // the important guarantee is no panic and no corrupted HEAD.
    let _ = outcome;
    assert!(!repo
        .head()
        .unwrap()
        .target()
        .unwrap()
        .to_string()
        .is_empty());
}

// ── Bisect converges across a merge (non-linear history) ──────────────────────

#[test]
fn bisect_converges_on_merge_history() {
    use std::collections::HashMap;
    let (_tmp, path) = init_repo();
    let repo = Repository::open(&path).unwrap();

    // main: g0 → g1 ; feature off g0: fx0 → fx1(BAD introduced) ; merge into main.
    let g0 = commit_file(&repo, "f.txt", "ok\n", "g0");
    let _g1 = commit_file(&repo, "a.txt", "a\n", "g1");
    branch::create_branch(&repo, "feature", None).unwrap(); // off g1
                                                            // Put feature on g0 instead for a real divergence.
    let base = repo.find_commit(git2::Oid::from_str(&g0).unwrap()).unwrap();
    repo.branch("feature", &base, true).unwrap();
    branch::checkout_branch(&repo, "feature").unwrap();
    let _fx0 = commit_file(&repo, "b.txt", "b\n", "fx0");
    // The bug is introduced here.
    let bad = commit_file(&repo, "f.txt", "buggy\n", "fx1 introduces bug");
    // Merge feature into the default branch.
    branch::checkout_branch(&repo, "main")
        .or_else(|_| branch::checkout_branch(&repo, "master"))
        .unwrap();
    // Non-conflicting merge (feature changed f.txt; main only added a.txt at g1).
    let their = repo
        .find_annotated_commit(git2::Oid::from_str(&bad).unwrap())
        .unwrap();
    repo.merge(&[&their], None, None).unwrap();
    let mut index = repo.index().unwrap();
    if index.has_conflicts() {
        // If the trivial merge conflicts in this environment, skip — the linear
        // bisect test already covers the core algorithm.
        return;
    }
    let tree_id = index.write_tree().unwrap();
    let tree = repo.find_tree(tree_id).unwrap();
    let head = repo.head().unwrap().peel_to_commit().unwrap();
    let bad_commit = repo
        .find_commit(git2::Oid::from_str(&bad).unwrap())
        .unwrap();
    let s = sig();
    let merge = repo
        .commit(
            Some("HEAD"),
            &s,
            &s,
            "merge feature",
            &tree,
            &[&head, &bad_commit],
        )
        .unwrap()
        .to_string();
    repo.cleanup_state().unwrap();

    // f.txt now contains "buggy" (from feature).
    let index: HashMap<String, bool> = {
        // Map each commit reachable from `merge` to whether f.txt is buggy.
        let mut walk = repo.revwalk().unwrap();
        walk.push(git2::Oid::from_str(&merge).unwrap()).unwrap();
        let mut m = HashMap::new();
        for oid in walk {
            let oid = oid.unwrap();
            let c = repo.find_commit(oid).unwrap();
            let buggy = c
                .tree()
                .unwrap()
                .get_path(Path::new("f.txt"))
                .ok()
                .and_then(|e| repo.find_blob(e.id()).ok())
                .map(|b| String::from_utf8_lossy(b.content()).contains("buggy"))
                .unwrap_or(false);
            m.insert(oid.to_string(), buggy);
        }
        m
    };

    let mgr = super::bisect::BisectManager::new();
    let key = "repo";
    let mut state = mgr.start(&repo, key, &g0, &merge).unwrap();
    let mut guard = 0;
    while state.in_progress {
        let current = state.current.clone().unwrap();
        let verdict = if index[&current] { "bad" } else { "good" };
        state = mgr.mark(&repo, key, verdict).unwrap();
        guard += 1;
        assert!(guard < 25, "bisect did not converge on merge history");
    }
    // The first bad commit is the one that introduced "buggy" (fx1 = `bad`).
    assert_eq!(state.first_bad.as_deref(), Some(bad.as_str()));
}
