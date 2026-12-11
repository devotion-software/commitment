//! Combined "GitHub Desktop-style" diff and per-line staging.
//!
//! Where [`super::diff`] exposes two one-sided surfaces (unstaged = workdir vs
//! index, staged = index vs HEAD), this module exposes a single combined surface
//! per file — HEAD vs working tree, i.e. *every* change since the last commit —
//! with each changed line annotated by whether it is currently staged.
//!
//! Staging is then absolute rather than incremental: [`set_staged`] rebuilds the
//! file's index entry as `HEAD + the checked lines`, so a line's row never moves
//! as it is toggled and the checkbox always reflects the true index state.
//!
//! ## How the staged flag is computed (exactly, no heuristics)
//!
//! The combined diff and both one-sided diffs share an anchor tree, so line
//! numbers line up:
//!   * A **deletion** (a HEAD line removed in the worktree) is staged iff the
//!     HEAD→index diff also deletes that HEAD line — matched by `old_lineno`,
//!     which both diffs anchor on HEAD.
//!   * An **addition** (a worktree line not in HEAD) is staged iff the
//!     index→workdir diff does *not* re-add that worktree line — matched by
//!     `new_lineno`, which both diffs anchor on the working tree.

use std::collections::{HashMap, HashSet};

use git2::{ApplyLocation, Diff, DiffOptions, Patch, Repository, Tree};

use super::diff::{build_file_diff, diff_options};
use super::dto::{DiffLineKind, FileDiff};
use super::stage;
use crate::error::CommitmentError;

/// A hunk's selected (checked) line ordinals, as sent from the UI.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LineSelection {
    pub hunk: usize,
    pub lines: Vec<usize>,
}

/// Resolve HEAD's tree, or `None` on an unborn branch.
fn head_tree(repo: &Repository) -> Result<Option<Tree<'_>>, CommitmentError> {
    match repo.head() {
        Ok(head) => Ok(Some(head.peel_to_tree()?)),
        Err(e) if e.code() == git2::ErrorCode::UnbornBranch => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// The combined HEAD→workdir diff for a single path (all changes since HEAD).
fn full_diff<'a>(repo: &'a Repository, file: &str) -> Result<Diff<'a>, CommitmentError> {
    let mut opts = diff_options(file);
    let tree = head_tree(repo)?;
    let diff = repo.diff_tree_to_workdir_with_index(tree.as_ref(), Some(&mut opts))?;
    Ok(diff)
}

/// HEAD line numbers deleted by the current index (the staged deletions).
fn staged_deleted_head_lines(
    repo: &Repository,
    file: &str,
) -> Result<HashSet<u32>, CommitmentError> {
    let mut opts = DiffOptions::new();
    opts.pathspec(file)
        .disable_pathspec_match(true)
        .context_lines(0);
    let tree = head_tree(repo)?;
    let index = repo.index()?;
    let diff = repo.diff_tree_to_index(tree.as_ref(), Some(&index), Some(&mut opts))?;
    collect_linenos(&diff, file, DiffLineKind::Deletion, true)
}

/// Working-tree line numbers still added by the index→workdir diff (the
/// unstaged additions).
fn unstaged_added_workdir_lines(
    repo: &Repository,
    file: &str,
) -> Result<HashSet<u32>, CommitmentError> {
    let mut opts = DiffOptions::new();
    opts.include_untracked(true)
        .recurse_untracked_dirs(true)
        .show_untracked_content(true)
        .pathspec(file)
        .disable_pathspec_match(true)
        .context_lines(0);
    let diff = repo.diff_index_to_workdir(None, Some(&mut opts))?;
    collect_linenos(&diff, file, DiffLineKind::Addition, false)
}

