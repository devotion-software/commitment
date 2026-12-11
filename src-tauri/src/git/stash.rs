//! Stash management: save (all, some files, only what's staged, or keeping
//! the index), list, apply, pop, drop.

use git2::{Repository, StashApplyOptions, StashFlags};

use super::dto::StashEntry;
use crate::error::CommitmentError;

use super::commit::local_signature as stasher;

/// Save the working directory and index to a new stash. Returns its oid.
pub fn stash_save(
    repo: &mut Repository,
    message: Option<&str>,
    include_untracked: bool,
) -> Result<String, CommitmentError> {
    let sig = stasher(repo)?;
    let mut flags = StashFlags::DEFAULT;
    if include_untracked {
        flags |= StashFlags::INCLUDE_UNTRACKED;
    }
    let oid = repo.stash_save2(&sig, message, Some(flags))?;
    Ok(oid.to_string())
}

/// What to stash, beyond everything: some files, only what's staged, and
/// whether staged changes also stay where they are.
#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StashOptions {
    /// Only these files (their staged and unstaged changes); empty = all.
    #[serde(default)]
    pub paths: Vec<String>,
    /// Only the staged changes (`git stash --staged`); unstaged ones stay.
    #[serde(default)]
    pub staged_only: bool,
    /// Stash everything but leave the staged changes staged too
    /// (`git stash --keep-index`).
    #[serde(default)]
    pub keep_index: bool,
    #[serde(default)]
    pub include_untracked: bool,
}

/// Save a stash as `options` say. Returns its oid.
pub fn stash_save_with(
    repo: &mut Repository,
    message: Option<&str>,
    options: &StashOptions,
) -> Result<String, CommitmentError> {
    if options.staged_only {
        if !options.paths.is_empty() {
            return Err(CommitmentError::Refused(
                "Stash either some files or only what's staged, not both.".into(),
            ));
        }
        return stash_staged(repo, message);
    }
    if !options.paths.is_empty() {
        return stash_paths(repo, message, options);
    }
    let sig = stasher(repo)?;
    let mut flags = StashFlags::DEFAULT;
    if options.include_untracked {
        flags |= StashFlags::INCLUDE_UNTRACKED;
    }
    if options.keep_index {
        flags |= StashFlags::KEEP_INDEX;
    }
    let oid = repo.stash_save2(&sig, message, Some(flags))?;
    Ok(oid.to_string())
}

/// The branch name and HEAD's short id and summary, for stash messages.
fn stash_names(repo: &Repository) -> Result<(String, String, String), CommitmentError> {
    let head_ref = repo.head()?;
    let branch = if head_ref.is_branch() {
        head_ref.shorthand().unwrap_or("(no branch)").to_string()
    } else {
        "(no branch)".to_string()
    };
    let head = head_ref.peel_to_commit()?;
    let short = head.id().to_string()[..7].to_string();
    let summary = head.summary().unwrap_or("").to_string();
    Ok((branch, short, summary))
}

fn stash_message(repo: &Repository, message: Option<&str>) -> Result<String, CommitmentError> {
    let (branch, short, summary) = stash_names(repo)?;
    Ok(match message.map(str::trim).filter(|m| !m.is_empty()) {
        Some(m) => format!("On {branch}: {m}"),
        None => format!("WIP on {branch}: {short} {summary}"),
    })
}

/// An index entry for `path` holding blob `id` with file `mode`.
fn entry(path: &str, id: git2::Oid, mode: u32) -> git2::IndexEntry {
    git2::IndexEntry {
        ctime: git2::IndexTime::new(0, 0),
        mtime: git2::IndexTime::new(0, 0),
        dev: 0,
        ino: 0,
        mode,
        uid: 0,
        gid: 0,
        file_size: 0,
        id,
        flags: 0,
        flags_extended: 0,
        path: path.as_bytes().to_vec(),
    }
}

