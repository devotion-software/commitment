//! Git LFS support.
//!
//! Track/untrack/status are implemented purely by editing `.gitattributes`
//! (no external tooling needed). libgit2 has no LFS filter, so everything that
//! moves LFS content shells out to `git` / `git-lfs`, and only in repositories
//! that use LFS: staging an LFS file (the clean filter), restoring file content
//! after a checkout (the smudge filter), uploading objects before a push (the
//! pre-push hook) and pulling objects.

use git2::Repository;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::dto::LfsStatus;
use crate::error::CommitmentError;

const LFS_ATTRS: &str = "filter=lfs diff=lfs merge=lfs -text";

fn gitattributes_path(repo: &Repository) -> Result<PathBuf, CommitmentError> {
    let workdir = repo
        .workdir()
        .ok_or_else(|| CommitmentError::InvalidPath("bare repository".into()))?;
    Ok(workdir.join(".gitattributes"))
}

/// The file's lines, and the line ending it uses (kept when it's rewritten).
fn read_lines(path: &PathBuf) -> Result<(Vec<String>, &'static str), CommitmentError> {
    match std::fs::read_to_string(path) {
        Ok(content) => {
            let eol = if content.contains("\r\n") {
                "\r\n"
            } else {
                "\n"
            };
            Ok((content.lines().map(|l| l.to_string()).collect(), eol))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok((Vec::new(), "\n")),
        Err(e) => Err(CommitmentError::Io(e)),
    }
}

fn first_token(line: &str) -> Option<&str> {
    line.split_whitespace().next()
}

/// A pattern line with the `filter=lfs` attribute (not a comment that
/// mentions it).
fn is_lfs_line(line: &str) -> bool {
    !line.trim_start().starts_with('#')
        && line.split_whitespace().skip(1).any(|a| a == "filter=lfs")
}

/// Return the patterns currently tracked by LFS.
pub fn lfs_status(repo: &Repository) -> Result<LfsStatus, CommitmentError> {
    let (lines, _) = read_lines(&gitattributes_path(repo)?)?;
    let patterns = lines
        .iter()
        .filter(|l| is_lfs_line(l))
        .filter_map(|l| first_token(l).map(str::to_string))
        .collect();
    Ok(LfsStatus { patterns })
}

/// Track `pattern` with LFS (idempotent).
pub fn lfs_track(repo: &Repository, pattern: &str) -> Result<(), CommitmentError> {
    let path = gitattributes_path(repo)?;
    let (mut lines, eol) = read_lines(&path)?;
    let already = lines
        .iter()
        .any(|l| is_lfs_line(l) && first_token(l) == Some(pattern));
    if !already {
        lines.push(format!("{pattern} {LFS_ATTRS}"));
        write_lines(&path, &lines, eol)?;
    }
    Ok(())
}

/// Stop tracking `pattern` with LFS (idempotent).
pub fn lfs_untrack(repo: &Repository, pattern: &str) -> Result<(), CommitmentError> {
    let path = gitattributes_path(repo)?;
    let (lines, eol) = read_lines(&path)?;
    let count = lines.len();
    let kept: Vec<String> = lines
        .into_iter()
        .filter(|l| !(is_lfs_line(l) && first_token(l) == Some(pattern)))
        .collect();
    // Not tracked: leave the file exactly as it is.
    if kept.len() != count {
        write_lines(&path, &kept, eol)?;
    }
    Ok(())
}

fn write_lines(path: &PathBuf, lines: &[String], eol: &str) -> Result<(), CommitmentError> {
    if lines.is_empty() {
        // Remove an emptied .gitattributes rather than leaving a blank file.
        if path.exists() {
            std::fs::remove_file(path).map_err(CommitmentError::Io)?;
        }
        return Ok(());
    }
    let mut content = lines.join(eol);
    content.push_str(eol);
    std::fs::write(path, content).map_err(CommitmentError::Io)?;
    Ok(())
}

/// `git-lfs`: Homebrew's or a local install first, then whatever is on PATH.
/// An app opened from the Finder gets a PATH without /opt/homebrew/bin, so a
/// bare `git-lfs` wouldn't be found there.
fn lfs_binary() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = vec![
        "/opt/homebrew/bin/git-lfs".into(),
        "/usr/local/bin/git-lfs".into(),
    ];
    if let Some(path) = std::env::var_os("PATH") {
        candidates.extend(std::env::split_paths(&path).map(|d| d.join("git-lfs")));
    }
    candidates.into_iter().find(|p| p.is_file())
}

