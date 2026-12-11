//! Merge-conflict resolution and in-progress operation control.
//!
//! Covers the built-in 3-way merge editor (parse a conflicted file's markers
//! into clean/conflict sections, write a resolution and mark it resolved) and
//! driving whatever operation produced the conflict (merge / cherry-pick /
//! revert) to completion or aborting it.

use std::path::Path;

use git2::{Repository, RepositoryState};

use super::dto::{ConflictFile, ConflictSection, OperationState};
use crate::error::CommitmentError;

/// Map libgit2's repository state to a stable string for the frontend.
fn state_kind(state: RepositoryState) -> &'static str {
    match state {
        RepositoryState::Clean => "clean",
        RepositoryState::Merge => "merge",
        RepositoryState::Revert | RepositoryState::RevertSequence => "revert",
        RepositoryState::CherryPick | RepositoryState::CherryPickSequence => "cherrypick",
        RepositoryState::Bisect => "bisect",
        RepositoryState::Rebase
        | RepositoryState::RebaseInteractive
        | RepositoryState::RebaseMerge => "rebase",
        _ => "other",
    }
}

/// List the paths of files with unresolved conflicts in the index.
fn conflicted_paths(repo: &Repository) -> Result<Vec<String>, CommitmentError> {
    let index = repo.index()?;
    if !index.has_conflicts() {
        return Ok(Vec::new());
    }
    let mut paths = Vec::new();
    for entry in index.conflicts()? {
        let entry = entry?;
        let bytes = entry
            .our
            .as_ref()
            .or(entry.their.as_ref())
            .or(entry.ancestor.as_ref())
            .map(|e| e.path.clone());
        if let Some(bytes) = bytes {
            paths.push(String::from_utf8_lossy(&bytes).into_owned());
        }
    }
    paths.sort();
    paths.dedup();
    Ok(paths)
}

/// Report the current operation state plus any conflicted files.
pub fn operation_state(repo: &Repository) -> Result<OperationState, CommitmentError> {
    // A rebase of ours paused on a conflict (git itself sees a detached HEAD
    // with conflicts in the index).
    if let Some(state) = super::rebase::paused(repo) {
        return Ok(OperationState {
            kind: "rebase".to_string(),
            conflicted: conflicted_paths(repo)?,
            rebase: super::rebase::progress(repo, &state).ok(),
        });
    }
    Ok(OperationState {
        kind: state_kind(repo.state()).to_string(),
        conflicted: conflicted_paths(repo)?,
        rebase: None,
    })
}

/// Read a conflicted file from the working tree and parse its markers. A binary
/// / non-UTF-8 file is returned as `unparseable` (so the UI offers the external
/// editor) rather than propagating a hard error across the IPC boundary.
pub fn get_conflict(repo: &Repository, rel_path: &str) -> Result<ConflictFile, CommitmentError> {
    let full = crate::git::workdir_file(repo, rel_path)?;
    let bytes = std::fs::read(&full).map_err(CommitmentError::Io)?;
    let binary = bytes.contains(&0) || is_binary_in_index(repo, rel_path);
    match String::from_utf8(bytes) {
        Ok(content) if !binary => Ok(parse_conflict(rel_path, &content)),
        _ => Ok(ConflictFile {
            path: rel_path.to_string(),
            sections: Vec::new(),
            trailing_newline: false,
            unparseable: true,
            binary: true,
        }),
    }
}

/// Whether either side of `rel_path`'s conflict is a binary blob (git leaves
/// a binary file as one side's copy, with no markers to find).
fn is_binary_in_index(repo: &Repository, rel_path: &str) -> bool {
    let Ok(index) = repo.index() else {
        return false;
    };
    [2, 3].iter().any(|stage| {
        index
            .get_path(Path::new(rel_path), *stage)
            .and_then(|e| repo.find_blob(e.id).ok())
            .is_some_and(|b| b.is_binary())
    })
}

