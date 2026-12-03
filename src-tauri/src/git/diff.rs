//! Diff computation for the changes/staging view.
//!
//! Two diff surfaces back the M1 changes view:
//!
//!   * unstaged — working tree vs index
//!   * staged   — index vs HEAD
//!
//! Both return the structured [`FileDiff`] for a single path.

use git2::{Diff, DiffOptions, Patch, Repository};

use super::dto::{DiffHunk, DiffLine, DiffLineKind, FileDiff, FileStatus};
use crate::error::CommitmentError;

pub(crate) fn delta_status(status: git2::Delta) -> FileStatus {
    match status {
        git2::Delta::Added | git2::Delta::Untracked => FileStatus::New,
        git2::Delta::Deleted => FileStatus::Deleted,
        git2::Delta::Renamed => FileStatus::Renamed,
        git2::Delta::Typechange => FileStatus::Typechange,
        git2::Delta::Conflicted => FileStatus::Conflicted,
        git2::Delta::Ignored => FileStatus::Ignored,
        _ => FileStatus::Modified,
    }
}

fn line_kind(origin: char) -> DiffLineKind {
    match origin {
        '+' => DiffLineKind::Addition,
        '-' => DiffLineKind::Deletion,
        _ => DiffLineKind::Context,
    }
}

/// Build the `FileDiff` for delta `idx` within `diff`.
fn file_diff_at(diff: &Diff, idx: usize) -> Result<FileDiff, CommitmentError> {
    let delta = diff
        .get_delta(idx)
        .ok_or_else(|| CommitmentError::InvalidPath(format!("no delta at index {idx}")))?;
    let new_path = delta
        .new_file()
        .path()
        .map(|p| p.to_string_lossy().into_owned());
    let old_path = delta
        .old_file()
        .path()
        .map(|p| p.to_string_lossy().into_owned());

    let status = delta_status(delta.status());
    let oid_of = |f: git2::DiffFile| {
        Some(f.id())
            .filter(|id| !id.is_zero())
            .map(|id| id.to_string())
    };
    let old_oid = oid_of(delta.old_file());
    let new_oid = oid_of(delta.new_file());

    // NB: libgit2 only populates a delta's BINARY flag once the content has been
    // loaded, which happens inside `Patch::from_diff`. Reading `delta.flags()`
    // beforehand always sees `false`, so the binary check must come from the
    // patch's own delta afterwards (a binary delta yields a patch with zero
    // hunks, not `None`).
    let patch = Patch::from_diff(diff, idx)?;
    let mut hunks = Vec::new();
    let binary;

    if let Some(patch) = patch {
        binary = patch.delta().flags().contains(git2::DiffFlags::BINARY);
        let num_hunks = patch.num_hunks();
        for h in 0..num_hunks {
            let (hunk, line_count) = patch.hunk(h)?;
            let mut lines = Vec::with_capacity(line_count);
            for l in 0..line_count {
                let line = patch.line_in_hunk(h, l)?;
                let content = String::from_utf8_lossy(line.content()).into_owned();
                lines.push(DiffLine {
                    kind: line_kind(line.origin()),
                    old_lineno: line.old_lineno(),
                    new_lineno: line.new_lineno(),
                    content,
                    staged: false,
                });
            }
            hunks.push(DiffHunk {
                header: String::from_utf8_lossy(hunk.header()).into_owned(),
                old_start: hunk.old_start(),
                old_lines: hunk.old_lines(),
                new_start: hunk.new_start(),
                new_lines: hunk.new_lines(),
                lines,
            });
        }
    } else {
        // No patch at all (e.g. a pure binary delta git couldn't textually diff).
        binary = true;
    }

    let path = new_path
        .clone()
        .unwrap_or_else(|| old_path.clone().unwrap_or_default());
    Ok(FileDiff {
        path,
        old_path: old_path.filter(|op| Some(op.as_str()) != new_path.as_deref()),
        status,
        binary,
        hunks,
        old_oid,
        new_oid,
    })
}

/// Build the `FileDiff` for `rel_path` out of an existing `Diff`, or `None` if
/// the path is not part of the diff.
pub(crate) fn build_file_diff(
    diff: &Diff,
    rel_path: &str,
) -> Result<Option<FileDiff>, CommitmentError> {
    for (idx, delta) in diff.deltas().enumerate() {
        let new_path = delta
            .new_file()
            .path()
            .map(|p| p.to_string_lossy().into_owned());
        let old_path = delta
            .old_file()
            .path()
            .map(|p| p.to_string_lossy().into_owned());
        let matches =
            new_path.as_deref() == Some(rel_path) || old_path.as_deref() == Some(rel_path);
        if !matches {
            continue;
        }
        return Ok(Some(file_diff_at(diff, idx)?));
    }
    Ok(None)
}