/// The installed `git` and `git-lfs`, or why LFS work can't be done.
struct Tools {
    git: PathBuf,
    lfs: PathBuf,
}

impl Tools {
    fn find() -> Result<Self, CommitmentError> {
        let git = super::git_credential::git_binary();
        let lfs = lfs_binary();
        match (git, lfs) {
            (Some(git), Some(lfs)) => Ok(Self { git, lfs }),
            (None, _) => Err(CommitmentError::Refused(
                "This repository uses Git LFS, which needs git installed. \
                 Install it (e.g. `brew install git git-lfs`) and try again."
                    .into(),
            )),
            (_, None) => Err(CommitmentError::Refused(
                "This repository uses Git LFS, but git-lfs isn't installed. \
                 Install it (e.g. `brew install git-lfs`) and try again, so \
                 large files aren't committed or pushed as plain blobs."
                    .into(),
            )),
        }
    }

    /// A command for `program` run in `workdir`: never prompts in a terminal,
    /// and finds `git` and `git-lfs` (each calls the other) even with the
    /// Finder's short PATH.
    fn command(&self, program: &Path, workdir: &Path) -> Command {
        let mut dirs: Vec<PathBuf> = [&self.git, &self.lfs]
            .iter()
            .filter_map(|p| p.parent().map(Path::to_path_buf))
            .collect();
        if let Some(path) = std::env::var_os("PATH") {
            dirs.extend(std::env::split_paths(&path));
        }
        let mut cmd = Command::new(program);
        cmd.current_dir(workdir)
            .env("GIT_TERMINAL_PROMPT", "0")
            .stdin(Stdio::null());
        if let Ok(path) = std::env::join_paths(dirs) {
            cmd.env("PATH", path);
        }
        cmd
    }

    /// `git` with the LFS filter configured on the command line, so it is used
    /// even where `git lfs install` was never run.
    fn git(&self, workdir: &Path) -> Command {
        let lfs = shell_quote(&self.lfs.to_string_lossy());
        let mut cmd = self.command(&self.git, workdir);
        cmd.arg("-c")
            .arg(format!("filter.lfs.process={lfs} filter-process"))
            .arg("-c")
            .arg(format!("filter.lfs.clean={lfs} clean -- %f"))
            .arg("-c")
            .arg(format!("filter.lfs.smudge={lfs} smudge -- %f"))
            .arg("-c")
            .arg("filter.lfs.required=true")
            .arg("--literal-pathspecs");
        cmd
    }

    fn lfs(&self, workdir: &Path) -> Command {
        self.command(&self.lfs, workdir)
    }
}

/// Quote `s` for the shell git runs filter commands through.
fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

fn run(mut cmd: Command, what: &str) -> Result<(), CommitmentError> {
    let output = cmd.output().map_err(|e| {
        CommitmentError::Io(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("{what}: {e}"),
        ))
    })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(CommitmentError::Refused(format!(
            "{what} failed: {}",
            stderr.trim()
        )));
    }
    Ok(())
}

fn workdir(repo: &Repository) -> Result<&Path, CommitmentError> {
    repo.workdir()
        .ok_or_else(|| CommitmentError::InvalidPath("bare repository".into()))
}

/// Whether the repository uses LFS at all: it has LFS objects, or its
/// top-level .gitattributes sends some files through the LFS filter. Cheap
/// enough to ask before every operation.
pub fn uses_lfs(repo: &Repository) -> bool {
    if repo.path().join("lfs").is_dir() {
        return true;
    }
    let Some(dir) = repo.workdir() else {
        return false;
    };
    std::fs::read_to_string(dir.join(".gitattributes"))
        .map(|s| s.lines().any(is_lfs_line))
        .unwrap_or(false)
}

