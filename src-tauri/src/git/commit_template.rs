//! `commit.template`: the file git starts a commit message from. Read as git
//! does — `~/` is your home folder and a relative path is from the
//! repository's top folder — with its comment lines (`#`, or
//! `core.commentChar`) left out, since git strips them too.

use git2::Repository;
use std::path::PathBuf;

fn template_path(repo: &Repository, value: &str) -> Option<PathBuf> {
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    if let Some(rest) = value.strip_prefix("~/") {
        return dirs::home_dir().map(|h| h.join(rest));
    }
    let p = PathBuf::from(value);
    if p.is_absolute() {
        Some(p)
    } else {
        repo.workdir().map(|w| w.join(p))
    }
}

/// The message `commit.template` starts from, or None when there isn't one
/// (unset, missing, or nothing but comments).
pub fn commit_template(repo: &Repository) -> Option<String> {
    let config = repo.config().ok()?;
    let path = template_path(repo, &config.get_string("commit.template").ok()?)?;
    let text = std::fs::read_to_string(path).ok()?;
    let comment = config
        .get_string("core.commentChar")
        .ok()
        .filter(|c| c != "auto")
        .and_then(|c| c.chars().next())
        .filter(|c| !c.is_whitespace())
        .unwrap_or('#');
    let kept: Vec<&str> = text.lines().filter(|l| !l.starts_with(comment)).collect();
    let message = kept.join("\n").trim_end().to_string();
    let message = message.trim_start_matches('\n').to_string();
    (!message.trim().is_empty()).then_some(message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::test_support::init_repo;

    #[test]
    fn reads_the_template_without_its_comments() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        assert_eq!(commit_template(&repo), None);

        std::fs::write(
            repo.workdir().unwrap().join(".gitmessage"),
            "# Say why, not what\nfeat: \n\nTicket: \n# end\n",
        )
        .unwrap();
        let mut cfg = repo.config().unwrap();
        cfg.set_str("commit.template", ".gitmessage").unwrap();
        assert_eq!(commit_template(&repo).as_deref(), Some("feat: \n\nTicket:"));

        // Another comment character.
        cfg.set_str("core.commentChar", ";").unwrap();
        assert_eq!(
            commit_template(&repo).as_deref(),
            Some("# Say why, not what\nfeat: \n\nTicket: \n# end")
        );
    }

    #[test]
    fn a_missing_or_comment_only_template_is_none() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let mut cfg = repo.config().unwrap();
        cfg.set_str("commit.template", "nope.txt").unwrap();
        assert_eq!(commit_template(&repo), None);
        std::fs::write(repo.workdir().unwrap().join("c.txt"), "# only\n\n").unwrap();
        cfg.set_str("commit.template", "c.txt").unwrap();
        assert_eq!(commit_template(&repo), None);
    }
}
