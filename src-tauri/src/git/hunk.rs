//! Hunk- and line-level interactive staging (`git add -p`-style).
//!
//! Works by reconstructing a minimal unified-diff patch for the selected hunk
//! (optionally restricted to chosen lines), then applying it — forward to the
//! index to stage, or reversed to the index/working tree to unstage/discard.
//! This gives one symmetric code path for stage/unstage/discard at both hunk and
//! line granularity.
//!
//! New and deleted files have no meaningful sub-file split, so those fall back
//! to the whole-file operations in [`super::stage`].

use std::collections::HashSet;

use git2::{ApplyLocation, Diff, DiffOptions, Patch, Repository};

use super::stage;
use crate::error::CommitmentError;

/// One line to emit into a reconstructed patch.
struct Emitted {
    prefix: char,
    /// The line's bytes as they are in the file: never decoded, so a file
    /// in Latin-1 or Shift-JIS comes back byte for byte.
    content: Vec<u8>,
    no_newline: bool,
}

/// Classify a git2 diff line origin into a unified-diff prefix.
///
/// Only the three real content origins map to a prefix. libgit2's end-of-file
/// newline markers (`'='` ContextEOFNL, `'>'` AddEOFNL, `'<'` DelEOFNL) are NOT
/// content — their "content" is the literal `\ No newline at end of file` text —
/// so they are skipped. The missing trailing newline is instead detected from
/// the real content line (`!content.ends_with('\n')`).
fn classify(origin: char) -> Option<char> {
    match origin {
        ' ' => Some(' '),
        '+' => Some('+'),
        '-' => Some('-'),
        _ => None,
    }
}

/// Build the file diff (staged or unstaged) restricted to a single path.
fn file_diff<'a>(
    repo: &'a Repository,
    file: &str,
    staged: bool,
) -> Result<Diff<'a>, CommitmentError> {
    let mut opts = DiffOptions::new();
    opts.include_untracked(true)
        .recurse_untracked_dirs(true)
        .show_untracked_content(true)
        .pathspec(file)
        .disable_pathspec_match(true)
        .context_lines(3);
    let diff = if staged {
        let head_tree = match repo.head() {
            Ok(head) => Some(head.peel_to_tree()?),
            Err(e) if e.code() == git2::ErrorCode::UnbornBranch => None,
            Err(e) => return Err(e.into()),
        };
        let index = repo.index()?;
        repo.diff_tree_to_index(head_tree.as_ref(), Some(&index), Some(&mut opts))?
    } else {
        repo.diff_index_to_workdir(None, Some(&mut opts))?
    };
    Ok(diff)
}

/// Locate the delta index for `file` within `diff`, plus its status.
fn find_delta(diff: &Diff, file: &str) -> Option<(usize, git2::Delta)> {
    for (idx, delta) in diff.deltas().enumerate() {
        let new = delta
            .new_file()
            .path()
            .map(|p| p.to_string_lossy().into_owned());
        let old = delta
            .old_file()
            .path()
            .map(|p| p.to_string_lossy().into_owned());
        if new.as_deref() == Some(file) || old.as_deref() == Some(file) {
            return Some((idx, delta.status()));
        }
    }
    None
}