/// Whether `rel_path` goes through the LFS filter (`filter=lfs` applies).
pub fn is_lfs_path(repo: &Repository, rel_path: &str) -> bool {
    repo.get_attr(
        Path::new(rel_path),
        "filter",
        git2::AttrCheckFlags::FILE_THEN_INDEX,
    )
    .ok()
    .flatten()
        == Some("lfs")
}

/// Of `rel_paths`, those that go through the LFS filter.
pub fn lfs_paths<'a>(repo: &Repository, rel_paths: &'a [String]) -> Vec<&'a String> {
    if !uses_lfs(repo) {
        return Vec::new();
    }
    rel_paths.iter().filter(|p| is_lfs_path(repo, p)).collect()
}

/// Stage `rel_paths` (all LFS-filtered) with git itself, so the LFS clean
/// filter turns each into a pointer and stores its content under .git/lfs.
/// libgit2 doesn't run that filter and would stage the whole file. A path
/// that is gone from the working tree has its deletion staged.
pub fn stage_with_git(repo: &Repository, rel_paths: &[&String]) -> Result<(), CommitmentError> {
    if rel_paths.is_empty() {
        return Ok(());
    }
    let tools = Tools::find()?;
    let mut cmd = tools.git(workdir(repo)?);
    cmd.args(["add", "-A", "--"]).args(rel_paths);
    run(cmd, "Staging Git LFS files")
}

/// Replace LFS pointer files in the working tree with their content, for the
/// objects already downloaded (`git lfs checkout`). libgit2 doesn't run the
/// smudge filter, so anything it checks out (a branch switch, a pull, a
/// rebase, a discard) leaves pointers behind. Does nothing in a repository
/// that doesn't use LFS.
pub fn smudge_worktree(repo: &Repository) -> Result<(), CommitmentError> {
    if repo.is_bare() || !uses_lfs(repo) {
        return Ok(());
    }
    let tools = Tools::find()?;
    let mut cmd = tools.lfs(workdir(repo)?);
    cmd.arg("checkout");
    run(cmd, "Restoring Git LFS files")
}

/// Upload the LFS objects `branch` needs to `remote_name` before the branch
/// itself is pushed (what git-lfs's pre-push hook does, which libgit2 never
/// runs). Without this the remote would get pointers to files it doesn't have.
pub fn push_objects(
    repo: &Repository,
    remote_name: &str,
    branch: &str,
) -> Result<(), CommitmentError> {
    if !uses_lfs(repo) {
        return Ok(());
    }
    let tools = Tools::find()?;
    let mut cmd = tools.lfs(workdir(repo)?);
    cmd.args(["push", "--", remote_name, branch]);
    run(cmd, "Uploading Git LFS files")
}