/// Parse a file's textual conflict markers into ordered sections.
fn parse_conflict(path: &str, content: &str) -> ConflictFile {
    let trailing_newline = content.ends_with('\n');
    // Split into lines without the trailing newline artefact.
    let mut lines: Vec<&str> = content.split('\n').collect();
    if trailing_newline {
        lines.pop(); // drop the empty element after the final '\n'
    }

    let mut sections: Vec<ConflictSection> = Vec::new();
    let mut clean: Vec<String> = Vec::new();
    let mut saw_marker = false;

    let flush_clean = |clean: &mut Vec<String>, sections: &mut Vec<ConflictSection>| {
        if !clean.is_empty() {
            sections.push(ConflictSection {
                kind: "clean".into(),
                lines: std::mem::take(clean),
                ours: Vec::new(),
                theirs: Vec::new(),
                base: Vec::new(),
            });
        }
    };

    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        if line.starts_with("<<<<<<<") {
            saw_marker = true;
            flush_clean(&mut clean, &mut sections);
            let mut ours: Vec<String> = Vec::new();
            let mut base: Vec<String> = Vec::new();
            let mut theirs: Vec<String> = Vec::new();
            let mut phase = 0; // 0 ours, 1 base (diff3), 2 theirs
            i += 1;
            let mut closed = false;
            while i < lines.len() {
                let l = lines[i];
                if l.starts_with("|||||||") {
                    phase = 1;
                } else if l.starts_with("=======") {
                    phase = 2;
                } else if l.starts_with(">>>>>>>") {
                    closed = true;
                    i += 1;
                    break;
                } else {
                    match phase {
                        0 => ours.push(l.to_string()),
                        1 => base.push(l.to_string()),
                        _ => theirs.push(l.to_string()),
                    }
                }
                i += 1;
            }
            if !closed {
                // Malformed markers — treat the whole file as unparseable.
                return ConflictFile {
                    path: path.to_string(),
                    sections: Vec::new(),
                    trailing_newline,
                    unparseable: true,
                    binary: false,
                };
            }
            sections.push(ConflictSection {
                kind: "conflict".into(),
                lines: Vec::new(),
                ours,
                theirs,
                base,
            });
        } else {
            clean.push(line.to_string());
            i += 1;
        }
    }
    flush_clean(&mut clean, &mut sections);

    ConflictFile {
        path: path.to_string(),
        sections,
        trailing_newline,
        unparseable: !saw_marker,
        binary: false,
    }
}

/// Write `resolved` content for `rel_path` and mark it resolved (stage it,
/// clearing the conflict entries).
pub fn resolve_file(
    repo: &Repository,
    rel_path: &str,
    resolved: &str,
) -> Result<(), CommitmentError> {
    let full = crate::git::workdir_file(repo, rel_path)?;
    std::fs::write(&full, resolved).map_err(CommitmentError::Io)?;

    let mut index = repo.index()?;
    // Remove any conflict stages, then add the resolved blob at stage 0.
    let _ = index.remove_path(Path::new(rel_path));
    index.add_path(Path::new(rel_path))?;
    index.write()?;
    Ok(())
}

/// Mark a conflicted file resolved using its current working-tree content
/// verbatim (e.g. after the user edited it in an external editor).
pub fn mark_resolved(repo: &Repository, rel_path: &str) -> Result<(), CommitmentError> {
    crate::git::workdir_file(repo, rel_path)?;
    let mut index = repo.index()?;
    let _ = index.remove_path(Path::new(rel_path));
    index.add_path(Path::new(rel_path))?;
    index.write()?;
    Ok(())
}

/// Resolve `rel_path` by keeping one side's whole file: `"ours"` (stage 2 —
/// the current branch in a merge, the branch being rebased onto in a rebase)
/// or `"theirs"` (stage 3 — the incoming commit). Works for any file, binary
/// included. If that side deleted the file, it's deleted.
pub fn take_side(repo: &Repository, rel_path: &str, side: &str) -> Result<(), CommitmentError> {
    let stage = match side {
        "ours" => 2,
        "theirs" => 3,
        _ => return Err(CommitmentError::InvalidPath(format!("unknown side {side}"))),
    };
    let full = crate::git::workdir_file(repo, rel_path)?;
    let mut index = repo.index()?;
    let entry = index.get_path(Path::new(rel_path), stage);
    match entry {
        Some(entry) => {
            let blob = repo.find_blob(entry.id)?;
            if let Some(dir) = full.parent() {
                std::fs::create_dir_all(dir).map_err(CommitmentError::Io)?;
            }
            std::fs::write(&full, blob.content()).map_err(CommitmentError::Io)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = if entry.mode == 0o100755 { 0o755 } else { 0o644 };
                let _ = std::fs::set_permissions(&full, std::fs::Permissions::from_mode(mode));
            }
            let _ = index.remove_path(Path::new(rel_path));
            index.add_path(Path::new(rel_path))?;
        }
        None => {
            if full.exists() {
                std::fs::remove_file(&full).map_err(CommitmentError::Io)?;
            }
            let _ = index.remove_path(Path::new(rel_path));
        }
    }
    index.write()?;
    Ok(())
}

