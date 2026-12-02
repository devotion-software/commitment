//! Remote management and sync: list/add remotes, fetch, pull, push.
//!
//! Credential handling here is deliberately minimal (SSH agent + git credential
//! helper + default) — full multi-account/OAuth credential resolution arrives in
//! M6. `file://` remotes need no credentials, which is what the tests exercise.

use git2::{
    AnnotatedCommit, AutotagOption, Cred, CredentialType, FetchOptions, PushOptions,
    RemoteCallbacks, Repository,
};
use serde::Serialize;

use super::dto::RemoteInfo;
use crate::error::CommitmentError;

/// Outcome of a pull operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PullOutcome {
    UpToDate,
    FastForwarded,
    Merged,
    Conflicts,
}

/// List configured remotes with their fetch URLs.
pub fn list_remotes(repo: &Repository) -> Result<Vec<RemoteInfo>, CommitmentError> {
    let mut out = Vec::new();
    for name in repo.remotes()?.iter().flatten() {
        let remote = repo.find_remote(name)?;
        out.push(RemoteInfo {
            name: name.to_string(),
            url: remote.url().unwrap_or_default().to_string(),
        });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

/// Add a new remote.
pub fn add_remote(repo: &Repository, name: &str, url: &str) -> Result<(), CommitmentError> {
    repo.remote(name, url)?;
    Ok(())
}

/// The fetch URL of a named remote, if any (used to resolve credentials).
pub fn remote_url(repo: &Repository, remote_name: &str) -> Option<String> {
    repo.find_remote(remote_name)
        .ok()
        .and_then(|r| r.url().map(str::to_string))
}

/// A resolved credential to use for an authenticated remote operation:
/// (username, token/password). Passed down from a linked account (M6).
pub type RemoteCreds = Option<(String, String)>;

/// Build remote callbacks with credential resolution. When `creds` is provided
/// (a linked account's token), it is offered for HTTPS user/pass auth; SSH keys
/// come from the agent, and the git credential helper / default are the
/// fallbacks.
fn callbacks(creds: RemoteCreds) -> RemoteCallbacks<'static> {
    let mut cb = RemoteCallbacks::new();
    cb.credentials(move |url, username, allowed| {
        if allowed.contains(CredentialType::USER_PASS_PLAINTEXT) {
            if let Some((user, token)) = &creds {
                return Cred::userpass_plaintext(user, token);
            }
        }
        if allowed.contains(CredentialType::SSH_KEY) {
            if let Some(user) = username {
                return Cred::ssh_key_from_agent(user);
            }
        }
        if allowed.contains(CredentialType::USER_PASS_PLAINTEXT) {
            if let Ok(cfg) = git2::Config::open_default() {
                if let Ok(cred) = Cred::credential_helper(&cfg, url, username) {
                    return Ok(cred);
                }
            }
        }
        if allowed.contains(CredentialType::DEFAULT) {
            return Cred::default();
        }
        Cred::username(username.unwrap_or("git"))
    });
    cb
}

/// Fetch from a remote, updating remote-tracking refs.
pub fn fetch(
    repo: &Repository,
    remote_name: &str,
    creds: RemoteCreds,
) -> Result<(), CommitmentError> {
    let mut remote = repo.find_remote(remote_name)?;
    let mut opts = FetchOptions::new();
    opts.remote_callbacks(callbacks(creds));
    opts.download_tags(AutotagOption::All);
    let refspecs: Vec<String> = remote
        .fetch_refspecs()?
        .iter()
        .flatten()
        .map(str::to_string)
        .collect();
    remote.fetch(&refspecs, Some(&mut opts), None)?;
    Ok(())
}

/// Push the current branch to `remote_name`. Creates the upstream branch if it
/// does not yet exist (refs/heads/<branch>:refs/heads/<branch>), and — when the
/// local branch has no upstream yet — sets `<remote>/<branch>` as its upstream,
/// so a freshly published branch reports ahead/behind like any other.
/// `force` overwrites the remote branch even when it isn't a fast-forward.
pub fn push(
    repo: &Repository,
    remote_name: &str,
    creds: RemoteCreds,
    force: bool,
) -> Result<(), CommitmentError> {
    let head = repo.head()?;
    if !head.is_branch() {
        return Err(CommitmentError::DetachedHead);
    }
    let short = head
        .shorthand()
        .ok_or_else(|| CommitmentError::InvalidPath("HEAD has no ref name".into()))?
        .to_string();
    push_branch(repo, remote_name, &short, creds, force)
}

/// Push local branch `branch` (checked out or not) to `remote_name`, setting
/// `<remote>/<branch>` as its upstream when it has none — the Branches view's
/// "Publish to <forge>".
pub fn push_branch(
    repo: &Repository,
    remote_name: &str,
    branch_name: &str,
    creds: RemoteCreds,
    force: bool,
) -> Result<(), CommitmentError> {
    let ref_name = format!("refs/heads/{branch_name}");
    repo.find_reference(&ref_name)?;
    let plus = if force { "+" } else { "" };
    let refspec = format!("{plus}{ref_name}:{ref_name}");

    let mut remote = repo.find_remote(remote_name)?;
    let mut opts = PushOptions::new();
    opts.remote_callbacks(callbacks(creds));
    remote.push(&[refspec.as_str()], Some(&mut opts))?;

    if let Ok(mut branch) = repo.find_branch(branch_name, git2::BranchType::Local) {
        if branch.upstream().is_err() {
            // Best effort: the push itself succeeded, so a missing
            // remote-tracking ref shouldn't turn it into an error.
            let _ = branch.set_upstream(Some(&format!("{remote_name}/{branch_name}")));
        }
    }
    Ok(())
}

/// Pull = fetch + integrate. Fast-forwards when possible; otherwise attempts a
/// merge, leaving conflicts in the working tree for the M5 resolver.
pub fn pull(
    repo: &Repository,
    remote_name: &str,
    creds: RemoteCreds,
) -> Result<PullOutcome, CommitmentError> {
    fetch(repo, remote_name, creds)?;

    let head = repo.head()?;
    if !head.is_branch() {
        return Err(CommitmentError::DetachedHead);
    }
    let branch_name = head
        .shorthand()
        .ok_or(CommitmentError::DetachedHead)?
        .to_string();

    let local_branch = repo.find_branch(&branch_name, git2::BranchType::Local)?;
    let upstream = match local_branch.upstream() {
        Ok(u) => u,
        Err(_) => {
            return Err(CommitmentError::InvalidPath(format!(
                "branch {branch_name} has no upstream configured"
            )))
        }
    };
    let upstream_oid = upstream
        .get()
        .target()
        .ok_or_else(|| CommitmentError::InvalidPath("upstream has no target".into()))?;
    let fetch_commit = repo.find_annotated_commit(upstream_oid)?;

    let (analysis, _) = repo.merge_analysis(&[&fetch_commit])?;

    if analysis.is_up_to_date() {
        Ok(PullOutcome::UpToDate)
    } else if analysis.is_fast_forward() {
        fast_forward(repo, &branch_name, &fetch_commit)?;
        Ok(PullOutcome::FastForwarded)
    } else if analysis.is_normal() {
        normal_merge(repo, &fetch_commit)
    } else {
        Err(CommitmentError::InvalidPath(
            "cannot integrate upstream changes".into(),
        ))
    }
}

fn fast_forward(
    repo: &Repository,
    branch_name: &str,
    target: &AnnotatedCommit,
) -> Result<(), CommitmentError> {
    let ref_name = format!("refs/heads/{branch_name}");
    let mut reference = repo.find_reference(&ref_name)?;
    reference.set_target(target.id(), "pull: fast-forward")?;
    repo.set_head(&ref_name)?;
    repo.checkout_head(Some(git2::build::CheckoutBuilder::default().force()))?;
    Ok(())
}

fn normal_merge(
    repo: &Repository,
    fetch_commit: &AnnotatedCommit,
) -> Result<PullOutcome, CommitmentError> {
    repo.merge(&[fetch_commit], None, None)?;
    let index = repo.index()?;
    if index.has_conflicts() {
        // Leave the merge in progress for the conflict resolver (M5).
        return Ok(PullOutcome::Conflicts);
    }
    // Clean merge — create the merge commit.
    let mut index = repo.index()?;
    let tree_id = index.write_tree()?;
    let tree = repo.find_tree(tree_id)?;
    let sig = match repo.signature() {
        Ok(s) => s.to_owned(),
        Err(_) => git2::Signature::now("Commitment", "commitment@localhost")?,
    };
    let head_commit = repo.head()?.peel_to_commit()?;
    let their_commit = repo.find_commit(fetch_commit.id())?;
    repo.commit(
        Some("HEAD"),
        &sig,
        &sig,
        "Merge remote-tracking branch",
        &tree,
        &[&head_commit, &their_commit],
    )?;
    repo.cleanup_state()?;
    Ok(PullOutcome::Merged)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::test_support::{commit_file, init_repo};

    #[test]
    fn add_and_list_remotes() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        add_remote(&repo, "origin", "https://example.com/x.git").unwrap();
        add_remote(&repo, "upstream", "https://example.com/y.git").unwrap();
        let remotes = list_remotes(&repo).unwrap();
        assert_eq!(remotes.len(), 2);
        assert_eq!(remotes[0].name, "origin");
        assert_eq!(remotes[1].name, "upstream");
    }

    /// End-to-end offline sync: clone → commit upstream → fetch/pull → push.
    #[test]
    fn fetch_pull_push_against_file_remote() {
        // 1. Create an "upstream" bare-ish repo by initialising a normal repo
        //    with a commit, then cloning it as our working repo.
        let (_up_tmp, up_path) = init_repo();
        let up = Repository::open(&up_path).unwrap();
        commit_file(&up, "a.txt", "one\n", "first");

        // Clone via file:// so no credentials are needed.
        let clone_tmp = tempfile::tempdir().unwrap();
        let url = format!("file://{up_path}");
        let repo = Repository::clone(&url, clone_tmp.path()).unwrap();

        // 2. Up-to-date pull right after clone.
        assert_eq!(pull(&repo, "origin", None).unwrap(), PullOutcome::UpToDate);

        // 3. New commit upstream, then fetch + fast-forward pull in the clone.
        commit_file(&up, "b.txt", "two\n", "second");
        let outcome = pull(&repo, "origin", None).unwrap();
        assert_eq!(outcome, PullOutcome::FastForwarded);
        assert!(repo.workdir().unwrap().join("b.txt").exists());

        // 4. Push a local commit back to the (non-bare) upstream is refused by
        //    git for the checked-out branch, so instead verify push plumbing by
        //    pushing to a fresh bare remote.
        let bare_tmp = tempfile::tempdir().unwrap();
        Repository::init_bare(bare_tmp.path()).unwrap();
        add_remote(
            &repo,
            "backup",
            &format!("file://{}", bare_tmp.path().to_str().unwrap()),
        )
        .unwrap();
        commit_file(&repo, "c.txt", "three\n", "third");
        push(&repo, "backup", None, false).unwrap();

        let bare = Repository::open_bare(bare_tmp.path()).unwrap();
        assert!(
            bare.branches(Some(git2::BranchType::Local))
                .unwrap()
                .count()
                >= 1
        );
        // A branch that already tracks origin keeps its upstream.
        let head = repo.head().unwrap();
        let current = repo
            .find_branch(head.shorthand().unwrap(), git2::BranchType::Local)
            .unwrap();
        assert!(current
            .upstream()
            .unwrap()
            .name()
            .unwrap()
            .unwrap()
            .starts_with("origin/"));

        // 5. Publishing a new branch (no upstream yet) sets its upstream.
        let tip = repo.head().unwrap().peel_to_commit().unwrap();
        repo.branch("feature", &tip, false).unwrap();
        repo.set_head("refs/heads/feature").unwrap();
        push(&repo, "backup", None, false).unwrap();
        let feature = repo
            .find_branch("feature", git2::BranchType::Local)
            .unwrap();
        assert_eq!(
            feature.upstream().unwrap().name().unwrap(),
            Some("backup/feature")
        );
    }
}
