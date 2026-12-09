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
        // The unborn branch is still named, and there's no HEAD commit.
        assert!(info.branch.is_some() && !info.detached);
        assert_eq!(info.head_oid, None);
        assert_eq!(info.local_branches, 0);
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

    #[test]
    fn count_lines_only_looks_for_nul_in_the_first_8_kb() {
        let mut late_nul = vec![b'x'; 8192];
        late_nul.extend_from_slice(b"\0\n");
        assert_eq!(count_lines(&late_nul), Some(1));
        let mut early_nul = vec![b'x'; 8191];
        early_nul.push(0);
        assert_eq!(count_lines(&early_nul), None);
        assert_eq!(count_lines(b"\n\n\n"), Some(3));
    }

    #[test]
    fn open_tells_a_missing_path_from_a_folder_that_isnt_a_repo() {
        let missing = TempDir::new().unwrap().path().join("gone");
        assert!(matches!(
            open(missing.to_str().unwrap()),
            Err(CommitmentError::InvalidPath(_))
        ));
        let plain = TempDir::new().unwrap();
        assert!(matches!(
            open(plain.path().to_str().unwrap()),
            Err(CommitmentError::RepoNotFound(_))
        ));
        let (dir, _repo) = setup();
        assert!(open(dir.path().to_str().unwrap()).is_ok());
    }

    #[test]
    fn open_wants_the_repository_root_not_a_subfolder() {
        let (dir, _repo) = setup();
        let sub = dir.path().join("src");
        fs::create_dir(&sub).unwrap();
        assert!(matches!(
            open(sub.to_str().unwrap()),
            Err(CommitmentError::RepoNotFound(_))
        ));
    }

    #[test]
    fn counts_branches_tags_stashes_and_head() {
        let (dir, mut repo) = setup();
        fs::write(dir.path().join("a.txt"), "1\n").unwrap();
        commit_all(&repo, "Ann", "ann@x.dev", "one");
        let head = repo.head().unwrap().peel_to_commit().unwrap();
        repo.branch("b1", &head, false).unwrap();
        repo.branch("b2", &head, false).unwrap();
        repo.tag_lightweight("v1", head.as_object(), false).unwrap();
        let sig = Signature::now("Ann", "ann@x.dev").unwrap();
        repo.tag("v2", head.as_object(), &sig, "annotated", false)
            .unwrap();
        let head_id = head.id();
        drop(head);
        for text in ["2\n", "3\n"] {
            fs::write(dir.path().join("a.txt"), text).unwrap();
            repo.stash_save(&sig, "wip", None).unwrap();
        }

        let info = project_info(&repo).unwrap();
        assert_eq!(info.local_branches, 3);
        assert_eq!(info.tags, 2);
        assert_eq!(info.stashes, 2);
        assert_eq!(info.head_oid, Some(head_id.to_string()));
        assert_eq!(info.last_commit_author.as_deref(), Some("Ann"));
        assert!(info.last_commit_time.is_some());
        assert!(!info.detached);
        assert!(info.branch.is_some());
        assert_eq!((info.staged, info.modified, info.untracked), (0, 0, 0));
    }

    #[test]
    fn detached_head_is_flagged_with_no_upstream() {
        let (dir, repo) = setup();
        fs::write(dir.path().join("a.txt"), "1\n").unwrap();
        commit_all(&repo, "Ann", "ann@x.dev", "one");
        let tip = repo.head().unwrap().target().unwrap();
        repo.set_head_detached(tip).unwrap();

        let info = project_info(&repo).unwrap();
        assert!(info.detached);
        // current_branch reports git's shorthand for a detached HEAD.
        assert_eq!(info.branch.as_deref(), Some("HEAD"));
        assert_eq!(info.upstream, None);
        assert!(!info.upstream_gone);
        assert_eq!(info.commit_count, 1);
    }

    #[test]
    fn reports_ahead_and_behind_its_upstream() {
        let (dir, repo) = setup();
        fs::write(dir.path().join("a.txt"), "1\n").unwrap();
        commit_all(&repo, "Ann", "ann@x.dev", "one");
        let base = repo.head().unwrap().peel_to_commit().unwrap();
        fs::write(dir.path().join("a.txt"), "2\n").unwrap();
        commit_all(&repo, "Ann", "ann@x.dev", "two");
        // The remote has a different commit on top of `base`.
        let sig = Signature::now("Bob", "bob@x.dev").unwrap();
        let theirs = repo
            .commit(None, &sig, &sig, "theirs", &base.tree().unwrap(), &[&base])
            .unwrap();
        repo.remote("origin", "https://example.com/r.git").unwrap();
        let name = repo.head().unwrap().shorthand().unwrap().to_string();
        repo.reference(&format!("refs/remotes/origin/{name}"), theirs, true, "test")
            .unwrap();
        repo.find_branch(&name, git2::BranchType::Local)
            .unwrap()
            .set_upstream(Some(&format!("origin/{name}")))
            .unwrap();

        let info = project_info(&repo).unwrap();
        assert_eq!(info.upstream, Some(format!("origin/{name}")));
        assert_eq!((info.ahead, info.behind), (1, 1));
        assert!(!info.upstream_gone);

        // The remote branch disappears: reported as gone.
        repo.find_reference(&format!("refs/remotes/origin/{name}"))
            .unwrap()
            .delete()
            .unwrap();
        let info = project_info(&repo).unwrap();
        assert!(info.upstream_gone);
        assert_eq!(info.upstream, None);
        assert_eq!((info.ahead, info.behind), (0, 0));
    }

    #[test]
    fn counts_conflicted_files_separately() {
        let (dir, repo) = setup();
        let root = dir.path();
        fs::write(root.join("a.txt"), "base\n").unwrap();
        commit_all(&repo, "Ann", "ann@x.dev", "base");
        let base = repo.head().unwrap().peel_to_commit().unwrap();
        fs::write(root.join("a.txt"), "ours\n").unwrap();
        commit_all(&repo, "Ann", "ann@x.dev", "ours");
        // A sibling commit changing the same line, merged in.
        let sig = Signature::now("Bob", "bob@x.dev").unwrap();
        let mut idx = repo.index().unwrap();
        let theirs_blob = repo.blob(b"theirs\n").unwrap();
        let mut tb = repo.treebuilder(Some(&base.tree().unwrap())).unwrap();
        tb.insert("a.txt", theirs_blob, 0o100644).unwrap();
        let theirs_tree = repo.find_tree(tb.write().unwrap()).unwrap();
        let theirs = repo
            .commit(None, &sig, &sig, "theirs", &theirs_tree, &[&base])
            .unwrap();
        let annotated = repo.find_annotated_commit(theirs).unwrap();
        repo.merge(&[&annotated], None, None).unwrap();
        idx.read(true).unwrap();
        assert!(idx.has_conflicts());
        fs::write(root.join("new.txt"), "x\n").unwrap();

        let info = project_info(&repo).unwrap();
        assert_eq!(info.conflicted, 1);
        assert_eq!(info.untracked, 1);
        assert_eq!((info.staged, info.modified), (0, 0));
    }

    #[test]
    fn committers_merge_names_across_emails_and_keep_the_top_five() {
        let (dir, repo) = setup();
        let mut n = 0;
        let mut commit_as = |name: &str, email: &str, times: usize| {
            for _ in 0..times {
                n += 1;
                fs::write(dir.path().join("f.txt"), format!("{n}\n")).unwrap();
                commit_all(&repo, name, email, "c");
            }
        };
        // Ann commits from two addresses (3 + 2), so she's one committer.
        commit_as("Ann", "ann@work.dev", 3);
        commit_as("Ann", "ann@home.dev", 2);
        commit_as("Bob", "bob@x.dev", 4);
        commit_as("Cat", "cat@x.dev", 1);
        commit_as("Dan", "dan@x.dev", 1);
        commit_as("Eve", "eve@x.dev", 1);
        commit_as("Fay", "fay@x.dev", 1);

        let info = project_info(&repo).unwrap();
        assert_eq!(info.commit_count, 13);
        assert_eq!(info.committer_count, 6);
        let top: Vec<(&str, usize)> = info
            .committers
            .iter()
            .map(|c| (c.name.as_str(), c.commits))
            .collect();
        // Most commits first, ties by name; only five are kept.
        assert_eq!(
            top,
            vec![("Ann", 5), ("Bob", 4), ("Cat", 1), ("Dan", 1), ("Eve", 1)]
        );
    }

    #[test]
    fn readme_lookup_ranks_names_and_ignores_folders() {
        let dir = TempDir::new().unwrap();
        assert_eq!(find_readme(dir.path()), None);

        // A folder called README doesn't count.
        fs::create_dir(dir.path().join("README")).unwrap();
        assert_eq!(find_readme(dir.path()), None);

        fs::write(dir.path().join("README.rst"), "").unwrap();
        assert_eq!(find_readme(dir.path()).as_deref(), Some("README.rst"));
        fs::write(dir.path().join("readme.TXT"), "").unwrap();
        assert_eq!(find_readme(dir.path()).as_deref(), Some("readme.TXT"));
        fs::write(dir.path().join("Readme.markdown"), "").unwrap();
        assert_eq!(find_readme(dir.path()).as_deref(), Some("Readme.markdown"));
        fs::write(dir.path().join("README.MD"), "").unwrap();
        assert_eq!(find_readme(dir.path()).as_deref(), Some("README.MD"));
        // Not README-ish.
        fs::write(dir.path().join("READMEFIRST"), "").unwrap();
        assert_eq!(find_readme(dir.path()).as_deref(), Some("README.MD"));
    }

    #[test]
    fn read_readme_is_none_without_one_or_in_a_bare_repo() {
        let (_dir, repo) = setup();
        assert_eq!(read_readme(&repo).unwrap(), None);
        let bare_dir = TempDir::new().unwrap();
        let bare = Repository::init_bare(bare_dir.path()).unwrap();
        assert_eq!(read_readme(&bare).unwrap(), None);
    }

    #[test]
    fn read_readme_replaces_invalid_utf8() {
        let (dir, repo) = setup();
        fs::write(dir.path().join("README"), b"caf\xe9\n").unwrap();
        let readme = read_readme(&repo).unwrap().unwrap();
        assert_eq!(readme.name, "README");
        assert_eq!(readme.content, "caf\u{FFFD}\n");
    }

    #[test]
    fn languages_come_from_special_names_and_case_insensitive_extensions() {
        assert_eq!(language_of("Makefile"), Some("Makefile"));
        assert_eq!(language_of("Dockerfile"), Some("Dockerfile"));
        assert_eq!(language_of("MAIN.RS"), Some("Rust"));
        assert_eq!(language_of("App.tsx"), Some("TSX"));
        assert_eq!(language_of("a.b.py"), Some("Python"));
        assert_eq!(language_of("LICENSE"), None);
        assert_eq!(language_of(".bashrc"), None);
        assert_eq!(language_of("notes.unknownext"), None);
        assert!(is_lock_file("Cargo.lock"));
        assert!(is_lock_file("package-lock.json"));
        assert!(!is_lock_file("package.json"));
    }

    #[test]
    fn line_counts_fold_languages_past_the_top_six_into_other() {
        let (dir, repo) = setup();
        // Seven languages with 7..1 lines, plus an unknown extension.
        let files = [
            ("a.rs", 7),
            ("b.ts", 6),
            ("c.py", 5),
            ("d.go", 4),
            ("e.rb", 3),
            ("f.lua", 2),
            ("g.zig", 1),
            ("h.weird", 1),
        ];
        for (name, lines) in files {
            fs::write(dir.path().join(name), "x\n".repeat(lines)).unwrap();
        }
        commit_all(&repo, "A", "a@x", "init");

        let counts = line_counts(&repo).unwrap();
        assert_eq!(counts.total_lines, 29);
        assert_eq!(counts.files, 8);
        assert!(!counts.capped);
        let names: Vec<&str> = counts.languages.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(
            names,
            vec!["Rust", "TypeScript", "Python", "Go", "Ruby", "Lua", "Other"]
        );
        assert_eq!(
            counts.languages.last().unwrap(),
            &LanguageLines {
                name: "Other".into(),
                files: 2,
                lines: 2
            }
        );
    }

    #[test]
    fn line_counts_skip_deleted_large_and_nested_lock_files() {
        let (dir, repo) = setup();
        let root = dir.path();
        fs::write(root.join("keep.rs"), "1\n2\n").unwrap();
        fs::write(root.join("gone.rs"), "1\n2\n3\n").unwrap();
        fs::create_dir_all(root.join("web")).unwrap();
        fs::write(root.join("web/package-lock.json"), "{\n}\n").unwrap();
        fs::write(
            root.join("big.rs"),
            "x\n".repeat((LINE_COUNT_MAX_FILE_BYTES / 2) as usize + 1),
        )
        .unwrap();
        commit_all(&repo, "A", "a@x", "init");
        fs::remove_file(root.join("gone.rs")).unwrap();

        let counts = line_counts(&repo).unwrap();
        assert_eq!(counts.total_lines, 2);
        assert_eq!(counts.files, 1);
        assert_eq!(
            counts.languages,
            vec![LanguageLines {
                name: "Rust".into(),
                files: 1,
                lines: 2
            }]
        );
    }

    #[test]
    fn line_counts_of_a_bare_repo_are_empty() {
        let dir = TempDir::new().unwrap();
        let bare = Repository::init_bare(dir.path()).unwrap();
        let counts = line_counts(&bare).unwrap();
        assert_eq!(counts.total_lines, 0);
        assert_eq!(counts.files, 0);
        assert!(counts.languages.is_empty());
        assert!(!counts.capped);
    }
}
