//! Building a patch from chosen lines of a diff, for staging, unstaging and
//! discarding hunks or single lines (hunk.rs, combined.rs). One builder, so a
//! fix to how patches are written (bytes, missing final newlines, hunk
//! offsets) is made once.

use git2::{Diff, Patch};

use crate::error::CommitmentError;

/// Which side of the diff the patch applies to: the old side (`-` lines are
/// in it), or the new side (a patch that runs the diff backwards).
#[derive(Clone, Copy)]
pub(crate) enum Anchor {
    Old,
    New,
}

/// One patch line.
struct Emitted {
    prefix: u8,
    /// The line's bytes as they are in the file: never decoded, so a file in
    /// Latin-1 or Shift-JIS comes back byte for byte.
    content: Vec<u8>,
    no_newline: bool,
}

/// The delta for `file` in `diff` (by its new or old path), and its status.
pub(crate) fn find_delta(diff: &Diff, file: &str) -> Option<(usize, git2::Delta)> {
    diff.deltas().enumerate().find_map(|(idx, delta)| {
        let is = |f: git2::DiffFile| f.path().is_some_and(|p| p.to_string_lossy() == file);
        (is(delta.new_file()) || is(delta.old_file())).then(|| (idx, delta.status()))
    })
}

/// Write a unified-diff patch for `file` from `hunks` of `patch`. `line`
/// decides each diff line's place in it, given (hunk, line in hunk, origin
/// `' '`, `'+'` or `'-'`): its patch prefix, or `None` to leave it out. Hunks
/// left with no change are skipped; `None` when none is left at all.
///
/// `refusal` is said when the chosen lines can't be written: a line without
/// a final newline that would no longer be last.
pub(crate) fn build_patch(
    patch: &Patch,
    file: &str,
    hunks: impl IntoIterator<Item = usize>,
    anchor: Anchor,
    mut line: impl FnMut(usize, usize, char) -> Option<char>,
    refusal: &str,
) -> Result<Option<Vec<u8>>, CommitmentError> {
    let mut out: Vec<u8> = Vec::new();
    out.extend_from_slice(format!("diff --git a/{file} b/{file}\n").as_bytes());
    out.extend_from_slice(format!("--- a/{file}\n").as_bytes());
    out.extend_from_slice(format!("+++ b/{file}\n").as_bytes());
    let mut any_hunk = false;
    // Net lines added (+) or removed (−) by the hunks written so far: a
    // hunk's new start is its old start shifted by those, not the start from
    // the full diff (which counts every change, and libgit2 rejects the
    // mismatch: "hunk … did not apply").
    let mut offset: i64 = 0;

    for h in hunks {
        let (hunk, line_count) = patch.hunk(h)?;
        let mut emitted: Vec<Emitted> = Vec::new();
        for l in 0..line_count {
            let diff_line = patch.line_in_hunk(h, l)?;
            let origin = diff_line.origin();
            if !matches!(origin, ' ' | '+' | '-') {
                continue; // EOF markers and the like
            }
            let Some(prefix) = line(h, l, origin) else {
                continue;
            };
            let content = diff_line.content().to_vec();
            emitted.push(Emitted {
                prefix: prefix as u8,
                no_newline: !content.ends_with(b"\n"),
                content,
            });
        }
        if !emitted.iter().any(|e| e.prefix != b' ') {
            continue;
        }
        // A `\ No newline at end of file` marker is only valid after the last
        // line of a side. A line that carried it but is no longer last (a
        // deletion kept as context) would be stranded mid-hunk and corrupt the
        // result: that choice can't be written, so refuse it.
        let last = emitted.len() - 1;
        if emitted
            .iter()
            .enumerate()
            .any(|(i, e)| e.no_newline && e.prefix == b' ' && i != last)
        {
            return Err(CommitmentError::Refused(refusal.into()));
        }
        let count = |side: u8| {
            emitted
                .iter()
                .filter(|e| e.prefix == b' ' || e.prefix == side)
                .count()
        };
        let (old_count, new_count) = (count(b'-'), count(b'+'));
        let pre_start = match anchor {
            Anchor::Old => hunk.old_start(),
            Anchor::New => hunk.new_start(),
        };
        // A side with no lines names the line *before* the change (unified
        // diff convention): to a 1-based first line, shift, and back.
        let first_old = pre_start as i64 + i64::from(old_count == 0);
        let first_new = first_old + offset;
        let new_start = if new_count == 0 {
            first_new - 1
        } else {
            first_new
        };
        out.extend_from_slice(
            format!(
                "@@ -{pre_start},{old_count} +{},{new_count} @@\n",
                new_start.max(0)
            )
            .as_bytes(),
        );
        offset += new_count as i64 - old_count as i64;
        for e in &emitted {
            out.push(e.prefix);
            out.extend_from_slice(&e.content);
            if e.no_newline {
                out.push(b'\n');
                out.extend_from_slice(b"\\ No newline at end of file\n");
            }
        }
        any_hunk = true;
    }
    Ok(any_hunk.then_some(out))
}