/// Read the pending merge heads from `.git/MERGE_HEAD` (one oid per line).
fn read_merge_heads(repo: &Repository) -> Result<Vec<git2::Oid>, CommitmentError> {
    let path = repo.path().join("MERGE_HEAD");
    match std::fs::read_to_string(&path) {
        Ok(content) => {
            let mut out = Vec::new();
            for line in content.lines() {
                let line = line.trim();
                if !line.is_empty() {
                    out.push(git2::Oid::from_str(line)?);
                }
            }
            Ok(out)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(CommitmentError::Io(e)),
    }
}

fn committer(repo: &Repository) -> Result<git2::Signature<'static>, CommitmentError> {
    super::commit::user_signature(repo)
}

/// Finish the in-progress operation once conflicts are resolved: creates the
/// merge/cherry-pick/revert commit from the staged index.
pub fn continue_operation(repo: &Repository) -> Result<String, CommitmentError> {
    if super::rebase::paused(repo).is_some() {
        return Ok(super::rebase::continue_rebase(repo)?.new_tip);
    }
    let mut index = repo.index()?;
    if index.has_conflicts() {
        return Err(CommitmentError::InvalidPath(
            "resolve all conflicts before continuing".into(),
        ));
    }
    let tree_id = index.write_tree()?;
    let tree = repo.find_tree(tree_id)?;
    let head = repo.head()?.peel_to_commit()?;
    let sig = committer(repo)?;
    let state = repo.state();

    let new_oid = match state {
        RepositoryState::Merge => {
            let mut parents = vec![head];
            for oid in read_merge_heads(repo)? {
                parents.push(repo.find_commit(oid)?);
            }
            let message = repo.message().unwrap_or_else(|_| "Merge".to_string());
            let parent_refs: Vec<&git2::Commit> = parents.iter().collect();
            super::signing::write_commit(
                repo,
                Some("HEAD"),
                &sig,
                &sig,
                &message,
                &tree,
                &parent_refs,
            )?
        }
        RepositoryState::CherryPick | RepositoryState::CherryPickSequence => {
            let picked = repo
                .revparse_single("CHERRY_PICK_HEAD")
                .and_then(|o| o.peel_to_commit());
            let (author, message) = match &picked {
                Ok(c) => (
                    c.author().to_owned(),
                    repo.message()
                        .unwrap_or_else(|_| c.message().unwrap_or("cherry-pick").to_string()),
                ),
                Err(_) => (
                    sig.clone(),
                    repo.message().unwrap_or_else(|_| "cherry-pick".into()),
                ),
            };
            super::signing::write_commit(
                repo,
                Some("HEAD"),
                &author,
                &sig,
                &message,
                &tree,
                &[&head],
            )?
        }
        RepositoryState::Revert | RepositoryState::RevertSequence => {
            let message = repo.message().unwrap_or_else(|_| "Revert".to_string());
            super::signing::write_commit(repo, Some("HEAD"), &sig, &sig, &message, &tree, &[&head])?
        }
        _ => {
            return Err(CommitmentError::InvalidPath(
                "no continuable operation in progress".into(),
            ))
        }
    };

    repo.cleanup_state()?;
    Ok(new_oid.to_string())
}

