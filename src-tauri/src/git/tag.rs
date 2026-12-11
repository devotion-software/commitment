//! Tags: list, create (lightweight or annotated), delete, push and check out.

use git2::{Oid, Repository};
use serde::Serialize;

use crate::error::CommitmentError;

/// A tag, for the Branches view's Tags list.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TagInfo {
    pub name: String,
    /// The commit it marks (an annotated tag peeled).
    pub target: String,
    /// Annotated (has a message, tagger and date) rather than lightweight.
    pub annotated: bool,
    pub message: Option<String>,
    /// Unix seconds: the tag's date when annotated, else its commit's.
    pub timestamp: i64,
}

/// Every tag, newest first.
pub fn list_tags(repo: &Repository) -> Result<Vec<TagInfo>, CommitmentError> {
    let mut out = Vec::new();
    for r in repo.references_glob("refs/tags/*")?.flatten() {
        let Some(name) = r.shorthand().map(str::to_string) else {
            continue;
        };
        let Ok(commit) = r.peel_to_commit() else {
            continue; // A tag of a tree or blob: not one to show.
        };
        let tag = r.peel_to_tag().ok();
        out.push(TagInfo {
            name,
            target: commit.id().to_string(),
            annotated: tag.is_some(),
            message: tag
                .as_ref()
                .and_then(|t| t.message())
                .map(|m| m.trim_end().to_string())
                .filter(|m| !m.is_empty()),
            timestamp: tag
                .as_ref()
                .and_then(|t| t.tagger())
                .map_or(commit.time().seconds(), |s| s.when().seconds()),
        });
    }
    out.sort_by(|a, b| b.timestamp.cmp(&a.timestamp).then(a.name.cmp(&b.name)));
    Ok(out)
}

/// Tag commit `oid` as `name`: annotated when there's a message (signed by
/// you, from git config), lightweight otherwise.
pub fn create_tag(
    repo: &Repository,
    name: &str,
    oid: &str,
    message: Option<&str>,
) -> Result<(), CommitmentError> {
    let name = name.trim();
    if name.is_empty() || !git2::Reference::is_valid_name(&format!("refs/tags/{name}")) {
        return Err(CommitmentError::Refused(format!(
            "“{name}” can't be a tag name (no spaces, ~ ^ : ? * [ or ..)."
        )));
    }
    if repo.find_reference(&format!("refs/tags/{name}")).is_ok() {
        return Err(CommitmentError::Refused(format!(
            "There's already a tag called “{name}”."
        )));
    }
    let target = repo.find_commit(Oid::from_str(oid)?)?;
    match message.map(str::trim).filter(|m| !m.is_empty()) {
        Some(msg) => {
            let me = super::commit::user_signature(repo)?;
            repo.tag(name, target.as_object(), &me, &format!("{msg}\n"), false)?;
        }
        None => {
            repo.tag_lightweight(name, target.as_object(), false)?;
        }
    }
    Ok(())
}

/// Delete tag `name` here (not on any remote).
pub fn delete_tag(repo: &Repository, name: &str) -> Result<(), CommitmentError> {
    repo.tag_delete(name)?;
    Ok(())
}

/// Look at the code as tagged: check out its commit as a detached HEAD.
pub fn checkout_tag(repo: &Repository, name: &str) -> Result<(), CommitmentError> {
    let commit = repo
        .find_reference(&format!("refs/tags/{name}"))?
        .peel_to_commit()?;
    super::commit_actions::checkout_commit(repo, &commit.id().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::test_support::{commit_file, init_repo};

    #[test]
    fn tags_are_made_listed_checked_out_and_deleted() {
        let (_t, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let first = commit_file(&repo, "a.txt", "1\n", "first");
        let second = commit_file(&repo, "a.txt", "2\n", "second");

        create_tag(&repo, "v1.0", &first, None).unwrap();
        create_tag(&repo, "v2.0", &second, Some("Second release")).unwrap();
        assert!(create_tag(&repo, "v2.0", &first, None).is_err());
        assert!(create_tag(&repo, "bad name", &first, None).is_err());

        let tags = list_tags(&repo).unwrap();
        let v1 = tags.iter().find(|t| t.name == "v1.0").unwrap();
        let v2 = tags.iter().find(|t| t.name == "v2.0").unwrap();
        assert!(!v1.annotated);
        assert_eq!(v1.target, first);
        assert!(v2.annotated);
        assert_eq!(v2.message.as_deref(), Some("Second release"));
        assert_eq!(v2.target, second);

        checkout_tag(&repo, "v1.0").unwrap();
        assert!(repo.head_detached().unwrap());
        assert_eq!(repo.head().unwrap().target().unwrap().to_string(), first);

        delete_tag(&repo, "v1.0").unwrap();
        assert!(list_tags(&repo).unwrap().iter().all(|t| t.name != "v1.0"));
    }
}