/// Collect the old/new line numbers of lines of a given kind for `file`.
fn collect_linenos(
    diff: &Diff,
    file: &str,
    want: DiffLineKind,
    old_side: bool,
) -> Result<HashSet<u32>, CommitmentError> {
    let mut out = HashSet::new();
    let Some((idx, _)) = find_delta(diff, file) else {
        return Ok(out);
    };
    let Some(patch) = Patch::from_diff(diff, idx)? else {
        return Ok(out);
    };
    for h in 0..patch.num_hunks() {
        let (_, line_count) = patch.hunk(h)?;
        for l in 0..line_count {
            let line = patch.line_in_hunk(h, l)?;
            let kind = match line.origin() {
                '+' => DiffLineKind::Addition,
                '-' => DiffLineKind::Deletion,
                _ => DiffLineKind::Context,
            };
            if kind != want {
                continue;
            }
            let lineno = if old_side {
                line.old_lineno()
            } else {
                line.new_lineno()
            };
            if let Some(n) = lineno {
                out.insert(n);
            }
        }
    }
    Ok(out)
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

/// Build the combined diff for `file`, annotating each changed line with its
/// current staged state.
pub fn diff_file_full(repo: &Repository, file: &str) -> Result<FileDiff, CommitmentError> {
    let diff = full_diff(repo, file)?;
    let mut file_diff = build_file_diff(&diff, file)?
        .ok_or_else(|| CommitmentError::InvalidPath(format!("no changes for {file}")))?;

    let deleted = staged_deleted_head_lines(repo, file)?;
    let added_unstaged = unstaged_added_workdir_lines(repo, file)?;

    for hunk in &mut file_diff.hunks {
        for line in &mut hunk.lines {
            line.staged = match line.kind {
                DiffLineKind::Deletion => line
                    .old_lineno
                    .map(|n| deleted.contains(&n))
                    .unwrap_or(false),
                DiffLineKind::Addition => line
                    .new_lineno
                    .map(|n| !added_unstaged.contains(&n))
                    .unwrap_or(false),
                DiffLineKind::Context => false,
            };
        }
    }
    Ok(file_diff)
}

/// One reconstructed patch line.
struct Emitted {
    prefix: char,
    /// The line's bytes as they are in the file: never decoded, so a file
    /// in Latin-1 or Shift-JIS comes back byte for byte.
    content: Vec<u8>,
    no_newline: bool,
}

/// Build a forward unified-diff patch (across all hunks) containing only the
/// checked changed lines of the combined diff. Unchecked additions are dropped;
/// unchecked deletions are downgraded to context (kept in the index). Returns
/// `None` when nothing is checked.
fn build_checked_patch(
    patch: &Patch,
    file: &str,
    checked: &HashMap<usize, HashSet<usize>>,
) -> Result<Option<Vec<u8>>, CommitmentError> {
    let mut out: Vec<u8> = Vec::new();
    out.extend_from_slice(format!("diff --git a/{file} b/{file}\n").as_bytes());
    out.extend_from_slice(format!("--- a/{file}\n").as_bytes());
    out.extend_from_slice(format!("+++ b/{file}\n").as_bytes());
    let mut any_hunk = false;
    // Net lines added (+) or removed (−) by the hunks emitted so far. The
    // patch's new side is HEAD plus only the checked changes, so a hunk's new
    // start is its old start shifted by what the earlier *emitted* hunks
    // contribute — not the new start from the full diff, which assumes every
    // change is included (libgit2 rejects the mismatch: "hunk … did not apply").
    let mut offset: i64 = 0;

    for h in 0..patch.num_hunks() {
        let (hunk, line_count) = patch.hunk(h)?;
        let sel = checked.get(&h);

        let mut emitted: Vec<Emitted> = Vec::new();
        for l in 0..line_count {
            let line = patch.line_in_hunk(h, l)?;
            let mut prefix = match line.origin() {
                ' ' => ' ',
                '+' => '+',
                '-' => '-',
                _ => continue,
            };
            let content = line.content().to_vec();
            let no_newline = !content.ends_with(b"\n");

            if prefix != ' ' {
                let is_checked = sel.map(|s| s.contains(&l)).unwrap_or(false);
                if !is_checked {
                    match prefix {
                        '+' => continue,     // unchecked addition: drop
                        '-' => prefix = ' ', // unchecked deletion: keep as context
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

        // Nothing changed in this hunk — omit it.
        if !emitted.iter().any(|e| e.prefix != ' ') {
            continue;
        }

        // A `\ No newline at end of file` marker is only valid after the last
        // line of a side. A downgraded deletion that carried the marker but is
        // no longer last would be stranded mid-hunk and corrupt the apply; that
        // selection is unrepresentable, so reject it. (See hunk.rs for the
        // original discussion.)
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
        // Unified-diff convention: a side with zero lines names the line
        // *before* the change, so convert to a 1-based first line, shift, and
        // convert back.
        let first_old = hunk.old_start() as i64 + if old_count == 0 { 1 } else { 0 };
        let first_new = first_old + offset;
        let new_start = if new_count == 0 {
            first_new - 1
        } else {
            first_new
        };
        out.extend_from_slice(
            format!(
                "@@ -{},{} +{},{} @@\n",
                hunk.old_start(),
                old_count,
                new_start.max(0),
                new_count
            )
            .as_bytes(),
        );
        offset += new_count as i64 - old_count as i64;
        for e in &emitted {
            out.push(e.prefix as u8);
            out.extend_from_slice(&e.content);
            if !e.content.ends_with(b"\n") {
                out.push(b'\n');
            }
            if e.no_newline {
                out.extend_from_slice(b"\\ No newline at end of file\n");
            }
        }
        any_hunk = true;
    }

    Ok(if any_hunk { Some(out) } else { None })
}

/// Set the exact set of staged lines for `file`: the index entry is rebuilt as
/// HEAD plus the checked changes, so the operation is idempotent and order-free.
pub fn set_staged(
    repo: &Repository,
    file: &str,
    selections: &[LineSelection],
) -> Result<(), CommitmentError> {
    let any_checked = selections.iter().any(|s| !s.lines.is_empty());

    let diff = full_diff(repo, file)?;
    let delta = find_delta(&diff, file);
    let status = delta.map(|(_, s)| s);

    // A deleted file has no working-tree content to partially stage — treat any
    // checked line as "stage the whole file", none as "unstage it".
    if matches!(status, Some(git2::Delta::Deleted)) {
        drop(diff);
        return if any_checked {
            stage::stage_file(repo, file)
        } else {
            stage::unstage_file(repo, file)
        };
    }

    let checked: HashMap<usize, HashSet<usize>> = selections
        .iter()
        .map(|s| (s.hunk, s.lines.iter().copied().collect()))
        .collect();

    // New / untracked files have no index entry, so there is no preimage for a
    // forward patch to apply against (`repo.apply` errors with "index does not
    // contain <path>"). Their combined diff is all additions, so build the staged
    // blob directly from the checked lines and write it into the index.
    if matches!(status, Some(git2::Delta::Added | git2::Delta::Untracked)) {
        let result = stage_new_file(repo, &diff, file, &checked);
        drop(diff);
        return result;
    }

    // Modified file: build the forward patch for the checked lines, apply it to
    // HEAD's tree in memory, and only then put the result in the index — so a
    // patch that doesn't apply leaves the file's staged lines as they were.
    let patch_text = match delta {
        Some((idx, _)) => match Patch::from_diff(&diff, idx)? {
            Some(patch) => build_checked_patch(&patch, file, &checked)?,
            None => None,
        },
        None => None,
    };
    drop(diff);

    let Some(text) = patch_text else {
        // Nothing checked: the entry goes back to HEAD's.
        return stage::unstage_file(repo, file);
    };
    let entry = staged_entry(repo, file, &text)?;
    let mut index = repo.index()?;
    index.add(&entry)?;
    index.write()?;
    Ok(())
}

/// The index entry `file` gets when `patch` (against HEAD) is applied: worked
/// out on HEAD's tree in memory, touching nothing.
fn staged_entry(
    repo: &Repository,
    file: &str,
    patch: &[u8],
) -> Result<git2::IndexEntry, CommitmentError> {
    let head_tree = repo.head()?.peel_to_tree()?;
    let diff = Diff::from_buffer(patch)?;
    let applied = repo.apply_to_tree(&head_tree, &diff, None)?;
    applied
        .get_path(std::path::Path::new(file), 0)
        .ok_or_else(|| CommitmentError::Refused(format!("Couldn't stage those lines of {file}.")))
}

/// Stage a subset of a new/untracked file's lines by rebuilding its index entry
/// from the checked additions. With nothing checked the entry is removed, leaving
/// the file untracked again.
fn stage_new_file(
    repo: &Repository,
    diff: &Diff,
    file: &str,
    checked: &HashMap<usize, HashSet<usize>>,
) -> Result<(), CommitmentError> {
    let Some((idx, _)) = find_delta(diff, file) else {
        return Ok(());
    };
    let Some(patch) = Patch::from_diff(diff, idx)? else {
        return Ok(());
    };

    let mut content: Vec<u8> = Vec::new();
    for h in 0..patch.num_hunks() {
        let (_, line_count) = patch.hunk(h)?;
        let sel = checked.get(&h);
        for l in 0..line_count {
            let line = patch.line_in_hunk(h, l)?;
            if line.origin() != '+' {
                continue;
            }
            if sel.map(|s| s.contains(&l)).unwrap_or(false) {
                content.extend_from_slice(line.content());
            }
        }
    }

    // Nothing checked → the file should not be staged at all.
    if content.is_empty() {
        return stage::unstage_file(repo, file);
    }

    let mode = match patch.delta().new_file().mode() {
        git2::FileMode::BlobExecutable => 0o100_755,
        _ => 0o100_644,
    };
    let entry = git2::IndexEntry {
        ctime: git2::IndexTime::new(0, 0),
        mtime: git2::IndexTime::new(0, 0),
        dev: 0,
        ino: 0,
        mode,
        uid: 0,
        gid: 0,
        file_size: 0,
        id: git2::Oid::zero(),
        flags: 0,
        flags_extended: 0,
        path: file.as_bytes().to_vec(),
    };
    let mut index = repo.index()?;
    // `add_frombuffer` fills in the real oid and file_size and replaces any
    // existing entry at this path.
    index.add_frombuffer(&entry, &content)?;
    index.write()?;
    Ok(())
}

/// Build a working-tree revert patch for the selected changed lines of the
/// combined diff. The patch's *old* side is the current working tree, so applying
/// it to the workdir reverts exactly those lines back to HEAD, leaving every
/// other change in place.
///
/// Walking the forward (HEAD→workdir) lines: a selected addition (present in the
/// workdir) becomes a deletion; a selected deletion (a HEAD line absent from the
/// workdir) becomes an addition that restores it; unselected additions stay as
/// context (kept in the workdir); unselected deletions are dropped (they are not
/// in the workdir to begin with).
fn build_revert_patch(
    patch: &Patch,
    file: &str,
    selected: &HashMap<usize, HashSet<usize>>,
) -> Result<Option<Vec<u8>>, CommitmentError> {
    let mut out: Vec<u8> = Vec::new();
    out.extend_from_slice(format!("diff --git a/{file} b/{file}\n").as_bytes());
    out.extend_from_slice(format!("--- a/{file}\n").as_bytes());
    out.extend_from_slice(format!("+++ b/{file}\n").as_bytes());
    let mut any_hunk = false;
    // Net lines added/removed by the hunks emitted so far — see
    // build_checked_patch: the new side's start must account for earlier hunks.
    let mut offset: i64 = 0;

    for h in 0..patch.num_hunks() {
        let (hunk, line_count) = patch.hunk(h)?;
        let sel = selected.get(&h);

        let mut emitted: Vec<Emitted> = Vec::new();
        for l in 0..line_count {
            let line = patch.line_in_hunk(h, l)?;
            let origin = line.origin();
            let is_change = origin == '+' || origin == '-';
            if !is_change && origin != ' ' {
                continue; // skip EOF markers
            }
            let is_selected = is_change && sel.map(|s| s.contains(&l)).unwrap_or(false);
            let content = line.content().to_vec();
            let no_newline = !content.ends_with(b"\n");

            let prefix = match origin {
                ' ' => ' ',
                '+' if is_selected => '-', // discard an added line: remove it
                '+' => ' ',                // keep this addition in the worktree
                '-' if is_selected => '+', // restore a deleted line
                '-' => continue,           // deletion we are not restoring: not in worktree
                _ => continue,
            };
            emitted.push(Emitted {
                prefix,
                content,
                no_newline,
            });
        }

        if !emitted.iter().any(|e| e.prefix != ' ') {
            continue;
        }

        let last_idx = emitted.len() - 1;
        if emitted
            .iter()
            .enumerate()
            .any(|(i, e)| e.no_newline && e.prefix == ' ' && i != last_idx)
        {
            return Err(CommitmentError::InvalidPath(
                "cannot partially discard this change across a missing final newline — \
                 discard the whole hunk instead"
                    .into(),
            ));
        }

        // Old side is the working tree, anchored at the hunk's new (workdir) start.
        let old_count = emitted
            .iter()
            .filter(|e| e.prefix == ' ' || e.prefix == '-')
            .count();
        let new_count = emitted
            .iter()
            .filter(|e| e.prefix == ' ' || e.prefix == '+')
            .count();
        // The new side is the working tree after the discard: its start is the
        // hunk's working-tree start shifted by earlier emitted hunks (not
        // HEAD's start, which ignores every other change in the file).
        let first_old = hunk.new_start() as i64 + if old_count == 0 { 1 } else { 0 };
        let first_new = first_old + offset;
        let new_start = if new_count == 0 {
            first_new - 1
        } else {
            first_new
        };
        out.extend_from_slice(
            format!(
                "@@ -{},{} +{},{} @@\n",
                hunk.new_start(),
                old_count,
                new_start.max(0),
                new_count
            )
            .as_bytes(),
        );
        offset += new_count as i64 - old_count as i64;
        for e in &emitted {
            out.push(e.prefix as u8);
            out.extend_from_slice(&e.content);
            if !e.content.ends_with(b"\n") {
                out.push(b'\n');
            }
            if e.no_newline {
                out.extend_from_slice(b"\\ No newline at end of file\n");
            }
        }
        any_hunk = true;
    }

    Ok(if any_hunk { Some(out) } else { None })
}

/// Discard the selected changed lines: revert them to HEAD in both the working
/// tree and the index, so the change disappears entirely (GitHub Desktop-style),
/// leaving all other changes untouched.
pub fn discard_lines(
    repo: &Repository,
    file: &str,
    selections: &[LineSelection],
) -> Result<(), CommitmentError> {
    // New / deleted files: no sub-file granularity — discard the whole file.
    let diff = full_diff(repo, file)?;
    let status = find_delta(&diff, file).map(|(_, s)| s);
    if matches!(
        status,
        Some(git2::Delta::Added | git2::Delta::Untracked | git2::Delta::Deleted)
    ) {
        drop(diff);
        return stage::discard_changes(repo, file);
    }

    let selected: HashMap<usize, HashSet<usize>> = selections
        .iter()
        .map(|s| (s.hunk, s.lines.iter().copied().collect()))
        .collect();

    // Build the working-tree revert patch now, while the combined diff still
    // matches the caller's line indices.
    let revert_text = match find_delta(&diff, file) {
        Some((idx, _)) => match Patch::from_diff(&diff, idx)? {
            Some(patch) => build_revert_patch(&patch, file, &selected)?,
            None => None,
        },
        None => None,
    };
    drop(diff);
    // Make sure the working-tree half will apply before the index half changes
    // anything, so a failure leaves both as they were.
    let revert = match &revert_text {
        Some(text) => {
            let diff = Diff::from_buffer(text)?;
            let mut check = git2::ApplyOptions::new();
            check.check(true);
            repo.apply(&diff, ApplyLocation::WorkDir, Some(&mut check))?;
            Some(diff)
        }
        None => None,
    };

    // Drop the discarded lines from the index (keep the rest of the staged set),
    // then revert them in the working tree. Editing the index does not change the
    // HEAD→workdir line structure, so the pre-built patch still applies.
    let annotated = diff_file_full(repo, file)?;
    let remaining: Vec<LineSelection> = annotated
        .hunks
        .iter()
        .enumerate()
        .filter_map(|(hi, hunk)| {
            let discarded = selected.get(&hi);
            let lines: Vec<usize> = hunk
                .lines
                .iter()
                .enumerate()
                .filter(|(li, line)| {
                    line.staged && !discarded.map(|d| d.contains(li)).unwrap_or(false)
                })
                .map(|(li, _)| li)
                .collect();
            (!lines.is_empty()).then_some(LineSelection { hunk: hi, lines })
        })
        .collect();
    set_staged(repo, file, &remaining)?;

    if let Some(diff) = revert {
        repo.apply(&diff, ApplyLocation::WorkDir, None)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::diff::diff_staged;
    use crate::git::status::get_status;
    use crate::git::test_support::{commit_file, init_repo, write_file};
    use std::path::Path;

    fn sel(hunk: usize, lines: &[usize]) -> LineSelection {
        LineSelection {
            hunk,
            lines: lines.to_vec(),
        }
    }

    fn ordinal(
        fd: &FileDiff,
        hunk: usize,
        pred: impl Fn(&super::super::dto::DiffLine) -> bool,
    ) -> usize {
        fd.hunks[hunk].lines.iter().position(pred).unwrap()
    }

    /// Commit `bytes` as `file`, then leave `worktree` in the working tree.
    fn latin1_repo(file: &str, head: &[u8], worktree: &[u8]) -> (tempfile::TempDir, Repository) {
        let (tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let dir = repo.workdir().unwrap().to_path_buf();
        std::fs::write(dir.join(file), head).unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new(file)).unwrap();
        index.write().unwrap();
        {
            let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
            let sig = repo.signature().unwrap();
            repo.commit(Some("HEAD"), &sig, &sig, "latin-1", &tree, &[])
                .unwrap();
        }
        std::fs::write(dir.join(file), worktree).unwrap();
        (tmp, repo)
    }

    fn staged_bytes(repo: &Repository, file: &str) -> Vec<u8> {
        let mut index = repo.index().unwrap();
        index.read(true).unwrap();
        let id = index.get_path(Path::new(file), 0).unwrap().id;
        repo.find_blob(id).unwrap().content().to_vec()
    }

    #[test]
    fn staging_and_discarding_lines_keep_non_utf8_bytes() {
        // "café" and "über" in Latin-1: é = 0xE9, ü = 0xFC, not valid UTF-8.
        let head = b"caf\xe9\nb\nend\n";
        let work = b"caf\xe9 au lait\nb\n\xfcber\nend\n";
        let (_tmp, repo) = latin1_repo("f.txt", head, work);
        let fd = diff_file_full(&repo, "f.txt").unwrap();
        let line = |text: &str, kind: DiffLineKind| {
            ordinal(&fd, 0, |l| l.kind == kind && l.content.starts_with(text))
        };
        // Stage only "café" → "café au lait".
        let del = line("caf", DiffLineKind::Deletion);
        let add = line("caf", DiffLineKind::Addition);
        set_staged(&repo, "f.txt", &[sel(0, &[del, add])]).unwrap();
        assert_eq!(staged_bytes(&repo, "f.txt"), b"caf\xe9 au lait\nb\nend\n");

        // Discard the "über" line: the working tree keeps the rest, byte for byte.
        let fd = diff_file_full(&repo, "f.txt").unwrap();
        let uber = ordinal(&fd, 0, |l| {
            l.kind == DiffLineKind::Addition && l.content.ends_with("ber\n")
        });
        discard_lines(&repo, "f.txt", &[sel(0, &[uber])]).unwrap();
        let wt = std::fs::read(repo.workdir().unwrap().join("f.txt")).unwrap();
        assert_eq!(wt, b"caf\xe9 au lait\nb\nend\n");
        assert_eq!(staged_bytes(&repo, "f.txt"), b"caf\xe9 au lait\nb\nend\n");
    }

    #[test]
    fn staging_a_hunk_keeps_non_utf8_bytes() {
        let head = b"caf\xe9\n";
        let work = b"caf\xe9\n\xfcber\n";
        let (_tmp, repo) = latin1_repo("g.txt", head, work);
        crate::git::hunk::stage_hunk(&repo, "g.txt", 0).unwrap();
        assert_eq!(staged_bytes(&repo, "g.txt"), work.to_vec());
    }

    #[test]
    fn a_file_name_with_glob_characters_diffs_only_that_file() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a1.txt", "one\n", "a1");
        commit_file(&repo, "a[1].txt", "one\n", "a[1]");
        write_file(repo.workdir().unwrap(), "a1.txt", "one\nother\n");
        write_file(repo.workdir().unwrap(), "a[1].txt", "one\nmine\n");

        let fd = diff_file_full(&repo, "a[1].txt").unwrap();
        assert_eq!(fd.path, "a[1].txt");
        let added: Vec<_> = fd.hunks[0]
            .lines
            .iter()
            .filter(|l| l.kind == DiffLineKind::Addition)
            .map(|l| l.content.trim_end().to_string())
            .collect();
        assert_eq!(added, vec!["mine"]);
    }

    #[test]
    fn full_diff_shows_all_changes_unstaged_by_default() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "f.txt", "a\nb\nc\n", "init");
        write_file(repo.workdir().unwrap(), "f.txt", "a\nB\nc\nD\n");

        let fd = diff_file_full(&repo, "f.txt").unwrap();
        let changes: Vec<_> = fd.hunks[0]
            .lines
            .iter()
            .filter(|l| l.kind != DiffLineKind::Context)
            .collect();
        // -b, +B, +D
        assert_eq!(changes.len(), 3);
        assert!(changes.iter().all(|l| !l.staged), "nothing staged yet");
    }

    #[test]
    fn set_staged_stages_only_checked_lines_and_flags_reflect_it() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "f.txt", "a\nb\nc\n", "init");
        write_file(repo.workdir().unwrap(), "f.txt", "a\nB\nc\nD\n");

        // Stage the b→B replacement only (its deletion + addition).
        let fd = diff_file_full(&repo, "f.txt").unwrap();
        let del_b = ordinal(&fd, 0, |l| l.content.trim_end() == "b");
        let add_b = ordinal(&fd, 0, |l| {
            l.content.trim_end() == "B" && l.kind == DiffLineKind::Addition
        });
        set_staged(&repo, "f.txt", &[sel(0, &[del_b, add_b])]).unwrap();

        // Index now contains B but not D.
        let staged = diff_staged(&repo, "f.txt").unwrap();
        let text: String = staged
            .hunks
            .iter()
            .flat_map(|h| &h.lines)
            .map(|l| l.content.clone())
            .collect();
        assert!(text.contains("B"));
        assert!(!text.contains("D"));

        // The combined diff now flags the B change staged, the D change not.
        let fd = diff_file_full(&repo, "f.txt").unwrap();
        for line in fd.hunks.iter().flat_map(|h| &h.lines) {
            match line.content.trim_end() {
                "B" if line.kind == DiffLineKind::Addition => assert!(line.staged),
                "b" => assert!(line.staged),
                "D" => assert!(!line.staged),
                _ => {}
            }
        }
    }

    #[test]
    fn a_patch_that_doesnt_apply_leaves_the_staged_lines_alone() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "f.txt", "a\nb\nc\n", "init");
        write_file(repo.workdir().unwrap(), "f.txt", "a\nB\nc\nD\n");
        let fd = diff_file_full(&repo, "f.txt").unwrap();
        let del_b = ordinal(&fd, 0, |l| l.content.trim_end() == "b");
        let add_b = ordinal(&fd, 0, |l| {
            l.content.trim_end() == "B" && l.kind == DiffLineKind::Addition
        });
        set_staged(&repo, "f.txt", &[sel(0, &[del_b, add_b])]).unwrap();
        let before = repo
            .index()
            .unwrap()
            .get_path(Path::new("f.txt"), 0)
            .unwrap()
            .id;

        // A patch whose context isn't in HEAD's f.txt.
        let bad = "--- a/f.txt\n+++ b/f.txt\n@@ -1,2 +1,2 @@\n x\n-y\n+z\n";
        assert!(staged_entry(&repo, "f.txt", bad.as_bytes()).is_err());
        let after = repo
            .index()
            .unwrap()
            .get_path(Path::new("f.txt"), 0)
            .unwrap()
            .id;
        assert_eq!(before, after, "the staged B is still staged");
    }

    #[test]
    fn set_staged_is_absolute_unchecking_unstages() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "f.txt", "a\nb\nc\n", "init");
        write_file(repo.workdir().unwrap(), "f.txt", "a\nB\nc\nD\n");

        // Stage everything, then re-run with an empty selection → fully unstaged.
        let fd = diff_file_full(&repo, "f.txt").unwrap();
        let all: Vec<usize> = fd.hunks[0]
            .lines
            .iter()
            .enumerate()
            .filter(|(_, l)| l.kind != DiffLineKind::Context)
            .map(|(i, _)| i)
            .collect();
        set_staged(&repo, "f.txt", &[sel(0, &all)]).unwrap();
        assert!(get_status(&repo)
            .unwrap()
            .staged
            .iter()
            .any(|e| e.path == "f.txt"));

        set_staged(&repo, "f.txt", &[]).unwrap();
        let status = get_status(&repo).unwrap();
        assert!(
            !status.staged.iter().any(|e| e.path == "f.txt"),
            "all unstaged"
        );
        assert!(status.unstaged.iter().any(|e| e.path == "f.txt"));
    }

    /// Regression: staging a later hunk while an earlier hunk is unstaged or
    /// only partly staged used to fail with "hunk … did not apply", because the
    /// later hunk's `+new` start was copied from the full diff instead of being
    /// shifted by what the earlier hunks actually contribute.
    #[test]
    fn later_hunk_stages_after_earlier_hunk_is_skipped_or_partial() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let original: String = (1..=30).map(|i| format!("line {i}\n")).collect();
        commit_file(&repo, "f.txt", &original, "init");
        // Hunk 0: three lines inserted near the top. Hunk 1: a line changed
        // near the bottom (far enough away to be a separate hunk).
        let modified = original
            .replace("line 2\n", "line 2\nnew a\nnew b\nnew c\n")
            .replace("line 27\n", "line 27 changed\n");
        write_file(repo.workdir().unwrap(), "f.txt", &modified);

        let fd = diff_file_full(&repo, "f.txt").unwrap();
        assert_eq!(fd.hunks.len(), 2, "two separate hunks");
        let changes = |h: usize| -> Vec<usize> {
            fd.hunks[h]
                .lines
                .iter()
                .enumerate()
                .filter(|(_, l)| l.kind != DiffLineKind::Context)
                .map(|(i, _)| i)
                .collect()
        };

        // Only the later hunk, with the earlier one left unstaged.
        set_staged(&repo, "f.txt", &[sel(1, &changes(1))]).unwrap();
        let fd2 = diff_file_full(&repo, "f.txt").unwrap();
        assert!(fd2.hunks[1]
            .lines
            .iter()
            .filter(|l| l.kind != DiffLineKind::Context)
            .all(|l| l.staged));
        assert!(fd2.hunks[0]
            .lines
            .iter()
            .filter(|l| l.kind != DiffLineKind::Context)
            .all(|l| !l.staged));

        // The earlier hunk partly staged (one of three insertions) plus the
        // later hunk in full.
        let first_add = changes(0)[0];
        set_staged(&repo, "f.txt", &[sel(0, &[first_add]), sel(1, &changes(1))]).unwrap();
        let fd3 = diff_file_full(&repo, "f.txt").unwrap();
        let staged0 = fd3.hunks[0].lines.iter().filter(|l| l.staged).count();
        assert_eq!(staged0, 1, "one insertion staged in the first hunk");
        assert!(fd3.hunks[1]
            .lines
            .iter()
            .filter(|l| l.kind != DiffLineKind::Context)
            .all(|l| l.staged));
    }

    /// Regression (discard counterpart): discarding a line in a later hunk
    /// while an earlier hunk keeps its changes must not fail to apply.
    #[test]
    fn discard_in_later_hunk_after_earlier_insertions() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let original: String = (1..=30).map(|i| format!("line {i}\n")).collect();
        commit_file(&repo, "f.txt", &original, "init");
        let modified = original
            .replace("line 2\n", "line 2\nnew a\nnew b\nnew c\n")
            .replace("line 27\n", "line 27 changed\n");
        write_file(repo.workdir().unwrap(), "f.txt", &modified);

        let fd = diff_file_full(&repo, "f.txt").unwrap();
        let changed: Vec<usize> = fd.hunks[1]
            .lines
            .iter()
            .enumerate()
            .filter(|(_, l)| l.kind != DiffLineKind::Context)
            .map(|(i, _)| i)
            .collect();
        discard_lines(&repo, "f.txt", &[sel(1, &changed)]).unwrap();

        let content = std::fs::read_to_string(repo.workdir().unwrap().join("f.txt")).unwrap();
        assert!(
            content.contains("new a\nnew b\nnew c\n"),
            "earlier hunk kept"
        );
        assert!(content.contains("line 27\n") && !content.contains("line 27 changed"));
    }

    #[test]
    fn new_file_stages_whole_file() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "seed", "x", "seed");
        write_file(repo.workdir().unwrap(), "new.txt", "one\ntwo\n");

        let fd = diff_file_full(&repo, "new.txt").unwrap();
        let all: Vec<usize> = (0..fd.hunks[0].lines.len()).collect();
        set_staged(&repo, "new.txt", &[sel(0, &all)]).unwrap();
        assert!(get_status(&repo)
            .unwrap()
            .staged
            .iter()
            .any(|e| e.path == "new.txt"));

        set_staged(&repo, "new.txt", &[]).unwrap();
        assert!(!get_status(&repo)
            .unwrap()
            .staged
            .iter()
            .any(|e| e.path == "new.txt"));
    }

    #[test]
    fn new_file_stages_only_checked_lines() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "seed", "x", "seed");
        write_file(repo.workdir().unwrap(), "new.txt", "one\ntwo\nthree\n");

        // Stage only the middle line of an untracked file (the reported bug: this
        // used to stage the whole file, after which nothing could be unchecked).
        let fd = diff_file_full(&repo, "new.txt").unwrap();
        let two = ordinal(&fd, 0, |l| l.content.trim_end() == "two");
        set_staged(&repo, "new.txt", &[sel(0, &[two])]).unwrap();

        // The index entry holds exactly the one checked line.
        let staged = diff_staged(&repo, "new.txt").unwrap();
        let text: String = staged
            .hunks
            .iter()
            .flat_map(|h| &h.lines)
            .filter(|l| l.kind == DiffLineKind::Addition)
            .map(|l| l.content.clone())
            .collect();
        assert_eq!(text, "two\n");

        // The combined diff flags only that line staged; the others stay unstaged
        // and can therefore still be toggled.
        let fd = diff_file_full(&repo, "new.txt").unwrap();
        for line in fd.hunks.iter().flat_map(|h| &h.lines) {
            match line.content.trim_end() {
                "two" => assert!(line.staged, "checked line is staged"),
                "one" | "three" => assert!(!line.staged, "unchecked line stays unstaged"),
                _ => {}
            }
        }

        // Re-sending a different subset re-stages absolutely — the old line clears.
        let fd = diff_file_full(&repo, "new.txt").unwrap();
        let three = ordinal(&fd, 0, |l| l.content.trim_end() == "three");
        set_staged(&repo, "new.txt", &[sel(0, &[three])]).unwrap();
        let staged = diff_staged(&repo, "new.txt").unwrap();
        let text: String = staged
            .hunks
            .iter()
            .flat_map(|h| &h.lines)
            .filter(|l| l.kind == DiffLineKind::Addition)
            .map(|l| l.content.clone())
            .collect();
        assert_eq!(text, "three\n");

        // Empty selection unstages entirely, back to untracked.
        set_staged(&repo, "new.txt", &[]).unwrap();
        assert!(!get_status(&repo)
            .unwrap()
            .staged
            .iter()
            .any(|e| e.path == "new.txt"));
    }

    #[test]
    fn discard_reverts_an_unstaged_added_line_only() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "f.txt", "a\nb\nc\n", "init");
        write_file(repo.workdir().unwrap(), "f.txt", "a\nb\nc\nD\nE\n");

        // Discard only the "+D" addition; "+E" must remain.
        let fd = diff_file_full(&repo, "f.txt").unwrap();
        let add_d = ordinal(&fd, 0, |l| {
            l.content.trim_end() == "D" && l.kind == DiffLineKind::Addition
        });
        discard_lines(&repo, "f.txt", &[sel(0, &[add_d])]).unwrap();

        let content = std::fs::read_to_string(repo.workdir().unwrap().join("f.txt")).unwrap();
        assert_eq!(content, "a\nb\nc\nE\n");
    }

    #[test]
    fn discard_restores_a_deleted_line() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "f.txt", "a\nb\nc\n", "init");
        write_file(repo.workdir().unwrap(), "f.txt", "a\nc\n");

        // Discard the deletion of "b" → it comes back.
        let fd = diff_file_full(&repo, "f.txt").unwrap();
        let del_b = ordinal(&fd, 0, |l| l.content.trim_end() == "b");
        discard_lines(&repo, "f.txt", &[sel(0, &[del_b])]).unwrap();

        let content = std::fs::read_to_string(repo.workdir().unwrap().join("f.txt")).unwrap();
        assert_eq!(content, "a\nb\nc\n");
    }

    #[test]
    fn discard_of_a_staged_line_clears_it_from_index_and_worktree() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "f.txt", "a\nb\nc\n", "init");
        write_file(repo.workdir().unwrap(), "f.txt", "a\nB\nc\nD\n");

        // Stage everything, then discard just the "+D" addition.
        let fd = diff_file_full(&repo, "f.txt").unwrap();
        let all: Vec<usize> = fd.hunks[0]
            .lines
            .iter()
            .enumerate()
            .filter(|(_, l)| l.kind != DiffLineKind::Context)
            .map(|(i, _)| i)
            .collect();
        set_staged(&repo, "f.txt", &[sel(0, &all)]).unwrap();

        let fd = diff_file_full(&repo, "f.txt").unwrap();
        let add_d = ordinal(&fd, 0, |l| {
            l.content.trim_end() == "D" && l.kind == DiffLineKind::Addition
        });
        discard_lines(&repo, "f.txt", &[sel(0, &[add_d])]).unwrap();

        // D gone from the worktree; the B change survives and stays staged.
        let content = std::fs::read_to_string(repo.workdir().unwrap().join("f.txt")).unwrap();
        assert_eq!(content, "a\nB\nc\n");
        let staged = diff_staged(&repo, "f.txt").unwrap();
        let text: String = staged
            .hunks
            .iter()
            .flat_map(|h| &h.lines)
            .map(|l| l.content.clone())
            .collect();
        assert!(text.contains("B"));
        assert!(!text.contains("D"));
    }
}
