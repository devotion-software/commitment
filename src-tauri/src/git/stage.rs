//! Whole-file staging, unstaging and discard.
//!
//! Hunk/line-level staging lands in M3; this module covers the M1 whole-file
//! operations that back `stage_file`, `unstage_file` and `discard_changes`.

use git2::build::CheckoutBuilder;
use git2::Repository;
use std::path::Path;

use crate::error::CommitmentError;

/// Whether something is at `path`: a file, or a symlink even when what it
/// points to is gone (`Path::exists` follows the link, so a broken one would
/// count as deleted).
pub(crate) fn on_disk(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

/// Stage a path: add it to the index, or record its deletion if it no longer
/// exists in the working tree (matching `git add` semantics).
pub fn stage_file(repo: &Repository, rel_path: &str) -> Result<(), CommitmentError> {
    if super::lfs::uses_lfs(repo) && super::lfs::is_lfs_path(repo, rel_path) {
        // libgit2 would stage the whole file, not an LFS pointer.
        super::lfs::stage_with_git(repo, &[&rel_path.to_string()])?;
        return reread_index(repo);
    }
    let mut index = repo.index()?;
    let path = Path::new(rel_path);
    let workdir_file = repo.workdir().map(|w| w.join(rel_path));
    let exists = workdir_file.as_deref().is_some_and(on_disk);

    if exists {
        index.add_path(path)?;
    } else {
        // Deleted from the working tree — stage the deletion.
        index.remove_path(path)?;
    }
    index.write()?;
    Ok(())
}

/// Stage several paths with one index write (Stage all).
pub fn stage_files(repo: &Repository, rel_paths: &[String]) -> Result<(), CommitmentError> {
    let lfs = super::lfs::lfs_paths(repo, rel_paths);
    let mut index = repo.index()?;
    let workdir = repo.workdir().map(Path::to_path_buf);
    for rel in rel_paths {
        if lfs.contains(&rel) {
            continue;
        }
        let path = Path::new(rel);
        let exists = workdir.as_ref().is_some_and(|w| on_disk(&w.join(rel)));
        if exists {
            index.add_path(path)?;
        } else {
            index.remove_path(path)?;
        }
    }
    index.write()?;
    if !lfs.is_empty() {
        super::lfs::stage_with_git(repo, &lfs)?;
        reread_index(repo)?;
    }
    Ok(())
}

/// Pick up an index git itself just wrote (libgit2 keeps its own copy).
fn reread_index(repo: &Repository) -> Result<(), CommitmentError> {
    repo.index()?.read(true)?;
    Ok(())
}

/// Unstage several paths (Unstage all): one reset for the paths in HEAD, one
/// index write for those that aren't.
pub fn unstage_files(repo: &Repository, rel_paths: &[String]) -> Result<(), CommitmentError> {
    let head_commit = match repo.head() {
        Ok(head) => Some(head.peel_to_commit()?),
        Err(e) if e.code() == git2::ErrorCode::UnbornBranch => None,
        Err(e) => return Err(e.into()),
    };
    let head_tree = head_commit.as_ref().map(|c| c.tree()).transpose()?;
    let (in_head, not_in_head): (Vec<&String>, Vec<&String>) = rel_paths.iter().partition(|p| {
        head_tree
            .as_ref()
            .is_some_and(|t| t.get_path(Path::new(p)).is_ok())
    });
    if let (Some(commit), false) = (&head_commit, in_head.is_empty()) {
        repo.reset_default(
            Some(commit.as_object()),
            in_head.iter().map(|p| Path::new(p.as_str())),
        )?;
    }
    if !not_in_head.is_empty() {
        let mut index = repo.index()?;
        for p in not_in_head {
            if index.get_path(Path::new(p), 0).is_some() {
                index.remove_path(Path::new(p))?;
            }
        }
        index.write()?;
    }
    Ok(())
}

/// Unstage a path: reset its index entry back to the HEAD version. A path that
/// exists in HEAD is reset to that version; a path absent from HEAD is removed
/// from the index. A path that is in neither HEAD nor the index (purely
/// untracked) is already unstaged, so this is a no-op — `reset_default` would
/// otherwise error with "index does not contain <path>".
pub fn unstage_file(repo: &Repository, rel_path: &str) -> Result<(), CommitmentError> {
    let path = Path::new(rel_path);
    let in_index = repo.index()?.get_path(path, 0).is_some();
    match repo.head() {
        Ok(head) => {
            let head_commit = head.peel_to_commit()?;
            let in_head = head_commit.tree()?.get_path(path).is_ok();
            if in_head {
                repo.reset_default(Some(head_commit.as_object()), [path])?;
            } else if in_index {
                let mut index = repo.index()?;
                index.remove_path(path)?;
                index.write()?;
            }
        }
        Err(e) if e.code() == git2::ErrorCode::UnbornBranch => {
            if in_index {
                let mut index = repo.index()?;
                index.remove_path(path)?;
                index.write()?;
            }
        }
        Err(e) => return Err(e.into()),
    }
    Ok(())
}

/// Discard working-tree changes for a path (destructive). Tracked files are
/// unstaged edits are restored from the index (`git restore <file>`), so staged
/// content is preserved; purely-untracked files are deleted from disk.
pub fn discard_changes(repo: &Repository, rel_path: &str) -> Result<(), CommitmentError> {
    let full = crate::git::workdir_file(repo, rel_path)?;
    let path = Path::new(rel_path);
    // A purely untracked file (in the working tree but not the index) is deleted.
    let untracked = repo
        .status_file(path)
        .map(|s| s.contains(git2::Status::WT_NEW) && !s.contains(git2::Status::INDEX_NEW))
        .unwrap_or(false);

    if untracked {
        if full.exists() {
            std::fs::remove_file(full).map_err(CommitmentError::Io)?;
        }
        return Ok(());
    }

    // Tracked: restore the working-tree file from the INDEX, discarding only the
    // unstaged edits. Reverting to HEAD instead would blow away staged content
    // and leave the index/worktree inconsistent.
    let mut index = repo.index()?;
    let mut checkout = CheckoutBuilder::new();
    checkout
        .force()
        .update_index(false)
        .path(rel_path)
        .remove_untracked(false);
    repo.checkout_index(Some(&mut index), Some(&mut checkout))?;
    Ok(())
}

/// Discard several paths at once. With `staged_too`, their staged changes go
/// as well (each path is unstaged first, so a newly added file is deleted and
/// a staged deletion is restored) — every uncommitted change to them is gone.
/// Without it, only unstaged edits go, as [`discard_changes`].
pub fn discard_files(
    repo: &Repository,
    rel_paths: &[String],
    staged_too: bool,
) -> Result<(), CommitmentError> {
    if staged_too {
        unstage_files(repo, rel_paths)?;
    }
    for rel in rel_paths {
        discard_changes(repo, rel)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::status::get_status;
    use crate::git::test_support::{commit_file, init_repo, write_file};

    #[test]
    fn stage_file_moves_new_file_to_index() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "seed", "x", "seed");
        write_file(repo.workdir().unwrap(), "a.txt", "hi");

        stage_file(&repo, "a.txt").unwrap();

        let status = get_status(&repo).unwrap();
        assert_eq!(status.staged.len(), 1);
        assert_eq!(status.staged[0].path, "a.txt");
        assert!(status.unstaged.is_empty());
    }

    #[test]
    fn stage_files_and_unstage_files_move_several_at_once() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "seed", "x", "seed");
        let w = repo.workdir().unwrap().to_path_buf();
        write_file(&w, "a.txt", "a");
        write_file(&w, "seed", "changed");
        std::fs::remove_file(w.join("seed")).unwrap();
        let files = vec!["a.txt".to_string(), "seed".to_string()];

        stage_files(&repo, &files).unwrap();
        let status = get_status(&repo).unwrap();
        assert_eq!(status.staged.len(), 2);
        assert!(status.unstaged.is_empty());

        unstage_files(&repo, &files).unwrap();
        let status = get_status(&repo).unwrap();
        assert!(status.staged.is_empty());
        assert_eq!(status.unstaged.len(), 2);
    }

    #[test]
    fn unstage_file_moves_back_to_worktree() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "seed", "x", "seed");
        write_file(repo.workdir().unwrap(), "a.txt", "hi");
        stage_file(&repo, "a.txt").unwrap();

        unstage_file(&repo, "a.txt").unwrap();

        let status = get_status(&repo).unwrap();
        assert!(status.staged.is_empty());
        assert_eq!(status.unstaged.len(), 1);
        assert_eq!(status.unstaged[0].path, "a.txt");
    }

    #[test]
    fn stage_deleted_file_records_deletion() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "content", "add a");
        std::fs::remove_file(repo.workdir().unwrap().join("a.txt")).unwrap();

        stage_file(&repo, "a.txt").unwrap();

        let status = get_status(&repo).unwrap();
        assert_eq!(status.staged.len(), 1);
        assert_eq!(
            status.staged[0].status,
            crate::git::dto::FileStatus::Deleted
        );
    }

    #[test]
    fn discard_restores_modified_tracked_file() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "original\n", "init");
        write_file(repo.workdir().unwrap(), "a.txt", "tampered\n");

        discard_changes(&repo, "a.txt").unwrap();

        let restored = std::fs::read_to_string(repo.workdir().unwrap().join("a.txt")).unwrap();
        assert_eq!(restored, "original\n");
        let status = get_status(&repo).unwrap();
        assert!(status.unstaged.is_empty());
    }

    #[test]
    fn discard_deletes_untracked_file() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "seed", "x", "seed");
        write_file(repo.workdir().unwrap(), "junk.txt", "temp");

        discard_changes(&repo, "junk.txt").unwrap();

        assert!(!repo.workdir().unwrap().join("junk.txt").exists());
    }

    #[test]
    fn discard_files_can_take_staged_changes_too() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "one\n", "first");
        commit_file(&repo, "b.txt", "one\n", "second");
        // a.txt: staged edit plus an unstaged one; b.txt: unstaged edit;
        // c.txt: a new file, staged.
        write_file(Path::new(&path), "a.txt", "two\n");
        stage_file(&repo, "a.txt").unwrap();
        write_file(Path::new(&path), "a.txt", "three\n");
        write_file(Path::new(&path), "b.txt", "two\n");
        write_file(Path::new(&path), "c.txt", "new\n");
        stage_file(&repo, "c.txt").unwrap();

        // Unstaged only: a.txt keeps its staged edit.
        discard_files(&repo, &["a.txt".into(), "b.txt".into()], false).unwrap();
        let read = |f: &str| std::fs::read_to_string(Path::new(&path).join(f)).ok();
        assert_eq!(read("a.txt").as_deref(), Some("two\n"));
        assert_eq!(read("b.txt").as_deref(), Some("one\n"));

        // Everything: back to HEAD, and the new file is gone.
        discard_files(&repo, &["a.txt".into(), "c.txt".into()], true).unwrap();
        assert_eq!(read("a.txt").as_deref(), Some("one\n"));
        assert_eq!(read("c.txt"), None);
        let st = get_status(&repo).unwrap();
        assert!(st.staged.is_empty() && st.unstaged.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn a_broken_symlink_is_staged_as_a_link_not_a_deletion() {
        use crate::git::test_support::{commit_file, init_repo};
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "one\n", "First");
        let root = repo.workdir().unwrap().to_path_buf();
        std::os::unix::fs::symlink("missing-target", root.join("link")).unwrap();
        stage_file(&repo, "link").unwrap();
        let index = repo.index().unwrap();
        let entry = index.get_path(Path::new("link"), 0).expect("staged");
        assert_eq!(entry.mode, 0o120000, "staged as a symlink");
        std::os::unix::fs::symlink("gone-too", root.join("link2")).unwrap();
        stage_files(&repo, &["link2".to_string()]).unwrap();
        assert!(repo
            .index()
            .unwrap()
            .get_path(Path::new("link2"), 0)
            .is_some());
    }
}