/// Reconstruct a unified-diff patch for one hunk of a file.
///
/// * `selected` — when `Some`, only these line ordinals (indices into the hunk's
///   lines) are included as changes; other +/- lines are dropped (additions) or
///   downgraded to context (deletions), à la `git add -p` line selection.
/// * `reverse` — flip the patch (swap +/- and old/new ranges) so applying it
///   undoes the change (unstage/discard).
fn build_patch(
    patch: &Patch,
    file: &str,
    hunk_index: usize,
    selected: Option<&HashSet<usize>>,
    reverse: bool,
) -> Result<Option<Vec<u8>>, CommitmentError> {
    let (hunk, line_count) = patch.hunk(hunk_index)?;

    let mut emitted: Vec<Emitted> = Vec::new();
    for l in 0..line_count {
        let line = patch.line_in_hunk(hunk_index, l)?;
        let Some(mut prefix) = classify(line.origin()) else {
            continue;
        };
        let content = line.content().to_vec();
        let no_newline = !content.ends_with(b"\n");

        if let Some(sel) = selected {
            if prefix != ' ' && !sel.contains(&l) {
                match prefix {
                    '+' => continue,     // unselected addition: drop
                    '-' => prefix = ' ', // unselected deletion: keep as context
                    _ => {}
                }
            }
        }
        emitted.push(Emitted {
            prefix,
            content,
            no_newline,
        });
    }

    // No actual change left to apply.
    if !emitted.iter().any(|e| e.prefix != ' ') {
        return Ok(None);
    }

    // A `\ No newline at end of file` marker is only valid after the last line
    // of a side. Line-selection can downgrade a no-trailing-newline EOF deletion
    // into a *context* line; if that context line is no longer last, its marker
    // would be stranded mid-hunk and the applied result would be corrupt
    // (adjacent lines concatenated). That selection is inherently
    // unrepresentable — reject it rather than emit a bad patch. (Deletion /
    // addition EOF lines that aren't last are the legitimate paired-replacement
    // case and are fine.)
    let last_idx = emitted.len() - 1;
    if emitted
        .iter()
        .enumerate()
        .any(|(i, e)| e.no_newline && e.prefix == ' ' && i != last_idx)
    {
        return Err(CommitmentError::InvalidPath(
            "cannot partially stage this change across a missing final newline — \
             stage or discard the whole hunk instead"
                .into(),
        ));
    }

    let old_count = emitted
        .iter()
        .filter(|e| e.prefix == ' ' || e.prefix == '-')
        .count();
    let new_count = emitted
        .iter()
        .filter(|e| e.prefix == ' ' || e.prefix == '+')
        .count();

    let mut out: Vec<u8> = Vec::new();
    out.extend_from_slice(format!("diff --git a/{file} b/{file}\n").as_bytes());
    out.extend_from_slice(format!("--- a/{file}\n").as_bytes());
    out.extend_from_slice(format!("+++ b/{file}\n").as_bytes());

    // The patch holds just this hunk, so its post-image starts where its
    // pre-image does — the diff's own other-side start already includes the
    // line shifts of every *earlier* hunk, which aren't in this patch, and
    // libgit2 rejects the mismatch ("hunk … did not apply"). Zero-length sides
    // name the line before the change (unified-diff convention).
    let (pre_start, pre_count, post_count) = if reverse {
        (hunk.new_start(), new_count, old_count)
    } else {
        (hunk.old_start(), old_count, new_count)
    };
    let first = pre_start as i64 + if pre_count == 0 { 1 } else { 0 };
    let post_start = (if post_count == 0 { first - 1 } else { first }).max(0);
    out.extend_from_slice(
        format!("@@ -{pre_start},{pre_count} +{post_start},{post_count} @@\n").as_bytes(),
    );

    for e in &emitted {
        let prefix = if reverse {
            match e.prefix {
                '+' => '-',
                '-' => '+',
                other => other,
            }
        } else {
            e.prefix
        };
        out.push(prefix as u8);
        out.extend_from_slice(&e.content);
        if !e.content.ends_with(b"\n") {
            out.push(b'\n');
        }
        if e.no_newline {
            out.extend_from_slice(b"\\ No newline at end of file\n");
        }
    }

    Ok(Some(out))
}

/// Apply a reconstructed patch to the given location.
fn apply(
    repo: &Repository,
    patch_text: &[u8],
    location: ApplyLocation,
) -> Result<(), CommitmentError> {
    let diff = Diff::from_buffer(patch_text)?;
    repo.apply(&diff, location, None)?;
    Ok(())
}

