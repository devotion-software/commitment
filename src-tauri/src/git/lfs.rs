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

fn read_lines(path: &PathBuf) -> Result<Vec<String>, CommitmentError> {
    match std::fs::read_to_string(path) {
        Ok(content) => Ok(content.lines().map(|l| l.to_string()).collect()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(CommitmentError::Io(e)),
    }
}

fn first_token(line: &str) -> Option<&str> {
    line.split_whitespace().next()
}

fn is_lfs_line(line: &str) -> bool {
    line.contains("filter=lfs")
}

/// Return the patterns currently tracked by LFS.
pub fn lfs_status(repo: &Repository) -> Result<LfsStatus, CommitmentError> {
    let lines = read_lines(&gitattributes_path(repo)?)?;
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
    let mut lines = read_lines(&path)?;
    let already = lines
        .iter()
        .any(|l| is_lfs_line(l) && first_token(l) == Some(pattern));
    if !already {
        lines.push(format!("{pattern} {LFS_ATTRS}"));
        write_lines(&path, &lines)?;
    }
    Ok(())
}

/// Stop tracking `pattern` with LFS (idempotent).
pub fn lfs_untrack(repo: &Repository, pattern: &str) -> Result<(), CommitmentError> {
    let path = gitattributes_path(repo)?;
    let lines = read_lines(&path)?;
    let kept: Vec<String> = lines
        .into_iter()
        .filter(|l| !(is_lfs_line(l) && first_token(l) == Some(pattern)))
        .collect();
    write_lines(&path, &kept)?;
    Ok(())
}

fn write_lines(path: &PathBuf, lines: &[String]) -> Result<(), CommitmentError> {
    if lines.is_empty() {
        // Remove an emptied .gitattributes rather than leaving a blank file.
        if path.exists() {
            std::fs::remove_file(path).map_err(CommitmentError::Io)?;
        }
        return Ok(());
    }
    let mut content = lines.join("\n");
    content.push('\n');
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
}