/// The file at `path` in the working tree as a blob and its mode, or None if
/// it isn't there.
fn worktree_blob(
    repo: &Repository,
    path: &str,
) -> Result<Option<(git2::Oid, u32)>, CommitmentError> {
    let full = repo
        .workdir()
        .ok_or_else(|| CommitmentError::Refused("A bare repository has no files to stash.".into()))?
        .join(path);
    let Ok(meta) = std::fs::symlink_metadata(&full) else {
        return Ok(None);
    };
    if meta.file_type().is_symlink() {
        let target = std::fs::read_link(&full)?;
        let id = repo.blob(target.to_string_lossy().as_bytes())?;
        return Ok(Some((id, 0o120000)));
    }
    if !meta.is_file() {
        return Ok(None);
    }
    #[cfg(unix)]
    let exec = {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    };
    #[cfg(not(unix))]
    let exec = false;
    Ok(Some((
        repo.blob_path(&full)?,
        if exec { 0o100755 } else { 0o100644 },
    )))
}

/// `git stash push -- <paths>`: stash just these files' changes (staged and
/// not; new files too) and put them back as they were at HEAD — or, keeping
/// the index, as they're staged. Every other file is left alone.
fn stash_paths(
    repo: &mut Repository,
    message: Option<&str>,
    options: &StashOptions,
) -> Result<String, CommitmentError> {
    let head = repo.head()?.peel_to_commit()?;
    let head_tree = head.tree()?;
    let mut index = repo.index()?;
    if index.has_conflicts() {
        return Err(CommitmentError::Refused(
            "Resolve the conflicts before stashing.".into(),
        ));
    }
    let in_head = |p: &str| head_tree.get_path(std::path::Path::new(p)).is_ok();

    // I: HEAD with these files as staged. W: I with them as in the working
    // tree. U: new (untracked) ones among them, kept apart as git does.
    let mut staged = git2::Index::new()?;
    staged.read_tree(&head_tree)?;
    let mut untracked: Vec<(String, git2::Oid, u32)> = Vec::new();
    for p in &options.paths {
        match index.get_path(std::path::Path::new(p), 0) {
            Some(e) => staged.add(&e)?,
            None => {
                let _ = staged.remove_path(std::path::Path::new(p));
            }
        }
    }
    let i_tree = repo.find_tree(staged.write_tree_to(repo)?)?;
    let mut worktree = git2::Index::new()?;
    worktree.read_tree(&i_tree)?;
    for p in &options.paths {
        let tracked = index.get_path(std::path::Path::new(p), 0).is_some() || in_head(p);
        match worktree_blob(repo, p)? {
            Some((id, mode)) if tracked => worktree.add(&entry(p, id, mode))?,
            Some((id, mode)) => untracked.push((p.clone(), id, mode)),
            None => {
                let _ = worktree.remove_path(std::path::Path::new(p));
            }
        }
    }
    let w_tree = repo.find_tree(worktree.write_tree_to(repo)?)?;
    if w_tree.id() == head_tree.id() && untracked.is_empty() {
        return Err(CommitmentError::Refused(
            "Those files have no changes to stash.".into(),
        ));
    }

    let (branch, short, summary) = stash_names(repo)?;
    let message = stash_message(repo, message)?;
    let sig = stasher(repo)?;
    let i_commit = repo.commit(
        None,
        &sig,
        &sig,
        &format!("index on {branch}: {short} {summary}"),
        &i_tree,
        &[&head],
    )?;
    let i_commit = repo.find_commit(i_commit)?;
    let mut parents = vec![head.clone(), i_commit];
    if !untracked.is_empty() {
        let mut u = git2::Index::new()?;
        for (p, id, mode) in &untracked {
            u.add(&entry(p, *id, *mode))?;
        }
        let u_tree = repo.find_tree(u.write_tree_to(repo)?)?;
        let u_commit = repo.commit(
            None,
            &sig,
            &sig,
            &format!("untracked files on {branch}: {short} {summary}"),
            &u_tree,
            &[],
        )?;
        parents.push(repo.find_commit(u_commit)?);
    }
    let parent_refs: Vec<&git2::Commit> = parents.iter().collect();
    let w_commit = repo.commit(None, &sig, &sig, &message, &w_tree, &parent_refs)?;

    // Put the files back: as at HEAD (or as staged, keeping the index); ones
    // HEAD doesn't have are removed.
    let workdir = repo
        .workdir()
        .ok_or_else(|| CommitmentError::Refused("A bare repository has no files to stash.".into()))?
        .to_path_buf();
    let back_to = if options.keep_index {
        &i_tree
    } else {
        &head_tree
    };
    for p in &options.paths {
        let in_back = back_to.get_path(std::path::Path::new(p)).is_ok();
        let is_untracked = untracked.iter().any(|(u, ..)| u == p);
        if in_back && !is_untracked {
            let mut co = git2::build::CheckoutBuilder::new();
            co.force()
                .path(p.as_str())
                .update_index(!options.keep_index);
            repo.checkout_tree(back_to.as_object(), Some(&mut co))?;
        } else {
            let _ = std::fs::remove_file(workdir.join(p));
            if !options.keep_index {
                let _ = index.remove_path(std::path::Path::new(p));
            }
        }
    }
    if !options.keep_index {
        let mut index = repo.index()?;
        for p in &options.paths {
            match head_tree.get_path(std::path::Path::new(p)) {
                Ok(e) => {
                    let blob = e.id();
                    let mode = e.filemode() as u32;
                    index.add(&entry(p, blob, mode))?;
                }
                Err(_) => {
                    let _ = index.remove_path(std::path::Path::new(p));
                }
            }
        }
        index.write()?;
    }
    stash_restore(repo, &w_commit.to_string(), &message)?;
    Ok(w_commit.to_string())
}

