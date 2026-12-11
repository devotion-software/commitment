//! History's search: commits by text (message, author, SHA), by the path they
//! touch, and by content (git log -S / -G), across the whole history.

use std::sync::atomic::{AtomicU64, Ordering};

use git2::{Commit, DiffOptions, Oid, Repository};
use serde::{Deserialize, Serialize};

use super::commit::commit_info;
use super::datewalk::DateWalk;
use super::dto::CommitInfo;
use crate::error::CommitmentError;

/// What to look for; every part given must match.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchSpec {
    /// In the message, the author's name or email, or the start of the SHA
    /// (any case).
    #[serde(default)]
    pub text: String,
    /// A file or folder the commit changed (`src/app.ts`, `src/`).
    #[serde(default)]
    pub path: String,
    /// Changed text: commits where how often this appears changed (`-S`), or
    /// with `regex`, an added or removed line matching it (`-G`).
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub regex: bool,
    /// Every branch (true), or HEAD's history only.
    #[serde(default)]
    pub all_branches: bool,
    /// Stop after this many matches.
    pub limit: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResult {
    pub commits: Vec<CommitInfo>,
    /// Commits looked at.
    pub scanned: usize,
    /// Stopped at `limit`: there may be more.
    pub more: bool,
}

/// Bumped by each new search for a repository (see [`search_history`]).
pub type Generation = AtomicU64;

enum Content {
    None,
    Count(String),
    Lines(regex::Regex),
}

/// Search the history newest first. `generation` and `mine`: when another
/// search starts (the generation moves on), this one gives up early.
pub fn search_history(
    repo: &Repository,
    spec: &SearchSpec,
    generation: &Generation,
    mine: u64,
) -> Result<SearchResult, CommitmentError> {
    let text = spec.text.trim().to_lowercase();
    let path = spec.path.trim().trim_start_matches("./").to_string();
    let content = match spec.content.as_str() {
        "" => Content::None,
        c if spec.regex => Content::Lines(
            regex::Regex::new(c)
                .map_err(|e| CommitmentError::Refused(format!("That isn't a pattern: {e}")))?,
        ),
        c => Content::Count(c.to_string()),
    };
    if text.is_empty() && path.is_empty() && matches!(content, Content::None) {
        return Ok(SearchResult {
            commits: Vec::new(),
            scanned: 0,
            more: false,
        });
    }
    let tips: Vec<Oid> = if spec.all_branches {
        repo.references()?
            .flatten()
            .filter(|r| r.is_branch() || r.is_remote())
            .filter_map(|r| r.target())
            .collect()
    } else {
        Vec::new()
    };
    let mut out = SearchResult {
        commits: Vec::new(),
        scanned: 0,
        more: false,
    };
    for oid in DateWalk::from_head(repo, tips, false) {
        if out.scanned.is_multiple_of(256) && generation.load(Ordering::Relaxed) != mine {
            return Err(CommitmentError::Refused(
                "A newer search replaced it.".into(),
            ));
        }
        out.scanned += 1;
        let commit = repo.find_commit(oid)?;
        if !text.is_empty() && !text_matches(&commit, &text) {
            continue;
        }
        if (!path.is_empty() || !matches!(content, Content::None))
            && !diff_matches(repo, &commit, &path, &content)?
        {
            continue;
        }
        if out.commits.len() == spec.limit {
            out.more = true;
            break;
        }
        out.commits.push(commit_info(&commit));
    }
    Ok(out)
}

fn text_matches(commit: &Commit, needle: &str) -> bool {
    if commit.id().to_string().starts_with(needle) {
        return true;
    }
    let author = commit.author();
    [
        commit.message().unwrap_or(""),
        author.name().unwrap_or(""),
        author.email().unwrap_or(""),
    ]
    .iter()
    .any(|s| s.to_lowercase().contains(needle))
}

