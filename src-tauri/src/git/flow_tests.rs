//! End-to-end flow tests that drive the real `RepoRegistry` the way the Tauri
//! commands do, chaining operations across a whole session to catch bugs that
//! per-function unit tests miss (state composition, registry locking, ordering).

#![cfg(test)]

use std::fs;

use super::test_support::init_repo;
use super::{
    branch, cherrypick, commit, conflict, hunk, rebase, stage, stash, status, RepoRegistry,
};

/// A realistic daily-driver session: init → stage → commit → branch → edit →
/// hunk-stage → commit → stash → checkout → stash pop.
#[test]
fn full_session_composes_through_the_registry() {
    let (tmp, path) = init_repo();
    let reg = RepoRegistry::new();
    let key = reg.open(&path).unwrap();
    assert_eq!(reg.len(), 1);

    // 1. Write + stage + commit a first file (12 lines, so two edits far apart
    //    produce two separate hunks).
    let original: String = (1..=12).map(|n| format!("line{n}\n")).collect();
    fs::write(tmp.path().join("a.txt"), &original).unwrap();
    reg.with_repo(&key, |r| stage::stage_file(r, "a.txt"))
        .unwrap();
    let s = reg.with_repo(&key, status::get_status).unwrap();
    assert_eq!(s.staged.len(), 1);
    reg.with_repo(&key, |r| commit::create_commit(r, "first", None))
        .unwrap();
    let s = reg.with_repo(&key, status::get_status).unwrap();
    assert!(s.staged.is_empty() && s.unstaged.is_empty());

    // 2. Create + checkout a feature branch.
    reg.with_repo(&key, |r| branch::create_branch(r, "feature", None))
        .unwrap();
    reg.with_repo(&key, |r| branch::checkout_branch(r, "feature"))
        .unwrap();
    let (b, _) = reg.with_repo(&key, status::current_branch).unwrap();
    assert_eq!(b.as_deref(), Some("feature"));

    // 3. Modify line 1 and line 12 — two regions far apart → two hunks; stage
    //    only the first.
    let mut lines: Vec<String> = (1..=12).map(|n| format!("line{n}\n")).collect();
    lines[0] = "CHANGED-top\n".to_string();
    lines[11] = "CHANGED-bottom\n".to_string();
    fs::write(tmp.path().join("a.txt"), lines.concat()).unwrap();
    let fd = reg
        .with_repo(&key, |r| super::diff::diff_unstaged(r, "a.txt"))
        .unwrap();
    assert!(
        fd.hunks.len() >= 2,
        "expected multiple hunks, got {}",
        fd.hunks.len()
    );
    reg.with_repo(&key, |r| hunk::stage_hunk(r, "a.txt", 0))
        .unwrap();
    // Now a.txt is both staged (hunk 0) and unstaged (remaining hunk).
    let s = reg.with_repo(&key, status::get_status).unwrap();
    assert!(s.staged.iter().any(|e| e.path == "a.txt"));
    assert!(s.unstaged.iter().any(|e| e.path == "a.txt"));

    // 4. Commit the staged hunk.
    reg.with_repo(&key, |r| commit::create_commit(r, "partial", None))
        .unwrap();

    // 5. Stash the remaining change, verify clean, then pop it back.
    reg.with_repo_mut(&key, |r| stash::stash_save(r, Some("wip"), false))
        .unwrap();
    let s = reg.with_repo(&key, status::get_status).unwrap();
    assert!(
        s.unstaged.is_empty(),
        "worktree should be clean after stash"
    );
    assert_eq!(reg.with_repo_mut(&key, stash::stash_list).unwrap().len(), 1);
    reg.with_repo_mut(&key, |r| stash::stash_pop(r, 0)).unwrap();
    let s = reg.with_repo(&key, status::get_status).unwrap();
    assert!(
        s.unstaged.iter().any(|e| e.path == "a.txt"),
        "change restored"
    );

    let _ = tmp; // keep temp dir alive
}