/// Core routine shared by all hunk/line operations.
fn operate(
    repo: &Repository,
    file: &str,
    hunk_index: usize,
    selected: Option<&HashSet<usize>>,
    staged_source: bool,
    reverse: bool,
    location: ApplyLocation,
) -> Result<(), CommitmentError> {
    let diff = file_diff(repo, file, staged_source)?;
    let (delta_idx, status) = find_delta(&diff, file)
        .ok_or_else(|| CommitmentError::InvalidPath(format!("no changes for {file}")))?;

    // New/deleted files: no sub-file granularity — do the whole file.
    if matches!(
        status,
        git2::Delta::Added | git2::Delta::Untracked | git2::Delta::Deleted
    ) {
        return whole_file_fallback(repo, file, staged_source, reverse, location);
    }

    let patch = Patch::from_diff(&diff, delta_idx)?
        .ok_or_else(|| CommitmentError::InvalidPath(format!("no textual diff for {file}")))?;
    if hunk_index >= patch.num_hunks() {
        return Err(CommitmentError::InvalidPath(format!(
            "hunk {hunk_index} out of range for {file}"
        )));
    }
    match build_patch(&patch, file, hunk_index, selected, reverse)? {
        Some(text) => apply(repo, &text, location),
        None => Ok(()),
    }
}

/// Whole-file fallback for new/deleted files.
fn whole_file_fallback(
    repo: &Repository,
    file: &str,
    staged_source: bool,
    reverse: bool,
    location: ApplyLocation,
) -> Result<(), CommitmentError> {
    match (staged_source, reverse, location) {
        // stage_* on an unstaged new/deleted file
        (false, false, ApplyLocation::Index) => stage::stage_file(repo, file),
        // unstage_* on a staged new/deleted file
        (true, true, ApplyLocation::Index) => stage::unstage_file(repo, file),
        // discard_* on an unstaged new/deleted file
        (false, true, ApplyLocation::WorkDir) => stage::discard_changes(repo, file),
        _ => Ok(()),
    }
}

// ── Public hunk operations ──────────────────────────────────────────────────

pub fn stage_hunk(repo: &Repository, file: &str, hunk_index: usize) -> Result<(), CommitmentError> {
    operate(
        repo,
        file,
        hunk_index,
        None,
        false,
        false,
        ApplyLocation::Index,
    )
}

pub fn unstage_hunk(
    repo: &Repository,
    file: &str,
    hunk_index: usize,
) -> Result<(), CommitmentError> {
    operate(
        repo,
        file,
        hunk_index,
        None,
        true,
        true,
        ApplyLocation::Index,
    )
}

pub fn discard_hunk(
    repo: &Repository,
    file: &str,
    hunk_index: usize,
) -> Result<(), CommitmentError> {
    operate(
        repo,
        file,
        hunk_index,
        None,
        false,
        true,
        ApplyLocation::WorkDir,
    )
}

// ── Public line operations ──────────────────────────────────────────────────

pub fn stage_lines(
    repo: &Repository,
    file: &str,
    hunk_index: usize,
    lines: &[usize],
) -> Result<(), CommitmentError> {
    let set: HashSet<usize> = lines.iter().copied().collect();
    operate(
        repo,
        file,
        hunk_index,
        Some(&set),
        false,
        false,
        ApplyLocation::Index,
    )
}

pub fn unstage_lines(
    repo: &Repository,
    file: &str,
    hunk_index: usize,
    lines: &[usize],
) -> Result<(), CommitmentError> {
    let set: HashSet<usize> = lines.iter().copied().collect();
    operate(
        repo,
        file,
        hunk_index,
        Some(&set),
        true,
        true,
        ApplyLocation::Index,
    )
}