/// `git stash --staged`: stash only what's staged, and take it out of the
/// index and the working tree; unstaged changes stay as they are. Refused,
/// with nothing changed, if taking it out would clash with an unstaged edit.
fn stash_staged(repo: &mut Repository, message: Option<&str>) -> Result<String, CommitmentError> {
    let head = repo.head()?.peel_to_commit()?;
    let mut index = repo.index()?;
    if index.has_conflicts() {
        return Err(CommitmentError::Refused(
            "Resolve the conflicts before stashing.".into(),
        ));
    }
    let staged_tree = repo.find_tree(index.write_tree()?)?;
    if staged_tree.id() == head.tree_id() {
        return Err(CommitmentError::Refused(
            "Nothing is staged to stash.".into(),
        ));
    }
    let (branch, short, summary) = stash_names(repo)?;
    let message = stash_message(repo, message)?;

    // Take the staged changes out: reverse-applying them leaves the unstaged
    // edits on top.
    let diff = repo.diff_tree_to_tree(Some(&staged_tree), Some(&head.tree()?), None)?;
    // The working tree first (it may not take it: nothing has changed yet),
    // then the index, which holds exactly the staged changes.
    repo.apply(&diff, git2::ApplyLocation::WorkDir, None)
        .map_err(|_| {
            CommitmentError::Refused(
                "Some staged changes overlap unstaged edits to the same lines, so they \
                 can't be stashed on their own. Stash everything, or commit first."
                    .into(),
            )
        })?;
    repo.apply(&diff, git2::ApplyLocation::Index, None)?;

    // The stash: an index commit, and a working-tree commit with the same
    // tree (only the staged changes), as `git stash --staged` makes it.
    let sig = stasher(repo)?;
    let i_commit = repo.commit(
        None,
        &sig,
        &sig,
        &format!("index on {branch}: {short} {summary}"),
        &staged_tree,
        &[&head],
    )?;
    let i_commit = repo.find_commit(i_commit)?;
    let w_commit = repo.commit(
        None,
        &sig,
        &sig,
        &message,
        &staged_tree,
        &[&head, &i_commit],
    )?;
    stash_restore(repo, &w_commit.to_string(), &message)?;
    Ok(w_commit.to_string())
}

/// List all stash entries, newest first (index 0 == most recent).
pub fn stash_list(repo: &mut Repository) -> Result<Vec<StashEntry>, CommitmentError> {
    let mut entries = Vec::new();
    repo.stash_foreach(|index, message, oid| {
        entries.push(StashEntry {
            index,
            message: message.to_string(),
            oid: oid.to_string(),
        });
        true
    })?;
    Ok(entries)
}