/// Build `FileDiff`s for every delta in `diff` (stashes, staged snapshots).
pub fn build_all_file_diffs(diff: &Diff) -> Result<Vec<FileDiff>, CommitmentError> {
    let count = diff.deltas().count();
    let mut out = Vec::with_capacity(count);
    for idx in 0..count {
        out.push(file_diff_at(diff, idx)?);
    }
    Ok(out)
}

/// Largest image the diff viewer will load, per side.
const IMAGE_MAX_BYTES: usize = 50 * 1024 * 1024;

/// One side of an image diff: the blob `oid` if it's in the repository, else
/// (when `file` is given) the working-tree file at that repo-relative path —
/// the new side of an unstaged change, whose id git hashed but never stored.
pub fn read_image(
    repo: &Repository,
    oid: Option<&str>,
    file: Option<&str>,
) -> Result<Vec<u8>, CommitmentError> {
    if let Some(oid) = oid {
        if let Ok(blob) = repo.find_blob(git2::Oid::from_str(oid)?) {
            if blob.size() > IMAGE_MAX_BYTES {
                return Err(CommitmentError::InvalidPath(
                    "image is too large to show".into(),
                ));
            }
            return Ok(blob.content().to_vec());
        }
    }
    let file = file.ok_or_else(|| CommitmentError::InvalidPath("no such image".into()))?;
    let rel = std::path::Path::new(file);
    // Only a plain path inside the working tree: no absolute paths or `..`.
    if !rel
        .components()
        .all(|c| matches!(c, std::path::Component::Normal(_)))
    {
        return Err(CommitmentError::InvalidPath(file.to_string()));
    }
    let workdir = repo
        .workdir()
        .ok_or_else(|| CommitmentError::InvalidPath("bare repository".into()))?;
    let full = workdir.join(rel);
    if std::fs::metadata(&full)?.len() > IMAGE_MAX_BYTES as u64 {
        return Err(CommitmentError::InvalidPath(
            "image is too large to show".into(),
        ));
    }
    Ok(std::fs::read(full)?)
}

pub(crate) fn diff_options(rel_path: &str) -> DiffOptions {
    let mut opts = DiffOptions::new();
    opts.include_untracked(true)
        .recurse_untracked_dirs(true)
        .show_untracked_content(true)
        .pathspec(rel_path)
        .disable_pathspec_match(true)
        .context_lines(3);
    opts
}

/// Diff the working tree against the index for a single path (unstaged changes).
pub fn diff_unstaged(repo: &Repository, rel_path: &str) -> Result<FileDiff, CommitmentError> {
    let mut opts = diff_options(rel_path);
    let diff = repo.diff_index_to_workdir(None, Some(&mut opts))?;
    build_file_diff(&diff, rel_path)?
        .ok_or_else(|| CommitmentError::InvalidPath(format!("no unstaged changes for {rel_path}")))
}

/// Diff the index against HEAD for a single path (staged changes). On an unborn
/// branch, everything in the index is shown as added.
pub fn diff_staged(repo: &Repository, rel_path: &str) -> Result<FileDiff, CommitmentError> {
    let mut opts = diff_options(rel_path);
    let head_tree = match repo.head() {
        Ok(head) => Some(head.peel_to_tree()?),
        Err(e) if e.code() == git2::ErrorCode::UnbornBranch => None,
        Err(e) => return Err(e.into()),
    };
    let index = repo.index()?;
    let diff = repo.diff_tree_to_index(head_tree.as_ref(), Some(&index), Some(&mut opts))?;
    build_file_diff(&diff, rel_path)?
        .ok_or_else(|| CommitmentError::InvalidPath(format!("no staged changes for {rel_path}")))
}