/// Refuse to start a merge, cherry-pick or revert while anything is staged.
/// The operation would sweep it into its own result, and an abort couldn't
/// tell it apart from the operation's changes (git refuses too).
pub(crate) fn refuse_if_staged(repo: &Repository, doing: &str) -> Result<(), CommitmentError> {
    let head_tree = match repo.head().and_then(|h| h.peel_to_tree()) {
        Ok(t) => t,
        // An unborn branch has nothing to merge into anyway.
        Err(_) => return Ok(()),
    };
    let staged = repo.diff_tree_to_index(Some(&head_tree), None, None)?;
    if staged.deltas().len() > 0 {
        return Err(CommitmentError::Refused(format!(
            "You have staged changes. Commit or stash them before {doing}."
        )));
    }
    Ok(())
}

/// Abort the in-progress operation, like `git merge --abort` (`reset --merge`):
/// only the files the operation touched go back to HEAD. Operations start with
/// nothing staged ([`refuse_if_staged`]), so those are exactly the paths where
/// the index now differs from HEAD, conflicts included. Edits to other files
/// that weren't staged are left alone.
pub fn abort_operation(repo: &Repository) -> Result<(), CommitmentError> {
    if super::rebase::paused(repo).is_some() {
        return super::rebase::abort_rebase(repo);
    }
    let head_tree = repo.head()?.peel_to_tree()?;

    let mut touched: std::collections::BTreeSet<std::path::PathBuf> = conflicted_paths(repo)?
        .into_iter()
        .map(Into::into)
        .collect();
    let staged = repo.diff_tree_to_index(Some(&head_tree), None, None)?;
    for delta in staged.deltas() {
        for file in [delta.old_file(), delta.new_file()] {
            if let Some(p) = file.path() {
                touched.insert(p.to_path_buf());
            }
        }
    }

    // The index back to HEAD (a mixed reset that leaves HEAD alone).
    let mut index = repo.index()?;
    index.read_tree(&head_tree)?;
    index.write()?;

    let workdir = repo
        .workdir()
        .ok_or_else(|| CommitmentError::InvalidPath("bare repository".into()))?
        .to_path_buf();
    let mut restore = git2::build::CheckoutBuilder::new();
    restore.force();
    let mut any = false;
    for path in &touched {
        if head_tree.get_path(path).is_ok() {
            restore.path(path);
            any = true;
        } else {
            // Added by the operation: not in HEAD, so it goes.
            let full = workdir.join(path);
            if full.is_file() || full.is_symlink() {
                std::fs::remove_file(&full)?;
            }
        }
    }
    if any {
        repo.checkout_head(Some(&mut restore))?;
    }
    repo.cleanup_state()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::branch::{checkout_branch, create_branch};
    use crate::git::test_support::{commit_file, init_repo};

    #[test]
    fn parse_simple_conflict() {
        let content = "line1\n<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> other\nline2\n";
        let cf = parse_conflict("f.txt", content);
        assert!(!cf.unparseable);
        assert!(cf.trailing_newline);
        assert_eq!(cf.sections.len(), 3);
        assert_eq!(cf.sections[0].kind, "clean");
        assert_eq!(cf.sections[0].lines, vec!["line1"]);
        assert_eq!(cf.sections[1].kind, "conflict");
        assert_eq!(cf.sections[1].ours, vec!["ours"]);
        assert_eq!(cf.sections[1].theirs, vec!["theirs"]);
        assert_eq!(cf.sections[2].lines, vec!["line2"]);
    }

    #[test]
    fn parse_diff3_conflict_captures_base() {
        let content =
            "<<<<<<< HEAD\nours\n||||||| base\noriginal\n=======\ntheirs\n>>>>>>> other\n";
        let cf = parse_conflict("f.txt", content);
        assert_eq!(cf.sections.len(), 1);
        assert_eq!(cf.sections[0].base, vec!["original"]);
    }

    #[test]
    fn parse_file_without_markers_is_unparseable() {
        let cf = parse_conflict("f.txt", "just\nnormal\ntext\n");
        assert!(cf.unparseable);
    }

    /// Build a repo with an active merge conflict on f.txt.
    fn conflicted_repo() -> (tempfile::TempDir, Repository) {
        conflicted_with("base\n", "feature\n", "mainline\n")
    }

    /// `f.txt` as `base`, changed to `feature` on one branch and `mainline` on
    /// the other, mid-merge of feature into mainline.
    fn conflicted_with(
        base: &str,
        feature: &str,
        mainline: &str,
    ) -> (tempfile::TempDir, Repository) {
        let (tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "f.txt", base, "base");

        create_branch(&repo, "feature", None).unwrap();
        checkout_branch(&repo, "feature").unwrap();
        commit_file(&repo, "f.txt", feature, "feature edit");

        // Back to a branch at base with a conflicting change.
        {
            let base_commit = repo
                .revparse_single("HEAD~1")
                .unwrap()
                .peel_to_commit()
                .unwrap();
            repo.branch("main2", &base_commit, true).unwrap();
        }
        checkout_branch(&repo, "main2").unwrap();
        commit_file(&repo, "f.txt", mainline, "main edit");

        // Resolve the feature tip oid, ending the branch borrow before merge().
        let their_oid = {
            let feature = repo
                .find_branch("feature", git2::BranchType::Local)
                .unwrap();
            feature.get().target().unwrap()
        };
        {
            let their_commit = repo.find_annotated_commit(their_oid).unwrap();
            repo.merge(&[&their_commit], None, None).unwrap();
        }
        assert!(repo.index().unwrap().has_conflicts());
        (tmp, repo)
    }

    #[test]
    fn status_lists_a_conflicted_file_once_as_unstaged() {
        let (_tmp, repo) = conflicted_repo();
        let status = crate::git::status::get_status(&repo).unwrap();
        assert!(status.staged.iter().all(|e| e.path != "f.txt"));
        let conflicted: Vec<_> = status
            .unstaged
            .iter()
            .filter(|e| e.path == "f.txt")
            .collect();
        assert_eq!(conflicted.len(), 1);
        assert_eq!(
            conflicted[0].status,
            crate::git::dto::FileStatus::Conflicted
        );
    }

    #[test]
    fn operation_state_reports_merge_and_conflicts() {
        let (_tmp, repo) = conflicted_repo();
        let state = operation_state(&repo).unwrap();
        assert_eq!(state.kind, "merge");
        assert_eq!(state.conflicted, vec!["f.txt".to_string()]);
    }

    #[test]
    fn resolve_and_continue_completes_merge() {
        let (_tmp, repo) = conflicted_repo();

        // The working-tree file has conflict markers.
        let cf = get_conflict(&repo, "f.txt").unwrap();
        assert!(!cf.unparseable);

        // Resolve by taking "theirs".
        resolve_file(&repo, "f.txt", "feature\n").unwrap();
        assert!(!repo.index().unwrap().has_conflicts());

        let new_oid = continue_operation(&repo).unwrap();
        assert!(!new_oid.is_empty());

        // Merge commit has two parents and state is clean.
        assert_eq!(repo.state(), RepositoryState::Clean);
        let merge_commit = repo.head().unwrap().peel_to_commit().unwrap();
        assert_eq!(merge_commit.parent_count(), 2);
        let content = std::fs::read_to_string(repo.workdir().unwrap().join("f.txt")).unwrap();
        assert_eq!(content, "feature\n");
    }

    #[test]
    fn abort_restores_pre_merge_state() {
        let (_tmp, repo) = conflicted_repo();
        let head_before = repo.head().unwrap().target().unwrap();

        abort_operation(&repo).unwrap();

        assert_eq!(repo.state(), RepositoryState::Clean);
        assert_eq!(repo.head().unwrap().target().unwrap(), head_before);
        assert!(!repo.index().unwrap().has_conflicts());
        let content = std::fs::read_to_string(repo.workdir().unwrap().join("f.txt")).unwrap();
        assert_eq!(content, "mainline\n");
    }

    #[test]
    fn abort_keeps_edits_the_merge_didnt_touch() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "f.txt", "base\n", "base");
        commit_file(&repo, "other.txt", "other\n", "other");
        create_branch(&repo, "feature", None).unwrap();
        checkout_branch(&repo, "feature").unwrap();
        commit_file(&repo, "f.txt", "feature\n", "feature edit");
        commit_file(&repo, "added.txt", "new\n", "feature adds a file");
        {
            let base = repo
                .revparse_single("HEAD~2")
                .unwrap()
                .peel_to_commit()
                .unwrap();
            repo.branch("main2", &base, true).unwrap();
        }
        checkout_branch(&repo, "main2").unwrap();
        commit_file(&repo, "f.txt", "mainline\n", "main edit");
        let head_before = repo.head().unwrap().target().unwrap();

        // An unrelated edit, not staged, made before the merge starts.
        let root = repo.workdir().unwrap().to_path_buf();
        std::fs::write(root.join("other.txt"), "my edit\n").unwrap();
        std::fs::write(root.join("scratch.txt"), "untracked\n").unwrap();

        let their = repo
            .find_branch("feature", git2::BranchType::Local)
            .unwrap();
        let their = repo
            .find_annotated_commit(their.get().target().unwrap())
            .unwrap();
        repo.merge(&[&their], None, None).unwrap();
        assert!(repo.index().unwrap().has_conflicts());
        assert!(root.join("added.txt").exists());

        abort_operation(&repo).unwrap();

        assert_eq!(repo.state(), RepositoryState::Clean);
        assert_eq!(repo.head().unwrap().target().unwrap(), head_before);
        assert!(!repo.index().unwrap().has_conflicts());
        assert_eq!(
            std::fs::read_to_string(root.join("f.txt")).unwrap(),
            "mainline\n"
        );
        assert!(!root.join("added.txt").exists());
        assert_eq!(
            std::fs::read_to_string(root.join("other.txt")).unwrap(),
            "my edit\n"
        );
        assert!(root.join("scratch.txt").exists());
        let status = crate::git::status::get_status(&repo).unwrap();
        assert!(status.staged.is_empty());
    }

    #[test]
    fn mark_resolved_stages_external_edit() {
        let (_tmp, repo) = conflicted_repo();
        // Simulate an external editor writing a clean resolution.
        std::fs::write(repo.workdir().unwrap().join("f.txt"), "merged by hand\n").unwrap();

        mark_resolved(&repo, "f.txt").unwrap();
        assert!(!repo.index().unwrap().has_conflicts());
    }

    #[test]
    fn paths_outside_the_working_tree_are_refused() {
        let (dir, repo) = conflicted_repo();
        let outside = dir.path().parent().unwrap().join("victim.txt");
        std::fs::write(&outside, "keep me").unwrap();
        let abs = outside.to_string_lossy().into_owned();
        for bad in [
            "../victim.txt",
            abs.as_str(),
            "",
            "./f.txt",
            "a/../../victim.txt",
        ] {
            assert!(take_side(&repo, bad, "ours").is_err(), "{bad}");
            assert!(resolve_file(&repo, bad, "x").is_err(), "{bad}");
            assert!(get_conflict(&repo, bad).is_err(), "{bad}");
            assert!(mark_resolved(&repo, bad).is_err(), "{bad}");
            assert!(
                crate::git::stage::discard_changes(&repo, bad).is_err(),
                "{bad}"
            );
        }
        assert_eq!(std::fs::read_to_string(&outside).unwrap(), "keep me");
        std::fs::remove_file(outside).unwrap();
    }

    #[test]
    fn take_side_keeps_one_whole_version() {
        let (_tmp, repo) = conflicted_repo();
        take_side(&repo, "f.txt", "theirs").unwrap();
        let on_disk = std::fs::read_to_string(repo.workdir().unwrap().join("f.txt")).unwrap();
        assert_eq!(on_disk, "feature\n");
        assert!(!repo.index().unwrap().has_conflicts());
    }

    #[test]
    fn a_binary_conflict_is_flagged_and_either_side_can_be_kept() {
        let (_tmp, repo) = conflicted_with("\0png base", "\0png feature", "\0png main");
        let cf = get_conflict(&repo, "f.txt").unwrap();
        assert!(cf.binary && cf.unparseable);
        take_side(&repo, "f.txt", "ours").unwrap();
        let on_disk = std::fs::read(repo.workdir().unwrap().join("f.txt")).unwrap();
        assert_eq!(on_disk, b"\0png main");
        assert!(!repo.index().unwrap().has_conflicts());
    }
}