/// Fetch LFS objects for the working tree by invoking `git-lfs`. Errors clearly
/// if the tool is not installed.
pub fn lfs_pull(repo: &Repository) -> Result<(), CommitmentError> {
    let dir = workdir(repo)?;
    let tools = Tools::find()?;
    let mut cmd = tools.lfs(dir);
    cmd.arg("pull");
    run(cmd, "git-lfs pull")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::test_support::init_repo;

    #[test]
    fn lfs_paths_follow_the_filter_attribute() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        assert!(!uses_lfs(&repo));
        lfs_track(&repo, "*.psd").unwrap();
        assert!(uses_lfs(&repo));
        assert!(is_lfs_path(&repo, "art/cover.psd"));
        assert!(!is_lfs_path(&repo, "notes.txt"));
        let all = vec!["a.psd".to_string(), "b.txt".to_string()];
        assert_eq!(lfs_paths(&repo, &all), vec![&all[0]]);
    }

    #[test]
    fn shell_quote_survives_quotes_and_spaces() {
        assert_eq!(shell_quote("/a b/git-lfs"), "'/a b/git-lfs'");
        assert_eq!(shell_quote("it's"), "'it'\\''s'");
    }

    /// An LFS file is staged as a pointer, never as the whole file: through
    /// git-lfs when it's installed, and refused when it isn't.
    #[test]
    fn staging_an_lfs_file_stages_a_pointer_or_refuses() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        lfs_track(&repo, "*.bin").unwrap();
        let root = repo.workdir().unwrap().to_path_buf();
        let content = vec![7u8; 4096];
        std::fs::write(root.join("big.bin"), &content).unwrap();

        let staged = crate::git::stage::stage_file(&repo, "big.bin");
        let index = repo.index().unwrap();
        let entry = index.get_path(Path::new("big.bin"), 0);
        if Tools::find().is_err() {
            let err = staged.unwrap_err();
            assert!(matches!(err, CommitmentError::Refused(_)), "{err}");
            assert!(entry.is_none(), "nothing staged without git-lfs");
            return;
        }
        staged.unwrap();
        let blob = repo.find_blob(entry.expect("staged").id).unwrap();
        let text = std::str::from_utf8(blob.content()).unwrap();
        assert!(
            text.starts_with("version https://git-lfs.github.com/spec/v1"),
            "{text}"
        );
        assert!(blob.content().len() < 200);
        // The working copy is untouched, and reads as unchanged.
        assert_eq!(std::fs::read(root.join("big.bin")).unwrap(), content);
    }

    #[test]
    fn track_untrack_and_status() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();

        assert!(lfs_status(&repo).unwrap().patterns.is_empty());

        lfs_track(&repo, "*.psd").unwrap();
        lfs_track(&repo, "*.zip").unwrap();
        // Idempotent.
        lfs_track(&repo, "*.psd").unwrap();

        let status = lfs_status(&repo).unwrap();
        assert_eq!(status.patterns.len(), 2);
        assert!(status.patterns.contains(&"*.psd".to_string()));
        assert!(status.patterns.contains(&"*.zip".to_string()));

        lfs_untrack(&repo, "*.psd").unwrap();
        let status = lfs_status(&repo).unwrap();
        assert_eq!(status.patterns, vec!["*.zip".to_string()]);
    }

    #[test]
    fn untrack_preserves_non_lfs_attributes() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let attrs = repo.workdir().unwrap().join(".gitattributes");
        std::fs::write(
            &attrs,
            "*.txt text\n*.bin filter=lfs diff=lfs merge=lfs -text\n",
        )
        .unwrap();

        lfs_untrack(&repo, "*.bin").unwrap();

        let remaining = std::fs::read_to_string(&attrs).unwrap();
        assert!(remaining.contains("*.txt text"));
        assert!(!remaining.contains("filter=lfs"));
    }

    fn attrs_path(repo: &Repository) -> PathBuf {
        repo.workdir().unwrap().join(".gitattributes")
    }

    #[test]
    fn track_writes_the_lfs_attributes_line() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        lfs_track(&repo, "*.psd").unwrap();
        assert_eq!(
            std::fs::read_to_string(attrs_path(&repo)).unwrap(),
            "*.psd filter=lfs diff=lfs merge=lfs -text\n"
        );
    }

    #[test]
    fn track_appends_after_existing_lines_and_keeps_them() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        // No trailing newline on the last line.
        std::fs::write(attrs_path(&repo), "*.txt text\n*.sh eol=lf").unwrap();

        lfs_track(&repo, "*.bin").unwrap();
        assert_eq!(
            std::fs::read_to_string(attrs_path(&repo)).unwrap(),
            "*.txt text\n*.sh eol=lf\n*.bin filter=lfs diff=lfs merge=lfs -text\n"
        );
    }

    #[test]
    fn track_adds_an_lfs_line_even_when_the_pattern_has_other_attributes() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        std::fs::write(attrs_path(&repo), "*.psd binary\n").unwrap();

        lfs_track(&repo, "*.psd").unwrap();
        assert_eq!(lfs_status(&repo).unwrap().patterns, vec!["*.psd"]);
        // Untracking removes only the LFS line.
        lfs_untrack(&repo, "*.psd").unwrap();
        assert_eq!(
            std::fs::read_to_string(attrs_path(&repo)).unwrap(),
            "*.psd binary\n"
        );
    }

    #[test]
    fn patterns_match_exactly() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        lfs_track(&repo, "*.psd").unwrap();
        lfs_track(&repo, "*.PSD").unwrap();
        lfs_track(&repo, "art/*.psd").unwrap();
        assert_eq!(
            lfs_status(&repo).unwrap().patterns,
            vec!["*.psd", "*.PSD", "art/*.psd"]
        );

        // Untracking a pattern that isn't tracked changes nothing.
        let before = std::fs::read_to_string(attrs_path(&repo)).unwrap();
        lfs_untrack(&repo, "*.ps").unwrap();
        assert_eq!(std::fs::read_to_string(attrs_path(&repo)).unwrap(), before);

        lfs_untrack(&repo, "*.psd").unwrap();
        assert_eq!(
            lfs_status(&repo).unwrap().patterns,
            vec!["*.PSD", "art/*.psd"]
        );
    }

    #[test]
    fn untracking_the_last_pattern_removes_the_file() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        lfs_track(&repo, "*.zip").unwrap();
        assert!(attrs_path(&repo).exists());

        lfs_untrack(&repo, "*.zip").unwrap();
        assert!(!attrs_path(&repo).exists());
        assert!(lfs_status(&repo).unwrap().patterns.is_empty());
    }

    #[test]
    fn untrack_without_a_gitattributes_file_is_fine_and_creates_nothing() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        lfs_untrack(&repo, "*.zip").unwrap();
        assert!(!attrs_path(&repo).exists());
    }

    #[test]
    fn status_lists_only_lfs_lines_in_file_order() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        std::fs::write(
            attrs_path(&repo),
            "*.zip filter=lfs diff=lfs merge=lfs -text\n\
             \n\
             *.txt text eol=lf\n\
             *.mov   filter=lfs -text\n",
        )
        .unwrap();
        assert_eq!(lfs_status(&repo).unwrap().patterns, vec!["*.zip", "*.mov"]);
    }

    #[test]
    fn comments_that_mention_lfs_are_not_patterns() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        std::fs::write(
            attrs_path(&repo),
            "# filter=lfs for big files\n  # *.psd filter=lfs\n*.bin filter=lfs -text\n",
        )
        .unwrap();
        assert_eq!(lfs_status(&repo).unwrap().patterns, vec!["*.bin"]);
        lfs_untrack(&repo, "#").unwrap();
        assert_eq!(lfs_status(&repo).unwrap().patterns, vec!["*.bin"]);
    }

    #[test]
    fn untracking_a_pattern_that_isnt_tracked_leaves_the_file_untouched() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let content = "*.txt text\r\n*.zip filter=lfs -text\r\n";
        std::fs::write(attrs_path(&repo), content).unwrap();
        lfs_untrack(&repo, "*.png").unwrap();
        assert_eq!(std::fs::read_to_string(attrs_path(&repo)).unwrap(), content);
    }

    #[test]
    fn crlf_line_endings_are_kept_when_the_file_is_rewritten() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        std::fs::write(
            attrs_path(&repo),
            "*.txt text\r\n*.zip filter=lfs -text\r\n",
        )
        .unwrap();
        lfs_track(&repo, "*.png").unwrap();
        lfs_untrack(&repo, "*.zip").unwrap();
        assert_eq!(
            std::fs::read_to_string(attrs_path(&repo)).unwrap(),
            format!("*.txt text\r\n*.png {LFS_ATTRS}\r\n")
        );
    }

    #[test]
    fn bare_repositories_are_refused_without_running_git_lfs() {
        let tmp = tempfile::tempdir().unwrap();
        let repo = Repository::init_bare(tmp.path()).unwrap();
        for result in [
            lfs_status(&repo).map(|_| ()),
            lfs_track(&repo, "*.psd"),
            lfs_untrack(&repo, "*.psd"),
            lfs_pull(&repo),
        ] {
            let err = result.unwrap_err();
            assert!(matches!(err, CommitmentError::InvalidPath(_)), "{err}");
            assert!(err.to_string().contains("bare repository"));
        }
    }
}
