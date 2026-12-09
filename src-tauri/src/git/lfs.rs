//! Git LFS support.
//!
//! Track/untrack/status are implemented purely by editing `.gitattributes`
//! (no external tooling needed). `lfs_pull` shells out to the `git-lfs` binary,
//! which is the only way to actually fetch LFS objects — this is not the git
//! *engine* (that stays pure libgit2), just the separate LFS tool.

use git2::Repository;
use std::path::PathBuf;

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

/// Fetch LFS objects for the working tree by invoking `git-lfs`. Errors clearly
/// if the tool is not installed.
pub fn lfs_pull(repo: &Repository) -> Result<(), CommitmentError> {
    let workdir = repo
        .workdir()
        .ok_or_else(|| CommitmentError::InvalidPath("bare repository".into()))?;
    let output = std::process::Command::new("git-lfs")
        .arg("pull")
        .current_dir(workdir)
        .output()
        .map_err(|e| {
            CommitmentError::Io(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("git-lfs not available: {e}"),
            ))
        })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(CommitmentError::InvalidPath(format!(
            "git-lfs pull failed: {stderr}"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::test_support::init_repo;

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
