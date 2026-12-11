//! Submodule management: list, add, init, update.

use std::path::Path;

use git2::Repository;

use super::dto::SubmoduleInfo;
use crate::error::CommitmentError;

fn info(sm: &git2::Submodule) -> SubmoduleInfo {
    SubmoduleInfo {
        name: sm.name().unwrap_or_default().to_string(),
        path: sm.path().to_string_lossy().into_owned(),
        url: sm.url().map(str::to_string),
        head_oid: sm.head_id().map(|o| o.to_string()),
        workdir_oid: sm.workdir_id().map(|o| o.to_string()),
        initialized: sm.open().is_ok(),
    }
}

/// List all submodules.
pub fn list_submodules(repo: &Repository) -> Result<Vec<SubmoduleInfo>, CommitmentError> {
    let mut out: Vec<SubmoduleInfo> = repo.submodules()?.iter().map(info).collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

/// Add a submodule at `path` from `url`, cloning it.
pub fn add_submodule(
    repo: &Repository,
    url: &str,
    path: &str,
    creds: super::remote::RemoteCreds,
) -> Result<SubmoduleInfo, CommitmentError> {
    // libgit2 rejects a trailing slash on the submodule path; normalise it so a
    // directory-style path (natural from a folder picker) works.
    let path = path.trim_end_matches('/');
    let mut sm = repo.submodule(url, Path::new(path), true)?;
    {
        let mut clone_opts = update_options(creds);
        sm.clone(Some(&mut clone_opts))?;
    }
    sm.add_finalize()?;
    Ok(info(&sm))
}

/// Initialise a submodule's config (records it in `.git/config`).
pub fn init_submodule(repo: &Repository, name: &str) -> Result<(), CommitmentError> {
    let mut sm = repo.find_submodule(name)?;
    sm.init(false)?;
    Ok(())
}

/// Update (clone/checkout) a submodule to the commit recorded by the superproject.
pub fn update_submodule(
    repo: &Repository,
    name: &str,
    creds: super::remote::RemoteCreds,
) -> Result<(), CommitmentError> {
    let mut sm = repo.find_submodule(name)?;
    let mut opts = update_options(creds);
    sm.update(true, Some(&mut opts))?;
    Ok(())
}

/// A submodule's URL, resolved against the superproject's when relative.
pub fn submodule_url(repo: &Repository, name: &str) -> Option<String> {
    let sm = repo.find_submodule(name).ok()?;
    let url = sm.url()?.to_string();
    if !url.starts_with("../") && !url.starts_with("./") {
        return Some(url);
    }
    let base = super::remote::remote_url(repo, "origin")?;
    let mut parts: Vec<&str> = base.trim_end_matches('/').split('/').collect();
    for seg in url.split('/') {
        match seg {
            ".." => {
                parts.pop();
            }
            "." | "" => {}
            s => parts.push(s),
        }
    }
    Some(parts.join("/"))
}

/// Fetch with the same credentials as fetch and push (an account's token, saved
/// credentials, the SSH agent): without callbacks libgit2 can't reach a
/// private or SSH submodule at all.
fn update_options(creds: super::remote::RemoteCreds) -> git2::SubmoduleUpdateOptions<'static> {
    let mut fetch = git2::FetchOptions::new();
    fetch.remote_callbacks(super::remote::callbacks(creds));
    let mut opts = git2::SubmoduleUpdateOptions::new();
    opts.fetch(fetch);
    opts
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::test_support::{commit_file, init_repo};

    #[test]
    fn a_relative_submodule_url_resolves_against_origin() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        repo.remote("origin", "https://github.com/acme/app.git")
            .unwrap();
        std::fs::write(
            repo.workdir().unwrap().join(".gitmodules"),
            "[submodule \"lib\"]\n\tpath = lib\n\turl = ../lib.git\n",
        )
        .unwrap();
        assert_eq!(
            submodule_url(&repo, "lib").as_deref(),
            Some("https://github.com/acme/lib.git")
        );
    }

    #[test]
    fn add_and_list_submodule() {
        // Upstream repo to embed as a submodule.
        let (_up_tmp, up_path) = init_repo();
        let up = Repository::open(&up_path).unwrap();
        commit_file(&up, "lib.txt", "library\n", "lib init");

        // Parent repo.
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "main.txt", "app\n", "app init");

        assert!(list_submodules(&repo).unwrap().is_empty());

        let url = format!("file://{up_path}");
        let info = add_submodule(&repo, &url, "vendor/lib", None).unwrap();
        assert_eq!(info.path, "vendor/lib");
        assert!(info.initialized);

        let list = list_submodules(&repo).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].path, "vendor/lib");
        assert!(repo.workdir().unwrap().join("vendor/lib").exists());
    }
}
