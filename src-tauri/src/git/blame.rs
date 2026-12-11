//! Blame: who last changed each line of a file, and in which commit.

use std::collections::HashMap;

use git2::{BlameOptions, Oid, Repository};
use serde::Serialize;

use crate::error::CommitmentError;

/// A run of lines last changed by one commit.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BlameHunk {
    /// First line (1-based) and how many.
    pub start: usize,
    pub lines: usize,
    pub oid: String,
    pub short_oid: String,
    pub summary: String,
    pub author: String,
    /// Unix seconds (the author date).
    pub timestamp: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Blame {
    pub path: String,
    /// The commit blamed at (the file as it is there).
    pub at: String,
    pub lines: Vec<String>,
    pub hunks: Vec<BlameHunk>,
}

/// Files longer than this aren't blamed (it would take too long to be useful).
const MAX_LINES: usize = 20_000;

/// Blame `path` as it is in commit `rev` (HEAD when `None`).
pub fn blame_file(
    repo: &Repository,
    path: &str,
    rev: Option<&str>,
) -> Result<Blame, CommitmentError> {
    let commit = repo
        .revparse_single(rev.unwrap_or("HEAD"))?
        .peel_to_commit()?;
    let entry = commit
        .tree()?
        .get_path(std::path::Path::new(path))
        .map_err(|_| {
            CommitmentError::Refused(format!(
                "{path} isn't in {} — there's nothing to blame yet.",
                if rev.is_some() {
                    "that commit"
                } else {
                    "the latest commit"
                }
            ))
        })?;
    let blob = repo.find_blob(entry.id())?;
    if blob.is_binary() {
        return Err(CommitmentError::Refused(
            "That's a binary file: it has no lines to blame.".into(),
        ));
    }
    let text = String::from_utf8_lossy(blob.content());
    let lines: Vec<String> = text.lines().map(str::to_string).collect();
    if lines.len() > MAX_LINES {
        return Err(CommitmentError::Refused(format!(
            "{path} has {} lines; blame stops at {MAX_LINES}.",
            lines.len()
        )));
    }

    let mut opts = BlameOptions::new();
    opts.newest_commit(commit.id());
    let blame = repo.blame_file(std::path::Path::new(path), Some(&mut opts))?;
    // One lookup per commit, however many runs it has.
    let mut commits: HashMap<Oid, (String, String, i64)> = HashMap::new();
    let mut hunks = Vec::with_capacity(blame.len());
    for h in blame.iter() {
        let oid = h.final_commit_id();
        let (summary, author, timestamp) = match commits.get(&oid) {
            Some(c) => c.clone(),
            None => {
                let c = repo
                    .find_commit(oid)
                    .map(|c| {
                        (
                            c.summary().unwrap_or("").to_string(),
                            c.author().name().unwrap_or("").to_string(),
                            c.author().when().seconds(),
                        )
                    })
                    .unwrap_or_default();
                commits.insert(oid, c.clone());
                c
            }
        };
        let id = oid.to_string();
        hunks.push(BlameHunk {
            start: h.final_start_line(),
            lines: h.lines_in_hunk(),
            short_oid: id[..7].to_string(),
            oid: id,
            summary,
            author,
            timestamp,
        });
    }
    Ok(Blame {
        path: path.to_string(),
        at: commit.id().to_string(),
        lines,
        hunks,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::test_support::{commit_file, init_repo};

    #[test]
    fn each_line_is_blamed_on_the_commit_that_last_changed_it() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let first = commit_file(&repo, "a.txt", "one\ntwo\nthree\n", "First");
        let second = commit_file(&repo, "a.txt", "one\nTWO\nthree\nfour\n", "Second");

        let b = blame_file(&repo, "a.txt", None).unwrap();
        assert_eq!(b.lines, ["one", "TWO", "three", "four"]);
        let who = |line: usize| {
            b.hunks
                .iter()
                .find(|h| line >= h.start && line < h.start + h.lines)
                .unwrap()
                .summary
                .clone()
        };
        assert_eq!(
            [who(1), who(2), who(3), who(4)],
            ["First", "Second", "First", "Second"]
        );
        assert_eq!(b.at, second);

        // As it was at the first commit.
        let old = blame_file(&repo, "a.txt", Some(&first)).unwrap();
        assert_eq!(old.lines.len(), 3);
        assert!(old.hunks.iter().all(|h| h.summary == "First"));

        assert!(blame_file(&repo, "missing.txt", None).is_err());
    }
}