/// Diff every staged file against HEAD (used by the pre-commit secret scanner).
pub fn staged_diffs(repo: &Repository) -> Result<Vec<FileDiff>, CommitmentError> {
    let head_tree = match repo.head() {
        Ok(head) => Some(head.peel_to_tree()?),
        Err(e) if e.code() == git2::ErrorCode::UnbornBranch => None,
        Err(e) => return Err(e.into()),
    };
    let mut opts = DiffOptions::new();
    opts.context_lines(0);
    let index = repo.index()?;
    let diff = repo.diff_tree_to_index(head_tree.as_ref(), Some(&index), Some(&mut opts))?;
    build_all_file_diffs(&diff)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::stage::stage_file;
    use crate::git::test_support::{commit_file, init_repo, write_file};

    #[test]
    fn unstaged_diff_reports_added_lines() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "line1\n", "init");
        write_file(repo.workdir().unwrap(), "a.txt", "line1\nline2\n");

        let diff = diff_unstaged(&repo, "a.txt").unwrap();
        assert!(!diff.binary);
        assert_eq!(diff.hunks.len(), 1);
        let additions: Vec<_> = diff.hunks[0]
            .lines
            .iter()
            .filter(|l| l.kind == DiffLineKind::Addition)
            .collect();
        assert_eq!(additions.len(), 1);
        assert_eq!(additions[0].content, "line2\n");
    }

    #[test]
    fn staged_diff_reports_new_file() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "seed", "x", "seed");
        write_file(repo.workdir().unwrap(), "new.txt", "hello\nworld\n");
        stage_file(&repo, "new.txt").unwrap();

        let diff = diff_staged(&repo, "new.txt").unwrap();
        assert_eq!(diff.status, FileStatus::New);
        let additions = diff.hunks[0]
            .lines
            .iter()
            .filter(|l| l.kind == DiffLineKind::Addition)
            .count();
        assert_eq!(additions, 2);
    }

    #[test]
    fn untracked_file_diffs_as_unstaged() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "seed", "x", "seed");
        write_file(repo.workdir().unwrap(), "u.txt", "fresh\n");

        let diff = diff_unstaged(&repo, "u.txt").unwrap();
        assert_eq!(diff.status, FileStatus::New);
    }

    #[test]
    fn missing_path_errors() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "x\n", "init");
        let err = diff_unstaged(&repo, "a.txt").unwrap_err();
        assert!(matches!(err, CommitmentError::InvalidPath(_)));
    }

    #[test]
    fn binary_file_is_flagged_binary() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        // Commit a binary blob (contains NUL bytes), then change it.
        let wd = repo.workdir().unwrap();
        std::fs::write(wd.join("img.bin"), [0u8, 1, 2, 0, 255, 0, 3]).unwrap();
        {
            let mut index = repo.index().unwrap();
            index.add_path(std::path::Path::new("img.bin")).unwrap();
            index.write().unwrap();
            let tree_id = index.write_tree().unwrap();
            let tree = repo.find_tree(tree_id).unwrap();
            let sig = crate::git::test_support::sig();
            repo.commit(Some("HEAD"), &sig, &sig, "add binary", &tree, &[])
                .unwrap();
        }
        std::fs::write(wd.join("img.bin"), [0u8, 9, 9, 0, 1, 0, 2, 7]).unwrap();

        let fd = diff_unstaged(&repo, "img.bin").unwrap();
        assert!(fd.binary, "modified binary file must be flagged binary");
        assert!(fd.hunks.is_empty(), "binary file has no textual hunks");

        // The image viewer reads both sides: the old one from its blob, the
        // new (unstored, working-tree) one from disk.
        let old = read_image(&repo, fd.old_oid.as_deref(), None).unwrap();
        assert_eq!(old, vec![0u8, 1, 2, 0, 255, 0, 3]);
        let new = read_image(&repo, fd.new_oid.as_deref(), Some("img.bin")).unwrap();
        assert_eq!(new, vec![0u8, 9, 9, 0, 1, 0, 2, 7]);
    }

    #[test]
    fn read_image_stays_inside_the_working_tree() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "seed", "x", "seed");
        for bad in ["../secret.png", "/etc/hosts", "a/../../b.png"] {
            let err = read_image(&repo, None, Some(bad)).unwrap_err();
            assert!(matches!(err, CommitmentError::InvalidPath(_)), "{bad}");
        }
    }

    #[test]
    fn untracked_binary_file_is_flagged_binary() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "seed", "x", "seed");
        std::fs::write(
            repo.workdir().unwrap().join("blob.bin"),
            [0u8, 1, 0, 2, 0, 3, 255],
        )
        .unwrap();
        let fd = diff_unstaged(&repo, "blob.bin").unwrap();
        assert!(fd.binary, "untracked binary file must be flagged binary");
    }
}
