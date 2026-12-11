//! Add to .gitignore (Changes › a new file's menu › Ignore…).

use git2::Repository;

use crate::error::CommitmentError;

/// Add `pattern` (a line such as `/build/out.log`, `*.log` or `/build/`) to
/// the repository's top-level .gitignore, making the file if there's none.
/// Nothing changes when the line is already there. Returns whether it was
/// added.
pub fn add_to_gitignore(repo: &Repository, pattern: &str) -> Result<bool, CommitmentError> {
    let pattern = pattern.trim();
    if pattern.is_empty() || pattern.contains('\n') || pattern.starts_with('#') {
        return Err(CommitmentError::Refused(
            "That isn't a pattern .gitignore can hold.".into(),
        ));
    }
    let dir = repo
        .workdir()
        .ok_or_else(|| CommitmentError::Refused("This repository has no working folder.".into()))?;
    let file = dir.join(".gitignore");
    let mut text = std::fs::read_to_string(&file).unwrap_or_default();
    if text.lines().any(|l| l.trim() == pattern) {
        return Ok(false);
    }
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(pattern);
    text.push('\n');
    std::fs::write(&file, text)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::test_support::init_repo;

    #[test]
    fn patterns_are_added_once_and_the_file_is_then_ignored() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let dir = repo.workdir().unwrap().to_path_buf();
        std::fs::write(dir.join(".gitignore"), "node_modules").unwrap();
        std::fs::write(dir.join("debug.log"), "x").unwrap();

        assert!(add_to_gitignore(&repo, "*.log").unwrap());
        assert!(!add_to_gitignore(&repo, " *.log ").unwrap());
        assert_eq!(
            std::fs::read_to_string(dir.join(".gitignore")).unwrap(),
            "node_modules\n*.log\n"
        );
        assert!(repo
            .status_should_ignore(std::path::Path::new("debug.log"))
            .unwrap());
        assert!(add_to_gitignore(&repo, "").is_err());
        assert!(add_to_gitignore(&repo, "# note").is_err());
    }
}