pub fn discard_lines(
    repo: &Repository,
    file: &str,
    hunk_index: usize,
    lines: &[usize],
) -> Result<(), CommitmentError> {
    let set: HashSet<usize> = lines.iter().copied().collect();
    operate(
        repo,
        file,
        hunk_index,
        Some(&set),
        false,
        true,
        ApplyLocation::WorkDir,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::status::get_status;
    use crate::git::test_support::{commit_file, init_repo, write_file};

    /// Set up a repo whose single file has two separated changed regions, so a
    /// diff produces two distinct hunks.
    fn two_hunk_repo() -> (tempfile::TempDir, Repository) {
        let (tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let original: String = (1..=20).map(|n| format!("line{n}\n")).collect();
        commit_file(&repo, "f.txt", &original, "init");
        // Change line 2 and line 18 → two hunks with default 3 lines of context.
        let mut lines: Vec<String> = (1..=20).map(|n| format!("line{n}\n")).collect();
        lines[1] = "line2-CHANGED\n".to_string();
        lines[17] = "line18-CHANGED\n".to_string();
        write_file(repo.workdir().unwrap(), "f.txt", &lines.concat());
        (tmp, repo)
    }

    #[test]
    fn stage_hunk_stages_only_that_region() {
        let (_tmp, repo) = two_hunk_repo();
        // Two hunks expected.
        let fd = crate::git::diff::diff_unstaged(&repo, "f.txt").unwrap();
        assert_eq!(fd.hunks.len(), 2);

        stage_hunk(&repo, "f.txt", 0).unwrap();

        // The file is now both staged (hunk 0) and unstaged (hunk 1).
        let status = get_status(&repo).unwrap();
        assert!(status.staged.iter().any(|e| e.path == "f.txt"));
        assert!(status.unstaged.iter().any(|e| e.path == "f.txt"));

        // Staged side has exactly one hunk (the first change).
        let staged = crate::git::diff::diff_staged(&repo, "f.txt").unwrap();
        assert_eq!(staged.hunks.len(), 1);
        assert!(staged.hunks[0]
            .lines
            .iter()
            .any(|l| l.content.contains("line2-CHANGED")));
    }

    /// Regression: staging a later hunk when an earlier one changes the line
    /// count (and isn't staged) used to fail with "hunk … did not apply".
    #[test]
    fn stage_later_hunk_after_earlier_insertion() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let original: String = (1..=30).map(|n| format!("line{n}\n")).collect();
        commit_file(&repo, "f.txt", &original, "init");
        let modified = original
            .replace("line2\n", "line2\nnew a\nnew b\nnew c\n")
            .replace("line27\n", "line27-CHANGED\n");
        write_file(repo.workdir().unwrap(), "f.txt", &modified);

        stage_hunk(&repo, "f.txt", 1).unwrap();
        let staged = crate::git::diff::diff_staged(&repo, "f.txt").unwrap();
        assert_eq!(staged.hunks.len(), 1);
        assert!(staged.hunks[0]
            .lines
            .iter()
            .any(|l| l.content.contains("line27-CHANGED")));
    }

    #[test]
    fn unstage_hunk_reverses_a_staged_hunk() {
        let (_tmp, repo) = two_hunk_repo();
        stage_hunk(&repo, "f.txt", 0).unwrap();
        stage_hunk(&repo, "f.txt", 0).unwrap(); // now the (new first) remaining hunk
                                                // Everything staged now.
        assert!(crate::git::diff::diff_unstaged(&repo, "f.txt").is_err());

        // Unstage the first staged hunk again.
        unstage_hunk(&repo, "f.txt", 0).unwrap();
        let status = get_status(&repo).unwrap();
        assert!(status.staged.iter().any(|e| e.path == "f.txt"));
        assert!(status.unstaged.iter().any(|e| e.path == "f.txt"));
    }

    #[test]
    fn discard_hunk_reverts_working_tree_region() {
        let (_tmp, repo) = two_hunk_repo();
        discard_hunk(&repo, "f.txt", 0).unwrap();
        let content = std::fs::read_to_string(repo.workdir().unwrap().join("f.txt")).unwrap();
        // First change reverted, second remains.
        assert!(content.contains("line2\n"));
        assert!(!content.contains("line2-CHANGED"));
        assert!(content.contains("line18-CHANGED"));
    }

    #[test]
    fn stage_lines_stages_a_single_line_within_a_hunk() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "f.txt", "a\nb\nc\n", "init");
        // Modify two adjacent lines → one hunk with two deletions + two additions.
        write_file(repo.workdir().unwrap(), "f.txt", "A\nB\nc\n");

        let fd = crate::git::diff::diff_unstaged(&repo, "f.txt").unwrap();
        assert_eq!(fd.hunks.len(), 1);
        // Find the ordinal of the "+A" line.
        let hunk = &fd.hunks[0];
        let plus_a = hunk
            .lines
            .iter()
            .position(|l| {
                l.content.trim_end() == "A" && format!("{:?}", l.kind).contains("Addition")
            })
            .unwrap();
        // Also need to keep the matching deletion of "a" so the patch is valid;
        // stage the removal of "a" and addition of "A" together.
        let minus_a = hunk
            .lines
            .iter()
            .position(|l| l.content.trim_end() == "a")
            .unwrap();

        stage_lines(&repo, "f.txt", 0, &[minus_a, plus_a]).unwrap();

        // Staged diff should contain A but the B change should remain unstaged.
        let staged = crate::git::diff::diff_staged(&repo, "f.txt").unwrap();
        let staged_text: String = staged.hunks[0]
            .lines
            .iter()
            .map(|l| l.content.clone())
            .collect();
        assert!(staged_text.contains("A"));
        assert!(!staged_text.contains("B"));

        let unstaged = crate::git::diff::diff_unstaged(&repo, "f.txt").unwrap();
        let unstaged_text: String = unstaged.hunks[0]
            .lines
            .iter()
            .map(|l| l.content.clone())
            .collect();
        assert!(unstaged_text.contains("B"));
    }

    #[test]
    fn stage_hunk_of_new_file_falls_back_to_whole_file() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "seed", "x", "seed");
        write_file(repo.workdir().unwrap(), "new.txt", "one\ntwo\n");

        stage_hunk(&repo, "new.txt", 0).unwrap();

        let status = get_status(&repo).unwrap();
        assert!(status.staged.iter().any(|e| e.path == "new.txt"));
        assert!(!status.unstaged.iter().any(|e| e.path == "new.txt"));
    }

    #[test]
    fn stage_hunk_on_file_without_trailing_newline() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        // Committed file has NO trailing newline.
        commit_file(&repo, "f.txt", "alpha\nbeta", "init");
        // Modify the first line, still no trailing newline.
        write_file(repo.workdir().unwrap(), "f.txt", "ALPHA\nbeta");

        // The `\ No newline at end of file` path must not corrupt the apply.
        stage_hunk(&repo, "f.txt", 0).unwrap();

        let staged = crate::git::diff::diff_staged(&repo, "f.txt").unwrap();
        assert!(staged
            .hunks
            .iter()
            .flat_map(|h| &h.lines)
            .any(|l| l.content.contains("ALPHA")));
        // And unstaging it round-trips cleanly back to a clean tree.
        unstage_hunk(&repo, "f.txt", 0).unwrap();
        let status = get_status(&repo).unwrap();
        assert!(status.staged.is_empty());
    }

    #[test]
    fn line_select_across_missing_final_newline_errors_not_corrupts() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        // Committed "a\nb" (b has no trailing newline).
        commit_file(&repo, "f.txt", "a\nb", "init");
        // Worktree "a\nB" (still no trailing newline) — a single hunk with a
        // deletion of `b` and addition of `B` at EOF.
        write_file(repo.workdir().unwrap(), "f.txt", "a\nB");

        let fd = crate::git::diff::diff_unstaged(&repo, "f.txt").unwrap();
        let hunk = &fd.hunks[0];
        // Select ONLY the "+B" addition (leaving the "-b" deletion unselected,
        // which would downgrade it to a stranded no-newline context line).
        let plus_b = hunk
            .lines
            .iter()
            .position(|l| {
                l.content.trim_end() == "B" && l.kind == crate::git::dto::DiffLineKind::Addition
            })
            .unwrap();

        // Must reject cleanly, NOT corrupt the file (the old bug produced "a\nbB").
        let result = stage_lines(&repo, "f.txt", 0, &[plus_b]);
        assert!(
            result.is_err(),
            "contradictory EOF line-selection must error"
        );

        // The index/blob is untouched — nothing staged, worktree intact.
        let status = get_status(&repo).unwrap();
        assert!(status.staged.is_empty(), "no partial stage happened");
        let content = std::fs::read_to_string(repo.workdir().unwrap().join("f.txt")).unwrap();
        assert_eq!(content, "a\nB", "working tree not corrupted");
    }
}