/// Rebase composed with the graph: pick + reword + drop across three commits,
/// then verify the history reflects it.
#[test]
fn rebase_then_graph_reflects_changes() {
    let (_tmp, path) = init_repo();
    let reg = RepoRegistry::new();
    let key = reg.open(&path).unwrap();

    let base = reg
        .with_repo(&key, |r| {
            Ok(super::test_support::commit_file(r, "a", "1", "base"))
        })
        .unwrap();
    let c2 = reg
        .with_repo(&key, |r| {
            Ok(super::test_support::commit_file(r, "b", "2", "second"))
        })
        .unwrap();
    let c3 = reg
        .with_repo(&key, |r| {
            Ok(super::test_support::commit_file(r, "c", "3", "third"))
        })
        .unwrap();

    let todos = vec![
        rebase::RebaseTodo {
            oid: c2,
            action: rebase::RebaseAction::Reword,
            message: Some("second reworded".into()),
        },
        rebase::RebaseTodo {
            oid: c3,
            action: rebase::RebaseAction::Drop,
            message: None,
        },
    ];
    reg.with_repo(&key, |r| rebase::run_rebase(r, &base, &todos))
        .unwrap();

    let graph = reg
        .with_repo(&key, |r| super::history::get_commit_graph(r, 100))
        .unwrap();
    let summaries: Vec<String> = graph.commits.iter().map(|c| c.summary.clone()).collect();
    assert!(summaries.contains(&"second reworded".to_string()));
    assert!(
        !summaries.contains(&"third".to_string()),
        "dropped commit gone"
    );
    assert!(
        !summaries.contains(&"second".to_string()),
        "original reworded away"
    );
}

/// Cherry-pick that conflicts leaves a resolvable state that continue_operation
/// completes — the M4→M5 hand-off path.
#[test]
fn cherry_pick_conflict_then_resolve_and_continue() {
    let (tmp, path) = init_repo();
    let reg = RepoRegistry::new();
    let key = reg.open(&path).unwrap();

    reg.with_repo(&key, |r| {
        super::test_support::commit_file(r, "f.txt", "base\n", "base");
        Ok(())
    })
    .unwrap();

    // Feature branch changes f.txt one way.
    reg.with_repo(&key, |r| branch::create_branch(r, "feature", None))
        .unwrap();
    reg.with_repo(&key, |r| branch::checkout_branch(r, "feature"))
        .unwrap();
    let pick = reg
        .with_repo(&key, |r| {
            Ok(super::test_support::commit_file(
                r,
                "f.txt",
                "feature\n",
                "feat",
            ))
        })
        .unwrap();

    // Back to a divergent branch at base.
    reg.with_repo(&key, |r| {
        let base = r
            .revparse_single("HEAD~1")
            .unwrap()
            .peel_to_commit()
            .unwrap();
        r.branch("target", &base, true).unwrap();
        Ok(())
    })
    .unwrap();
    reg.with_repo(&key, |r| branch::checkout_branch(r, "target"))
        .unwrap();
    reg.with_repo(&key, |r| {
        super::test_support::commit_file(r, "f.txt", "target\n", "target");
        Ok(())
    })
    .unwrap();

    // Cherry-pick the feature commit → conflict (returns None).
    let result = reg
        .with_repo(&key, |r| cherrypick::cherry_pick(r, &pick))
        .unwrap();
    assert!(result.is_none(), "expected a conflict");

    // Operation state reports the cherry-pick with the conflicted file.
    let op = reg.with_repo(&key, conflict::operation_state).unwrap();
    assert_eq!(op.kind, "cherrypick");
    assert_eq!(op.conflicted, vec!["f.txt".to_string()]);

    // Resolve by taking our side and continue.
    reg.with_repo(&key, |r| conflict::resolve_file(r, "f.txt", "target\n"))
        .unwrap();
    reg.with_repo(&key, conflict::continue_operation).unwrap();
    let op = reg.with_repo(&key, conflict::operation_state).unwrap();
    assert_eq!(op.kind, "clean");

    let content = fs::read_to_string(tmp.path().join("f.txt")).unwrap();
    assert_eq!(content, "target\n");
    let _ = tmp;
}