/// Apply a stash entry without removing it from the stash list. If the apply
/// leaves conflicts in the working tree, that is surfaced as an error (the
/// markers are written and the entry is kept, matching `git stash apply`).
pub fn stash_apply(repo: &mut Repository, index: usize) -> Result<(), CommitmentError> {
    let mut opts = StashApplyOptions::new();
    repo.stash_apply(index, Some(&mut opts))?;
    if repo.index()?.has_conflicts() {
        return Err(CommitmentError::InvalidPath(
            "stash applied with conflicts — resolve them in the working tree".into(),
        ));
    }
    Ok(())
}

/// Apply a stash entry and remove it from the list — but only when the apply is
/// clean. libgit2's `stash_pop` drops the entry even on a conflicting apply
/// (silent data loss); this instead applies, and drops only if there were no
/// conflicts, keeping the entry so the user can retry (matching `git stash pop`).
pub fn stash_pop(repo: &mut Repository, index: usize) -> Result<(), CommitmentError> {
    let mut opts = StashApplyOptions::new();
    repo.stash_apply(index, Some(&mut opts))?;
    if repo.index()?.has_conflicts() {
        return Err(CommitmentError::InvalidPath(
            "stash pop left conflicts — the stash was kept; resolve the conflicts".into(),
        ));
    }
    repo.stash_drop(index)?;
    Ok(())
}

/// Discard a stash entry.
pub fn stash_drop(repo: &mut Repository, index: usize) -> Result<(), CommitmentError> {
    repo.stash_drop(index)?;
    Ok(())
}