/// Whether the commit's change (against its first parent) touches `path` and
/// matches `content`.
fn diff_matches(
    repo: &Repository,
    commit: &Commit,
    path: &str,
    content: &Content,
) -> Result<bool, CommitmentError> {
    let new_tree = commit.tree()?;
    let old_tree = match commit.parent(0) {
        Ok(p) => Some(p.tree()?),
        Err(_) => None,
    };
    let mut opts = DiffOptions::new();
    if !path.is_empty() {
        opts.pathspec(path.trim_end_matches('/'));
    }
    let diff = repo.diff_tree_to_tree(old_tree.as_ref(), Some(&new_tree), Some(&mut opts))?;
    if diff.deltas().len() == 0 {
        return Ok(false);
    }
    match content {
        Content::None => Ok(true),
        Content::Count(needle) => {
            // -S: the number of times it appears changed in some file.
            let count = |id: Oid| -> usize {
                if id.is_zero() {
                    return 0;
                }
                repo.find_blob(id)
                    .ok()
                    .filter(|b| !b.is_binary())
                    .map(|b| {
                        String::from_utf8_lossy(b.content())
                            .matches(needle.as_str())
                            .count()
                    })
                    .unwrap_or(0)
            };
            Ok(diff
                .deltas()
                .any(|d| count(d.old_file().id()) != count(d.new_file().id())))
        }
        Content::Lines(re) => {
            // -G: an added or removed line matches.
            let mut hit = false;
            let _ = diff.foreach(
                &mut |_, _| true,
                None,
                None,
                Some(&mut |_, _, line| {
                    if matches!(line.origin(), '+' | '-')
                        && re.is_match(&String::from_utf8_lossy(line.content()))
                    {
                        hit = true;
                        return false; // Found: stop.
                    }
                    true
                }),
            );
            Ok(hit)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::test_support::{commit_file, init_repo};

    fn search(repo: &Repository, spec: SearchSpec) -> Vec<String> {
        let g = Generation::new(0);
        search_history(repo, &SearchSpec { limit: 50, ..spec }, &g, 0)
            .unwrap()
            .commits
            .into_iter()
            .map(|c| c.summary)
            .collect()
    }

    #[test]
    fn finds_by_text_path_and_content() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "src/a.rs", "fn one() {}\n", "Add one");
        commit_file(&repo, "docs/readme.md", "hello\n", "Write docs");
        commit_file(&repo, "src/a.rs", "fn one() {}\nfn two() {}\n", "Add two");
        commit_file(
            &repo,
            "src/a.rs",
            "fn one() {}\nfn two() { 2 }\n",
            "Tweak two",
        );

        let by = |text: &str, path: &str, content: &str, regex: bool| {
            search(
                &repo,
                SearchSpec {
                    text: text.into(),
                    path: path.into(),
                    content: content.into(),
                    regex,
                    ..Default::default()
                },
            )
        };
        assert_eq!(by("DOCS", "", "", false), ["Write docs"]);
        assert_eq!(
            by("", "src/", "", false),
            ["Tweak two", "Add two", "Add one"]
        );
        assert_eq!(by("", "docs", "", false), ["Write docs"]);
        // -S: only where the count of "fn two" changed (not the tweak).
        assert_eq!(by("", "", "fn two", false), ["Add two"]);
        // -G: any added or removed line matching.
        assert_eq!(by("", "", r"two\(\) \{ 2", true), ["Tweak two"]);
        assert_eq!(by("add", "src/a.rs", "", false), ["Add two", "Add one"]);
        assert!(by("", "", "", false).is_empty());
    }

    #[test]
    fn stops_at_the_limit_and_when_replaced() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        for i in 0..5 {
            commit_file(&repo, "f.txt", &format!("{i}\n"), &format!("c{i}"));
        }
        let g = Generation::new(0);
        let spec = SearchSpec {
            text: "c".into(),
            limit: 2,
            ..Default::default()
        };
        let r = search_history(&repo, &spec, &g, 0).unwrap();
        assert_eq!(r.commits.len(), 2);
        assert!(r.more);
        g.store(1, Ordering::Relaxed);
        assert!(search_history(&repo, &spec, &g, 0).is_err());
        let bad = SearchSpec {
            content: "(".into(),
            regex: true,
            limit: 2,
            ..Default::default()
        };
        assert!(search_history(&repo, &bad, &g, 1).is_err());
    }
}
