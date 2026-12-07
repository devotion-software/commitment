//! Per-project overview for the full-size projects page (single panel mode):
//! where the repository is, what's uncommitted, how it stands against its
//! upstream, its remotes, who commits to it, and (separately, since it reads
//! every tracked file) how many lines of each language it holds.
//!
//! These open the repository fresh rather than through the [`RepoRegistry`],
//! so a page of project cards doesn't register every saved project.
//!
//! [`RepoRegistry`]: super::RepoRegistry

use std::collections::HashMap;
use std::path::Path;

use git2::{Repository, StatusOptions};
use serde::Serialize;

use crate::error::CommitmentError;
use crate::git::branch_stats::AuthorCount;
use crate::git::dto::RemoteInfo;
use crate::git::{remote, status};

/// Commits walked for the commit count and committers — keeps huge histories fast.
const COMMIT_WALK_LIMIT: usize = 10_000;
/// Committers reported per project.
const TOP_COMMITTERS: usize = 5;
/// Tracked files read when counting lines.
const LINE_COUNT_FILE_LIMIT: usize = 50_000;
/// Files larger than this are skipped when counting lines (generated / data).
const LINE_COUNT_MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;
/// Languages reported in a line count; the rest are folded into "Other".
const TOP_LANGUAGES: usize = 6;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectInfo {
    pub branch: Option<String>,
    pub detached: bool,
    pub upstream: Option<String>,
    /// The remote branch it tracked is gone (see `RepoStatus`).
    pub upstream_gone: bool,
    /// With `upstream_gone`: where its changes already are, when they all are.
    pub merged_into: Option<String>,
    pub ahead: usize,
    pub behind: usize,
    /// Files with staged changes.
    pub staged: usize,
    /// Tracked files with unstaged changes.
    pub modified: usize,
    /// Untracked files.
    pub untracked: usize,
    /// Files with merge conflicts.
    pub conflicted: usize,
    pub remotes: Vec<RemoteInfo>,
    pub local_branches: usize,
    pub tags: usize,
    pub stashes: usize,
    /// HEAD commit: unix seconds, author, summary. None for an empty repo.
    pub last_commit_time: Option<i64>,
    pub last_commit_author: Option<String>,
    pub last_commit_summary: Option<String>,
    /// Commits reachable from HEAD, up to [`COMMIT_WALK_LIMIT`].
    pub commit_count: usize,
    /// The walk stopped at the limit, so `commit_count` is a lower bound.
    pub commit_count_capped: bool,
    /// Most frequent committers within the walk, most commits first.
    pub committers: Vec<AuthorCount>,
    /// Distinct committers within the walk.
    pub committer_count: usize,
    /// README file name at the top of the working tree, if there is one.
    pub readme: Option<String>,
    /// HEAD commit id, so line counts can be cached per HEAD.
    pub head_oid: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LanguageLines {
    pub name: String,
    pub files: usize,
    pub lines: usize,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LineCounts {
    /// Lines across every tracked text file counted.
    pub total_lines: usize,
    pub files: usize,
    /// Most lines first; the remainder (and unknown extensions) as "Other".
    pub languages: Vec<LanguageLines>,
    /// Stopped at the file limit, so the counts are a lower bound.
    pub capped: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Readme {
    pub name: String,
    pub content: String,
}

/// Open the repository located exactly at `path`.
pub fn open(path: &str) -> Result<Repository, CommitmentError> {
    let p = Path::new(path);
    if !p.exists() {
        return Err(CommitmentError::InvalidPath(path.to_string()));
    }
    Repository::open(p).map_err(|_| CommitmentError::RepoNotFound(path.into()))
}

pub fn project_info(repo: &Repository) -> Result<ProjectInfo, CommitmentError> {
    let (branch, detached) = status::current_branch(repo)?;
    let (upstream, ahead, behind) = status::upstream_divergence(repo)?;
    let gone = crate::git::branch_stats::gone_upstream(repo);

    let (mut staged, mut modified, mut untracked, mut conflicted) = (0, 0, 0, 0);
    let mut opts = StatusOptions::new();
    opts.include_untracked(true)
        .recurse_untracked_dirs(true)
        .include_ignored(false);
    for entry in repo.statuses(Some(&mut opts))?.iter() {
        let s = entry.status();
        if s.is_conflicted() {
            conflicted += 1;
            continue;
        }
        if s.is_wt_new() {
            untracked += 1;
            continue;
        }
        if s.intersects(
            git2::Status::INDEX_NEW
                | git2::Status::INDEX_MODIFIED
                | git2::Status::INDEX_DELETED
                | git2::Status::INDEX_RENAMED
                | git2::Status::INDEX_TYPECHANGE,
        ) {
            staged += 1;
        }
        if s.intersects(
            git2::Status::WT_MODIFIED
                | git2::Status::WT_DELETED
                | git2::Status::WT_RENAMED
                | git2::Status::WT_TYPECHANGE,
        ) {
            modified += 1;
        }
    }

    let local_branches = repo
        .branches(Some(git2::BranchType::Local))?
        .flatten()
        .count();
    let tags = repo.tag_names(None).map(|t| t.len()).unwrap_or(0);
    let stashes = repo.reflog("refs/stash").map(|r| r.len()).unwrap_or(0);

    let head_commit = repo.head().ok().and_then(|h| h.peel_to_commit().ok());
    let last_commit_time = head_commit.as_ref().map(|c| c.time().seconds());
    let last_commit_author = head_commit
        .as_ref()
        .and_then(|c| c.author().name().map(str::to_string));
    let last_commit_summary = head_commit
        .as_ref()
        .and_then(|c| c.summary().map(str::to_string));

    let (commit_count, commit_count_capped, committers, committer_count) = match &head_commit {
        Some(c) => walk_committers(repo, c.id())?,
        None => (0, false, Vec::new(), 0),
    };

    Ok(ProjectInfo {
        branch,
        detached,
        upstream,
        upstream_gone: gone.gone,
        merged_into: gone.merged_into,
        ahead,
        behind,
        staged,
        modified,
        untracked,
        conflicted,
        remotes: remote::list_remotes(repo)?,
        local_branches,
        tags,
        stashes,
        last_commit_time,
        last_commit_author,
        last_commit_summary,
        commit_count,
        commit_count_capped,
        committers,
        committer_count,
        readme: repo.workdir().and_then(find_readme),
        head_oid: head_commit.as_ref().map(|c| c.id().to_string()),
    })
}

/// Count commits from `head` and who made them, keyed by email so one person
/// with several spellings of their name counts once, then by name so one
/// person with several addresses counts once too.
fn walk_committers(
    repo: &Repository,
    head: git2::Oid,
) -> Result<(usize, bool, Vec<AuthorCount>, usize), CommitmentError> {
    // Unsorted: lazy, and order doesn't matter for counting (a sorted walk
    // reads the whole history before yielding anything).
    let mut walk = repo.revwalk()?;
    walk.push(head)?;

    // email -> (name, commits)
    let mut by_email: HashMap<String, (String, usize)> = HashMap::new();
    let mut count = 0;
    let mut capped = false;
    for oid in walk {
        if count == COMMIT_WALK_LIMIT {
            capped = true;
            break;
        }
        let Ok(commit) = oid.and_then(|o| repo.find_commit(o)) else {
            continue;
        };
        count += 1;
        let author = commit.author();
        let name = author.name().unwrap_or("Unknown").to_string();
        let key = author
            .email()
            .map(str::to_lowercase)
            .unwrap_or_else(|| name.clone());
        by_email.entry(key).or_insert((name, 0)).1 += 1;
    }

    // Then by name: the same person committing from several addresses (work
    // and personal, say) is one committer, not two faces with the same name.
    let mut by_name: HashMap<String, usize> = HashMap::new();
    for (name, commits) in by_email.into_values() {
        *by_name.entry(name).or_insert(0) += commits;
    }

    let distinct = by_name.len();
    let mut committers: Vec<AuthorCount> = by_name
        .into_iter()
        .map(|(name, commits)| AuthorCount { name, commits })
        .collect();
    committers.sort_by(|a, b| b.commits.cmp(&a.commits).then_with(|| a.name.cmp(&b.name)));
    committers.truncate(TOP_COMMITTERS);
    Ok((count, capped, committers, distinct))
}

/// The README at the top of `workdir`: `README.md` preferred, then any file
/// named README with or without an extension (case-insensitive).
fn find_readme(workdir: &Path) -> Option<String> {
    let mut candidates: Vec<String> = std::fs::read_dir(workdir)
        .ok()?
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| {
            let lower = n.to_lowercase();
            lower == "readme" || lower.starts_with("readme.")
        })
        .collect();
    candidates.sort_by_key(|n| {
        let lower = n.to_lowercase();
        let rank = match lower.as_str() {
            "readme.md" => 0,
            "readme.markdown" => 1,
            "readme.txt" | "readme" => 2,
            _ => 3,
        };
        (rank, lower)
    });
    candidates.into_iter().next()
}

/// Read the project's README (as found by [`find_readme`]).
pub fn read_readme(repo: &Repository) -> Result<Option<Readme>, CommitmentError> {
    let Some(workdir) = repo.workdir() else {
        return Ok(None);
    };
    let Some(name) = find_readme(workdir) else {
        return Ok(None);
    };
    let bytes = std::fs::read(workdir.join(&name)).map_err(CommitmentError::Io)?;
    Ok(Some(Readme {
        name,
        content: String::from_utf8_lossy(&bytes).into_owned(),
    }))
}

/// Lock files are tracked but generated; counting them would swamp the code.
fn is_lock_file(file_name: &str) -> bool {
    matches!(
        file_name,
        "package-lock.json"
            | "yarn.lock"
            | "pnpm-lock.yaml"
            | "bun.lock"
            | "bun.lockb"
            | "Cargo.lock"
            | "Gemfile.lock"
            | "poetry.lock"
            | "composer.lock"
            | "Podfile.lock"
            | "go.sum"
            | "flake.lock"
            | "Package.resolved"
    )
}

/// Language for a file, from its extension (or a few well-known names).
fn language_of(file_name: &str) -> Option<&'static str> {
    match file_name {
        "Makefile" | "makefile" | "GNUmakefile" => return Some("Makefile"),
        "Dockerfile" => return Some("Dockerfile"),
        _ => {}
    }
    let ext = file_name.rsplit_once('.')?.1.to_lowercase();
    Some(match ext.as_str() {
        "rs" => "Rust",
        "ts" | "mts" | "cts" => "TypeScript",
        "tsx" => "TSX",
        "js" | "mjs" | "cjs" => "JavaScript",
        "jsx" => "JSX",
        "svelte" => "Svelte",
        "vue" => "Vue",
        "py" | "pyi" => "Python",
        "go" => "Go",
        "java" => "Java",
        "kt" | "kts" => "Kotlin",
        "swift" => "Swift",
        "m" | "mm" => "Objective-C",
        "c" | "h" => "C",
        "cc" | "cpp" | "cxx" | "hpp" | "hh" | "hxx" => "C++",
        "cs" => "C#",
        "fs" | "fsx" => "F#",
        "rb" => "Ruby",
        "php" => "PHP",
        "dart" => "Dart",
        "scala" => "Scala",
        "ex" | "exs" => "Elixir",
        "erl" => "Erlang",
        "hs" => "Haskell",
        "lua" => "Lua",
        "zig" => "Zig",
        "sh" | "bash" | "zsh" | "fish" => "Shell",
        "ps1" => "PowerShell",
        "sql" => "SQL",
        "html" | "htm" => "HTML",
        "css" => "CSS",
        "scss" | "sass" => "Sass",
        "less" => "Less",
        "md" | "markdown" | "mdx" => "Markdown",
        "json" | "jsonc" => "JSON",
        "yml" | "yaml" => "YAML",
        "toml" => "TOML",
        "xml" | "plist" => "XML",
        "graphql" | "gql" => "GraphQL",
        "proto" => "Protobuf",
        "tf" => "Terraform",
        "astro" => "Astro",
        _ => return None,
    })
}

/// Lines in `bytes`, or None when it looks binary (a NUL in the first 8 KB).
fn count_lines(bytes: &[u8]) -> Option<usize> {
    if bytes[..bytes.len().min(8192)].contains(&0) {
        return None;
    }
    let newlines = bytes.iter().filter(|&&b| b == b'\n').count();
    let unterminated = !bytes.is_empty() && bytes[bytes.len() - 1] != b'\n';
    Some(newlines + usize::from(unterminated))
}

/// Count lines in the tracked files of the working tree, by language. Only
/// files in the index are read, so ignored build output never counts; lock
/// files, binaries and files over 2 MB are skipped.
pub fn line_counts(repo: &Repository) -> Result<LineCounts, CommitmentError> {
    let Some(workdir) = repo.workdir() else {
        return Ok(LineCounts {
            total_lines: 0,
            files: 0,
            languages: Vec::new(),
            capped: false,
        });
    };
    let index = repo.index()?;

    let mut by_lang: HashMap<&'static str, (usize, usize)> = HashMap::new();
    let mut other = (0usize, 0usize);
    let (mut total_lines, mut files, mut read) = (0, 0, 0);
    let mut capped = false;

    for entry in index.iter() {
        if read == LINE_COUNT_FILE_LIMIT {
            capped = true;
            break;
        }
        // Skip submodules (gitlinks) and symlinks.
        let mode = entry.mode;
        if mode == 0o160000 || mode == 0o120000 {
            continue;
        }
        let rel = String::from_utf8_lossy(&entry.path).into_owned();
        let file_name = rel.rsplit('/').next().unwrap_or(&rel);
        if is_lock_file(file_name) {
            continue;
        }
        let full = workdir.join(&rel);
        let Ok(meta) = std::fs::metadata(&full) else {
            continue; // deleted in the working tree
        };
        if !meta.is_file() || meta.len() > LINE_COUNT_MAX_FILE_BYTES {
            continue;
        }
        read += 1;
        let Ok(bytes) = std::fs::read(&full) else {
            continue;
        };
        let Some(lines) = count_lines(&bytes) else {
            continue;
        };
        files += 1;
        total_lines += lines;
        let slot = match language_of(file_name) {
            Some(lang) => by_lang.entry(lang).or_insert((0, 0)),
            None => &mut other,
        };
        slot.0 += 1;
        slot.1 += lines;
    }

    let mut languages: Vec<LanguageLines> = by_lang
        .into_iter()
        .map(|(name, (files, lines))| LanguageLines {
            name: name.to_string(),
            files,
            lines,
        })
        .collect();
    languages.sort_by(|a, b| b.lines.cmp(&a.lines).then_with(|| a.name.cmp(&b.name)));
    if languages.len() > TOP_LANGUAGES {
        for rest in languages.split_off(TOP_LANGUAGES) {
            other.0 += rest.files;
            other.1 += rest.lines;
        }
    }
    if other.1 > 0 {
        languages.push(LanguageLines {
            name: "Other".to_string(),
            files: other.0,
            lines: other.1,
        });
    }

    Ok(LineCounts {
        total_lines,
        files,
        languages,
        capped,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use git2::Signature;
    use std::fs;
    use tempfile::TempDir;

    fn commit_all(repo: &Repository, name: &str, email: &str, msg: &str) {
        let mut index = repo.index().unwrap();
        index
            .add_all(["*"].iter(), git2::IndexAddOption::DEFAULT, None)
            .unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let sig = Signature::now(name, email).unwrap();
        let parent = repo.head().ok().and_then(|h| h.peel_to_commit().ok());
        let parents: Vec<&git2::Commit> = parent.iter().collect();
        repo.commit(Some("HEAD"), &sig, &sig, msg, &tree, &parents)
            .unwrap();
    }

    fn setup() -> (TempDir, Repository) {
        let dir = TempDir::new().unwrap();
        let repo = Repository::init(dir.path()).unwrap();
        (dir, repo)
    }

    #[test]
    fn empty_repo_has_no_commits_or_readme() {
        let (_dir, repo) = setup();
        let info = project_info(&repo).unwrap();
        assert_eq!(info.commit_count, 0);
        assert!(info.last_commit_time.is_none());
        assert!(info.readme.is_none());
        assert!(info.committers.is_empty());
    }

    #[test]
    fn counts_changes_committers_and_readme() {
        let (dir, repo) = setup();
        let root = dir.path();
        fs::write(root.join("README.md"), "# Hi\n").unwrap();
        fs::write(root.join("a.rs"), "fn main() {}\n").unwrap();
        commit_all(&repo, "Ann", "ann@x.dev", "one");
        fs::write(root.join("b.rs"), "fn b() {}\n").unwrap();
        commit_all(&repo, "Ann B", "ANN@x.dev", "two");
        fs::write(root.join("c.rs"), "fn c() {}\n").unwrap();
        commit_all(&repo, "Bob", "bob@x.dev", "three");

        // One modified, one staged, one untracked.
        fs::write(root.join("a.rs"), "fn main() { }\n").unwrap();
        fs::write(root.join("d.rs"), "x\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new("d.rs")).unwrap();
        index.write().unwrap();
        fs::write(root.join("e.txt"), "y\n").unwrap();

        repo.remote("origin", "https://example.com/r.git").unwrap();

        let info = project_info(&repo).unwrap();
        assert_eq!(info.commit_count, 3);
        assert!(!info.commit_count_capped);
        assert_eq!(info.committer_count, 2);
        assert_eq!(info.committers[0].commits, 2, "same email counts once");
        assert_eq!(info.committers[1].name, "Bob");
        assert_eq!(info.last_commit_summary.as_deref(), Some("three"));
        assert_eq!(info.modified, 1);
        assert_eq!(info.staged, 1);
        assert_eq!(info.untracked, 1);
        assert_eq!(info.remotes.len(), 1);
        assert_eq!(info.local_branches, 1);
        assert_eq!(info.readme.as_deref(), Some("README.md"));

        let readme = read_readme(&repo).unwrap().unwrap();
        assert_eq!(readme.content, "# Hi\n");
    }

    #[test]
    fn prefers_readme_md() {
        let dir = TempDir::new().unwrap();
        fs::write(dir.path().join("README.txt"), "").unwrap();
        fs::write(dir.path().join("readme.md"), "").unwrap();
        assert_eq!(find_readme(dir.path()).as_deref(), Some("readme.md"));
    }

    #[test]
    fn line_counts_by_language_skipping_untracked_lock_and_binary() {
        let (dir, repo) = setup();
        let root = dir.path();
        fs::write(root.join("a.rs"), "1\n2\n3\n").unwrap();
        fs::write(root.join("b.rs"), "1\n2").unwrap(); // no trailing newline
        fs::write(root.join("c.ts"), "1\n").unwrap();
        fs::write(root.join("notes.unknownext"), "1\n2\n").unwrap();
        fs::write(root.join("Cargo.lock"), "1\n2\n3\n4\n").unwrap();
        fs::write(root.join("img.png"), [0u8, 1, 2, b'\n']).unwrap();
        commit_all(&repo, "A", "a@x", "init");
        fs::write(root.join("untracked.rs"), "1\n1\n1\n").unwrap();

        let counts = line_counts(&repo).unwrap();
        assert_eq!(counts.total_lines, 8);
        assert_eq!(counts.files, 4);
        assert_eq!(
            counts.languages,
            vec![
                LanguageLines {
                    name: "Rust".into(),
                    files: 2,
                    lines: 5
                },
                LanguageLines {
                    name: "TypeScript".into(),
                    files: 1,
                    lines: 1
                },
                LanguageLines {
                    name: "Other".into(),
                    files: 1,
                    lines: 2
                },
            ]
        );
    }

    #[test]
    fn count_lines_handles_edges() {
        assert_eq!(count_lines(b""), Some(0));
        assert_eq!(count_lines(b"a"), Some(1));
        assert_eq!(count_lines(b"a\n"), Some(1));
        assert_eq!(count_lines(b"a\0"), None);
    }
}