/// Put a dropped stash back, on top of the list (Undo after deleting one):
/// what `git stash store` does. The commit is still there until git cleans up
/// unreachable objects.
pub fn stash_restore(repo: &Repository, oid: &str, message: &str) -> Result<(), CommitmentError> {
    let oid = git2::Oid::from_str(oid)?;
    // A stash is a merge commit of the working tree; refuse anything else.
    let commit = repo.find_commit(oid).map_err(|_| {
        CommitmentError::Refused("That stash is gone for good; it can't be put back.".into())
    })?;
    if commit.parent_count() < 2 {
        return Err(CommitmentError::Refused(
            "That commit isn't a stash.".into(),
        ));
    }
    repo.reference("refs/stash", oid, true, message)?;
    // libgit2 only logs refs/stash once it has a log: make sure the list
    // (which is that log) has this stash on top.
    let mut log = repo.reflog("refs/stash")?;
    if log.get(0).map(|e| e.id_new()) != Some(oid) {
        let sig = stasher(repo)?;
        log.append(oid, &sig, Some(message))?;
        log.write()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_dropped_stash_can_be_put_back() {
        let (_tmp, path) = init_repo();
        let mut repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "one\n", "init");
        write_file(repo.workdir().unwrap(), "a.txt", "two\n");
        stash_save(&mut repo, Some("first"), false).unwrap();
        write_file(repo.workdir().unwrap(), "a.txt", "three\n");
        stash_save(&mut repo, Some("second"), false).unwrap();

        // One of two, then the last one.
        for _ in 0..2 {
            let list = stash_list(&mut repo).unwrap();
            let gone = list.last().unwrap().clone();
            stash_drop(&mut repo, gone.index).unwrap();
            assert_eq!(stash_list(&mut repo).unwrap().len(), list.len() - 1);
            stash_restore(&repo, &gone.oid, &gone.message).unwrap();
            let back = stash_list(&mut repo).unwrap();
            assert_eq!(back.len(), list.len());
            assert_eq!(back[0].oid, gone.oid);
            assert_eq!(back[0].message, gone.message);
            stash_drop(&mut repo, 0).unwrap();
        }
        assert!(stash_list(&mut repo).unwrap().is_empty());
        let head = repo.head().unwrap().target().unwrap().to_string();
        assert!(stash_restore(&repo, &head, "x").is_err());
    }

    use super::*;
    use crate::git::status::get_status;
    use crate::git::test_support::{commit_file, init_repo, write_file};

    fn stage(repo: &Repository, rel: &str) {
        let mut index = repo.index().unwrap();
        index.add_path(std::path::Path::new(rel)).unwrap();
        index.write().unwrap();
    }

    #[test]
    fn stashes_only_the_files_asked_for() {
        let (_tmp, path) = init_repo();
        let mut repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "a\n", "init");
        commit_file(&repo, "b.txt", "b\n", "more");
        let root = repo.workdir().unwrap().to_path_buf();
        write_file(&root, "a.txt", "a2\n");
        write_file(&root, "b.txt", "b2\n");
        let opts = StashOptions {
            paths: vec!["a.txt".into()],
            ..Default::default()
        };
        stash_save_with(&mut repo, Some("just a"), &opts).unwrap();
        assert_eq!(read(&repo, "a.txt"), "a\n");
        assert_eq!(read(&repo, "b.txt"), "b2\n");
        stash_pop(&mut repo, 0).unwrap();
        assert_eq!(read(&repo, "a.txt"), "a2\n");
        // A file with nothing to stash says so.
        let none = StashOptions {
            paths: vec!["b-not-here.txt".into()],
            ..Default::default()
        };
        assert!(stash_save_with(&mut repo, None, &none).is_err());
    }

    #[test]
    fn keep_index_stashes_all_but_leaves_the_staged_changes() {
        let (_tmp, path) = init_repo();
        let mut repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "a\n", "init");
        commit_file(&repo, "b.txt", "b\n", "more");
        let root = repo.workdir().unwrap().to_path_buf();
        write_file(&root, "a.txt", "a2\n");
        stage(&repo, "a.txt");
        write_file(&root, "b.txt", "b2\n");
        let opts = StashOptions {
            keep_index: true,
            ..Default::default()
        };
        stash_save_with(&mut repo, None, &opts).unwrap();
        let status = get_status(&repo).unwrap();
        assert_eq!(status.staged.len(), 1);
        assert!(status.unstaged.is_empty());
        assert_eq!(read(&repo, "b.txt"), "b\n");
        assert_eq!(stash_list(&mut repo).unwrap().len(), 1);
    }

    #[test]
    fn staged_only_stashes_the_staged_and_leaves_the_rest() {
        let (_tmp, path) = init_repo();
        let mut repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "1\n2\n3\n4\n5\n6\n7\n8\n", "init");
        commit_file(&repo, "b.txt", "b\n", "more");
        let root = repo.workdir().unwrap().to_path_buf();
        // a.txt: line 1 staged, line 8 changed but not staged.
        write_file(&root, "a.txt", "ONE\n2\n3\n4\n5\n6\n7\n8\n");
        stage(&repo, "a.txt");
        write_file(&root, "a.txt", "ONE\n2\n3\n4\n5\n6\n7\nEIGHT\n");
        write_file(&root, "b.txt", "b2\n");

        let opts = StashOptions {
            staged_only: true,
            ..Default::default()
        };
        stash_save_with(&mut repo, Some("staged bit"), &opts).unwrap();
        // Nothing staged; the unstaged edits are still here.
        let status = get_status(&repo).unwrap();
        assert!(status.staged.is_empty());
        assert_eq!(read(&repo, "a.txt"), "1\n2\n3\n4\n5\n6\n7\nEIGHT\n");
        assert_eq!(read(&repo, "b.txt"), "b2\n");
        let list = stash_list(&mut repo).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(
            list[0].message,
            format!(
                "On {}: staged bit",
                repo.head().unwrap().shorthand().unwrap()
            )
        );

        // The stash holds just the staged change.
        let stash = repo
            .find_commit(git2::Oid::from_str(&list[0].oid).unwrap())
            .unwrap();
        let blob = stash
            .tree()
            .unwrap()
            .get_path(std::path::Path::new("a.txt"))
            .unwrap();
        let text = repo.find_blob(blob.id()).unwrap().content().to_vec();
        assert_eq!(
            String::from_utf8(text).unwrap(),
            "ONE\n2\n3\n4\n5\n6\n7\n8\n"
        );
        assert_eq!(stash.parent_count(), 2);
        drop(stash);

        // With nothing staged it's refused.
        assert!(stash_save_with(&mut repo, None, &opts).is_err());
    }

    #[test]
    fn save_stashes_changes_and_cleans_worktree() {
        let (_tmp, path) = init_repo();
        let mut repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "one\n", "init");
        write_file(repo.workdir().unwrap(), "a.txt", "one\ntwo\n");

        stash_save(&mut repo, Some("wip"), false).unwrap();

        // Working tree is clean after stashing.
        let status = get_status(&repo).unwrap();
        assert!(status.unstaged.is_empty());
        assert!(status.staged.is_empty());

        let list = stash_list(&mut repo).unwrap();
        assert_eq!(list.len(), 1);
        assert!(list[0].message.contains("wip"));
    }

    #[test]
    fn apply_restores_changes_and_keeps_entry() {
        let (_tmp, path) = init_repo();
        let mut repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "one\n", "init");
        write_file(repo.workdir().unwrap(), "a.txt", "one\ntwo\n");
        stash_save(&mut repo, None, false).unwrap();

        stash_apply(&mut repo, 0).unwrap();

        let content = std::fs::read_to_string(repo.workdir().unwrap().join("a.txt")).unwrap();
        assert_eq!(content, "one\ntwo\n");
        assert_eq!(stash_list(&mut repo).unwrap().len(), 1);
    }

    #[test]
    fn pop_restores_and_removes_entry() {
        let (_tmp, path) = init_repo();
        let mut repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "one\n", "init");
        write_file(repo.workdir().unwrap(), "a.txt", "one\ntwo\n");
        stash_save(&mut repo, None, false).unwrap();

        stash_pop(&mut repo, 0).unwrap();

        assert!(stash_list(&mut repo).unwrap().is_empty());
        let content = std::fs::read_to_string(repo.workdir().unwrap().join("a.txt")).unwrap();
        assert_eq!(content, "one\ntwo\n");
    }

    #[test]
    fn drop_removes_without_restoring() {
        let (_tmp, path) = init_repo();
        let mut repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "one\n", "init");
        write_file(repo.workdir().unwrap(), "a.txt", "one\ntwo\n");
        stash_save(&mut repo, None, false).unwrap();

        stash_drop(&mut repo, 0).unwrap();

        assert!(stash_list(&mut repo).unwrap().is_empty());
        // Change was NOT restored.
        let content = std::fs::read_to_string(repo.workdir().unwrap().join("a.txt")).unwrap();
        assert_eq!(content, "one\n");
    }

    #[test]
    fn include_untracked_stashes_new_files() {
        let (_tmp, path) = init_repo();
        let mut repo = Repository::open(&path).unwrap();
        commit_file(&repo, "seed", "x", "seed");
        write_file(repo.workdir().unwrap(), "new.txt", "fresh");

        stash_save(&mut repo, Some("with untracked"), true).unwrap();

        assert!(!repo.workdir().unwrap().join("new.txt").exists());
        stash_pop(&mut repo, 0).unwrap();
        assert!(repo.workdir().unwrap().join("new.txt").exists());
    }

    fn read(repo: &Repository, rel: &str) -> String {
        std::fs::read_to_string(repo.workdir().unwrap().join(rel)).unwrap()
    }

    #[test]
    fn save_with_nothing_to_stash_is_an_error() {
        let (_tmp, path) = init_repo();
        let mut repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "one\n", "init");
        assert!(stash_save(&mut repo, None, false).is_err());
        assert!(stash_list(&mut repo).unwrap().is_empty());
    }

    #[test]
    fn save_without_untracked_leaves_new_files_in_place() {
        let (_tmp, path) = init_repo();
        let mut repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "one\n", "init");
        write_file(repo.workdir().unwrap(), "a.txt", "edited\n");
        write_file(repo.workdir().unwrap(), "new.txt", "fresh\n");

        stash_save(&mut repo, None, false).unwrap();
        assert_eq!(read(&repo, "a.txt"), "one\n");
        assert_eq!(read(&repo, "new.txt"), "fresh\n");
    }

    #[test]
    fn list_is_newest_first_with_matching_oids() {
        let (_tmp, path) = init_repo();
        let mut repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "one\n", "init");
        write_file(repo.workdir().unwrap(), "a.txt", "first\n");
        let older = stash_save(&mut repo, Some("older"), false).unwrap();
        write_file(repo.workdir().unwrap(), "a.txt", "second\n");
        let newer = stash_save(&mut repo, Some("newer"), false).unwrap();

        let list = stash_list(&mut repo).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!((list[0].index, list[0].oid.as_str()), (0, newer.as_str()));
        assert_eq!((list[1].index, list[1].oid.as_str()), (1, older.as_str()));
        assert!(list[0].message.contains("newer"));
        assert!(list[1].message.contains("older"));
    }

    #[test]
    fn save_without_a_message_uses_gits_wip_message() {
        let (_tmp, path) = init_repo();
        let mut repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "one\n", "init");
        write_file(repo.workdir().unwrap(), "a.txt", "edited\n");
        stash_save(&mut repo, None, false).unwrap();
        let list = stash_list(&mut repo).unwrap();
        assert!(
            list[0].message.starts_with("WIP on "),
            "{}",
            list[0].message
        );
    }

    #[test]
    fn pop_and_drop_by_index_leave_the_other_entries() {
        let (_tmp, path) = init_repo();
        let mut repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "one\n", "init");
        write_file(repo.workdir().unwrap(), "a.txt", "first\n");
        stash_save(&mut repo, Some("first"), false).unwrap();
        write_file(repo.workdir().unwrap(), "b.txt", "untracked\n");
        stash_save(&mut repo, Some("second"), true).unwrap();
        write_file(repo.workdir().unwrap(), "a.txt", "third\n");
        stash_save(&mut repo, Some("third"), false).unwrap();

        // Pop the oldest (index 2): its change comes back; the others stay.
        stash_pop(&mut repo, 2).unwrap();
        assert_eq!(read(&repo, "a.txt"), "first\n");
        let messages: Vec<String> = stash_list(&mut repo)
            .unwrap()
            .into_iter()
            .map(|e| e.message)
            .collect();
        assert_eq!(messages.len(), 2);
        assert!(messages[0].contains("third") && messages[1].contains("second"));

        stash_drop(&mut repo, 0).unwrap();
        let list = stash_list(&mut repo).unwrap();
        assert_eq!(list.len(), 1);
        assert!(list[0].message.contains("second"));
        assert_eq!(list[0].index, 0);
    }

    #[test]
    fn out_of_range_indexes_are_errors() {
        let (_tmp, path) = init_repo();
        let mut repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "one\n", "init");
        write_file(repo.workdir().unwrap(), "a.txt", "edited\n");
        stash_save(&mut repo, None, false).unwrap();

        assert!(stash_apply(&mut repo, 1).is_err());
        assert!(stash_pop(&mut repo, 1).is_err());
        assert!(stash_drop(&mut repo, 1).is_err());
        assert_eq!(stash_list(&mut repo).unwrap().len(), 1);
        assert_eq!(read(&repo, "a.txt"), "one\n");
    }

    #[test]
    fn apply_over_a_conflicting_edit_is_refused_and_keeps_the_entry() {
        let (_tmp, path) = init_repo();
        let mut repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "one\n", "init");
        write_file(repo.workdir().unwrap(), "a.txt", "stashed\n");
        stash_save(&mut repo, None, false).unwrap();
        // An uncommitted edit to the same file.
        write_file(repo.workdir().unwrap(), "a.txt", "mine\n");

        assert!(stash_apply(&mut repo, 0).is_err());
        assert!(stash_pop(&mut repo, 0).is_err());
        assert_eq!(read(&repo, "a.txt"), "mine\n");
        assert_eq!(stash_list(&mut repo).unwrap().len(), 1);
    }

    #[test]
    fn pop_onto_a_conflicting_commit_keeps_the_entry() {
        let (_tmp, path) = init_repo();
        let mut repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "base\n", "init");
        write_file(repo.workdir().unwrap(), "a.txt", "stashed\n");
        stash_save(&mut repo, None, false).unwrap();
        // A committed change to the same line.
        commit_file(&repo, "a.txt", "committed\n", "later");

        let err = stash_pop(&mut repo, 0).unwrap_err();
        assert!(err.to_string().contains("stash was kept"), "{err}");
        assert_eq!(stash_list(&mut repo).unwrap().len(), 1);
        assert!(repo.index().unwrap().has_conflicts());
        let text = read(&repo, "a.txt");
        assert!(
            text.contains("stashed") && text.contains("committed"),
            "{text}"
        );
    }
}
