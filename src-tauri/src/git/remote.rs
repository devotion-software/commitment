//! Remote management and sync: list/add remotes, fetch, pull, push.
//!
//! Credentials: a linked account, what the user's git has saved (see
//! [`super::git_credential`]), the SSH agent and key files, then the defaults.
//! `file://` remotes need no credentials, which is what the tests exercise.

use git2::{
    AnnotatedCommit, AutotagOption, Cred, CredentialType, FetchOptions, PushOptions,
    RemoteCallbacks, Repository,
};
use std::path::PathBuf;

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

/// Outcome of updating a branch that isn't checked out from its remote
/// branch ([`pull_branch`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum BranchPullOutcome {
    /// It already has everything on its remote branch.
    UpToDate,
    /// Moved forward to its remote branch, taking `commits` new commits.
    FastForwarded { commits: usize },
    /// Both it and its remote branch have commits the other lacks: combining
    /// them needs a merge or rebase, which needs a checkout.
    #[serde(rename_all = "camelCase")]
    Diverged { ahead: usize, behind: usize },
    /// It doesn't track a remote branch.
    NoUpstream,
    /// It's checked out (here or in another worktree): pull it there instead,
    /// so that checkout's files stay in step with it.
    CheckedOut { path: String },
}

/// Update local branch `branch_name` from its remote branch without checking
/// it out, leaving the current branch and the working tree alone: fetch its
/// remote, then fast-forward the branch when that's all it takes.
pub fn pull_branch(
    repo: &Repository,
    branch_name: &str,
    creds: RemoteCreds,
) -> Result<BranchPullOutcome, CommitmentError> {
    if let Some((path, _)) = crate::git::branch_stats::checkouts(repo).get(branch_name) {
        return Ok(BranchPullOutcome::CheckedOut { path: path.clone() });
    }
    let ref_name = format!("refs/heads/{branch_name}");
    let upstream_ref = match repo.branch_upstream_name(&ref_name) {
        Ok(name) => name.as_str().unwrap_or_default().to_string(),
        Err(_) => return Ok(BranchPullOutcome::NoUpstream),
    };
    let remote_name = repo.branch_upstream_remote(&ref_name)?;
    let remote_name = remote_name.as_str().unwrap_or("origin").to_string();
    fetch(repo, &remote_name, creds)?;

    let local = repo.refname_to_id(&ref_name)?;
    let Ok(remote_tip) = repo.refname_to_id(&upstream_ref) else {
        // The remote branch is gone.
        return Ok(BranchPullOutcome::NoUpstream);
    };
    if local == remote_tip {
        return Ok(BranchPullOutcome::UpToDate);
    }
    let (ahead, behind) = repo.graph_ahead_behind(local, remote_tip)?;
    if behind == 0 {
        return Ok(BranchPullOutcome::UpToDate);
    }
    if ahead > 0 {
        return Ok(BranchPullOutcome::Diverged { ahead, behind });
    }
    repo.find_reference(&ref_name)?.set_target(
        remote_tip,
        &format!("pull: fast-forward {branch_name} to {upstream_ref}"),
    )?;
    Ok(BranchPullOutcome::FastForwarded { commits: behind })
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

/// Which credentials one remote operation has offered so far. libgit2 asks
/// again each time the server turns one down; offering the same one again
/// only loops until it gives up ("too many redirects or authentication
/// replays"), so each source is offered once and then the next is tried.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct Offered {
    account: bool,
    helper: bool,
    agent: bool,
    /// Key files in ~/.ssh offered so far.
    key_files: usize,
    default: bool,
    username: bool,
    /// The helper had a saved credential (so that's what was turned down).
    saved: bool,
}

/// What to offer next, given what the server allows and what's been offered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Offer {
    Account,
    Helper,
    Agent,
    /// The n-th usable key file in ~/.ssh.
    KeyFile(usize),
    Default,
    Username,
    /// Everything was turned down.
    GiveUp,
}

fn next_offer(
    offered: &mut Offered,
    allowed: CredentialType,
    has_account: bool,
    key_files: usize,
) -> Offer {
    let userpass = allowed.contains(CredentialType::USER_PASS_PLAINTEXT);
    if userpass && has_account && !offered.account {
        offered.account = true;
        return Offer::Account;
    }
    if userpass && !offered.helper {
        offered.helper = true;
        return Offer::Helper;
    }
    // SSH: the agent's keys, then the key files themselves (a key that was
    // never added to the agent still works).
    if allowed.contains(CredentialType::SSH_KEY) {
        if !offered.agent {
            offered.agent = true;
            return Offer::Agent;
        }
        if offered.key_files < key_files {
            offered.key_files += 1;
            return Offer::KeyFile(offered.key_files - 1);
        }
    }
    if allowed.contains(CredentialType::DEFAULT) && !offered.default {
        offered.default = true;
        return Offer::Default;
    }
    if allowed.contains(CredentialType::USERNAME) && !offered.username {
        offered.username = true;
        return Offer::Username;
    }
    Offer::GiveUp
}

/// A plain sentence for when every credential was turned down.
fn sign_in_refused(url: &str, offered: Offered) -> String {
    let host = crate::credentials::accounts::parse_host(url).unwrap_or_else(|| url.to_string());
    if offered.agent {
        return format!(
            "{host} didn't accept any of your SSH keys. Check that your key is added to your account on {host}; a key with a passphrase needs adding to the agent first (ssh-add)."
        );
    }
    if offered.saved {
        return format!(
            "{host} turned down the password git has saved for it. Sign in again with git in Terminal to update it, or link your account in Settings › Accounts."
        );
    }
    if offered.account {
        return format!(
            "{host} turned down the sign-in. The token for your linked account may have expired or not have access to this repository: reconnect the account in Settings › Accounts."
        );
    }
    if url.starts_with("http") {
        return format!(
            "{host} needs you to sign in, and git has no password saved for it. Link your account in Settings › Accounts — or, to use your SSH keys, change the remote to its SSH address (git@{host}:…)."
        );
    }
    format!("{host} needs you to sign in. Link your account in Settings › Accounts.")
}

/// Key pairs in ~/.ssh (private, public) usable without a passphrase — one
/// with a passphrase has to come through the agent.
fn ssh_key_files() -> Vec<(PathBuf, PathBuf)> {
    crate::credentials::ssh::detect_keys()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|k| {
            let private = PathBuf::from(&k.path);
            let text = std::fs::read_to_string(&private).ok()?;
            let key = ssh_key::PrivateKey::from_openssh(&text).ok()?;
            (!key.is_encrypted()).then(|| (private, PathBuf::from(&k.public_key_path)))
        })
        .collect()
}

/// Build remote callbacks with credential resolution: a linked account's token
/// (`creds`) for HTTPS, then git's own credential helper, the SSH agent and the
/// defaults — each offered once (see [`Offered`]).
fn callbacks(creds: RemoteCreds) -> RemoteCallbacks<'static> {
    let mut cb = RemoteCallbacks::new();
    let mut offered = Offered::default();
    // Read once, when SSH first asks for a key.
    let mut keys: Option<Vec<(PathBuf, PathBuf)>> = None;
    cb.credentials(move |url, username, allowed| loop {
        let key_count = if allowed.contains(CredentialType::SSH_KEY) {
            keys.get_or_insert_with(ssh_key_files).len()
        } else {
            0
        };
        match next_offer(&mut offered, allowed, creds.is_some(), key_count) {
            Offer::Account => {
                let (user, token) = creds.as_ref().expect("has_account");
                return Cred::userpass_plaintext(user, token);
            }
            Offer::Helper => {
                // What the user's own git has saved (its helpers may be set
                // in config libgit2 doesn't read), then libgit2's own lookup.
                if let Some((user, pass)) = super::git_credential::fill(url) {
                    offered.saved = true;
                    return Cred::userpass_plaintext(&user, &pass);
                }
                let helped = git2::Config::open_default()
                    .and_then(|cfg| Cred::credential_helper(&cfg, url, username));
                if let Ok(cred) = helped {
                    offered.saved = true;
                    return Ok(cred);
                }
                // No saved credential: on to the next source.
            }
            // libgit2 doesn't pass back the name it was given for a URL
            // without one: git hosts all use "git".
            Offer::Agent => {
                if let Ok(cred) = Cred::ssh_key_from_agent(username.unwrap_or("git")) {
                    return Ok(cred);
                }
                // No agent running: on to the key files.
            }
            Offer::KeyFile(i) => {
                let (private, public) = &keys.as_ref().expect("counted")[i];
                return Cred::ssh_key(username.unwrap_or("git"), Some(public), private, None);
            }
            Offer::Default => return Cred::default(),
            Offer::Username => return Cred::username(username.unwrap_or("git")),
            Offer::GiveUp => {
                return Err(git2::Error::new(
                    git2::ErrorCode::Auth,
                    git2::ErrorClass::Callback,
                    sign_in_refused(url, offered),
                ))
            }
        }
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

/// Delete branch `branch_name` on `remote_name` (pushes `:refs/heads/<branch>`)
/// and drop the local remote-tracking ref `<remote>/<branch>`. A branch that is
/// already gone there counts as deleted. Local branches are left alone.
pub fn delete_remote_branch(
    repo: &Repository,
    remote_name: &str,
    branch_name: &str,
    creds: RemoteCreds,
) -> Result<(), CommitmentError> {
    let refspec = format!(":refs/heads/{branch_name}");
    let mut remote = repo.find_remote(remote_name)?;
    let mut cb = callbacks(creds);
    let rejected = std::rc::Rc::new(std::cell::RefCell::new(None::<String>));
    let sink = rejected.clone();
    cb.push_update_reference(move |_refname, status| {
        if let Some(msg) = status {
            *sink.borrow_mut() = Some(msg.to_string());
        }
        Ok(())
    });
    let mut opts = PushOptions::new();
    opts.remote_callbacks(cb);
    remote.push(&[refspec.as_str()], Some(&mut opts))?;
    drop(opts);
    if let Some(msg) = rejected.borrow_mut().take() {
        return Err(CommitmentError::InvalidPath(format!(
            "{remote_name} refused to delete {branch_name}: {msg}"
        )));
    }
    if let Ok(mut tracking) = repo.find_branch(
        &format!("{remote_name}/{branch_name}"),
        git2::BranchType::Remote,
    ) {
        // Best effort: the remote branch is gone either way.
        let _ = tracking.delete();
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
    // Update the working tree first, safely: files the pull doesn't touch keep
    // their uncommitted edits, and if an edited file would be overwritten the
    // checkout fails before anything moves (like `git merge --ff-only`).
    let commit = repo.find_commit(target.id())?;
    let mut opts = git2::build::CheckoutBuilder::new();
    opts.safe();
    repo.checkout_tree(commit.as_object(), Some(&mut opts))
        .map_err(super::branch_actions::refuse_on_conflict)?;
    let ref_name = format!("refs/heads/{branch_name}");
    let mut reference = repo.find_reference(&ref_name)?;
    reference.set_target(target.id(), "pull: fast-forward")?;
    Ok(())
}

fn normal_merge(
    repo: &Repository,
    fetch_commit: &AnnotatedCommit,
) -> Result<PullOutcome, CommitmentError> {
    // Staged changes would be swept into the merge commit: refuse, as git does.
    let head_tree = repo.head()?.peel_to_tree()?;
    let staged = repo.diff_tree_to_index(Some(&head_tree), None, None)?;
    if staged.deltas().len() > 0 {
        return Err(CommitmentError::Refused(
            "You have staged changes. Commit or stash them before pulling.".into(),
        ));
    }
    let mut opts = git2::build::CheckoutBuilder::new();
    opts.safe();
    repo.merge(&[fetch_commit], None, Some(&mut opts))
        .map_err(super::branch_actions::refuse_on_conflict)?;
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
    fn pulls_a_branch_that_isnt_checked_out() {
        let (_up_tmp, up_path) = init_repo();
        let up = Repository::open(&up_path).unwrap();
        commit_file(&up, "a.txt", "one\n", "first");
        let first = up.head().unwrap().peel_to_commit().unwrap();
        up.branch("side", &first, false).unwrap();

        let clone_tmp = tempfile::tempdir().unwrap();
        let repo = Repository::clone(&format!("file://{up_path}"), clone_tmp.path()).unwrap();
        let main = repo.head().unwrap().shorthand().unwrap().to_string();
        let origin_side = repo
            .find_branch("origin/side", git2::BranchType::Remote)
            .unwrap()
            .get()
            .peel_to_commit()
            .unwrap();
        let mut side = repo.branch("side", &origin_side, false).unwrap();
        side.set_upstream(Some("origin/side")).unwrap();
        let head_before = repo.head().unwrap().target().unwrap();

        // Nothing new yet.
        assert_eq!(
            pull_branch(&repo, "side", None).unwrap(),
            BranchPullOutcome::UpToDate
        );

        // Two new commits on the remote's side branch: fast-forwarded, while
        // the checked-out branch and its files stay put.
        up.set_head("refs/heads/side").unwrap();
        commit_file(&up, "b.txt", "two\n", "second");
        commit_file(&up, "c.txt", "three\n", "third");
        assert_eq!(
            pull_branch(&repo, "side", None).unwrap(),
            BranchPullOutcome::FastForwarded { commits: 2 }
        );
        assert_eq!(
            repo.refname_to_id("refs/heads/side").unwrap(),
            up.head().unwrap().target().unwrap()
        );
        assert_eq!(repo.head().unwrap().target().unwrap(), head_before);
        assert!(!repo.workdir().unwrap().join("b.txt").exists());

        // A local commit on side plus another remote one: diverged, untouched.
        let tip = repo
            .find_reference("refs/heads/side")
            .unwrap()
            .peel_to_commit()
            .unwrap();
        let sig = crate::git::test_support::sig();
        let local = repo
            .commit(
                Some("refs/heads/side"),
                &sig,
                &sig,
                "local",
                &tip.tree().unwrap(),
                &[&tip],
            )
            .unwrap();
        commit_file(&up, "d.txt", "four\n", "fourth");
        assert_eq!(
            pull_branch(&repo, "side", None).unwrap(),
            BranchPullOutcome::Diverged {
                ahead: 1,
                behind: 1
            }
        );
        assert_eq!(repo.refname_to_id("refs/heads/side").unwrap(), local);

        // The checked-out branch is pulled the usual way instead.
        assert!(matches!(
            pull_branch(&repo, &main, None).unwrap(),
            BranchPullOutcome::CheckedOut { .. }
        ));
        // A branch with no remote branch.
        repo.branch("solo", &tip, false).unwrap();
        assert_eq!(
            pull_branch(&repo, "solo", None).unwrap(),
            BranchPullOutcome::NoUpstream
        );
    }

    #[test]
    fn deletes_a_branch_on_the_remote() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "one\n", "first");
        let tip = repo.head().unwrap().peel_to_commit().unwrap();
        repo.branch("done", &tip, false).unwrap();

        let bare_tmp = tempfile::tempdir().unwrap();
        let bare = Repository::init_bare(bare_tmp.path()).unwrap();
        add_remote(
            &repo,
            "origin",
            &format!("file://{}", bare_tmp.path().to_str().unwrap()),
        )
        .unwrap();
        push_branch(&repo, "origin", "done", None, false).unwrap();
        fetch(&repo, "origin", None).unwrap();
        assert!(bare.find_reference("refs/heads/done").is_ok());
        assert!(repo
            .find_branch("origin/done", git2::BranchType::Remote)
            .is_ok());

        delete_remote_branch(&repo, "origin", "done", None).unwrap();
        assert!(bare.find_reference("refs/heads/done").is_err());
        assert!(repo
            .find_branch("origin/done", git2::BranchType::Remote)
            .is_err());
        // The local branch stays.
        assert!(repo.find_branch("done", git2::BranchType::Local).is_ok());
        // Already gone: still fine.
        delete_remote_branch(&repo, "origin", "done", None).unwrap();
    }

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

    /// Upstream with a.txt, plus a clone of it; then one more upstream commit
    /// changing b.txt, so the clone's pull is a fast-forward.
    fn clone_one_behind() -> (tempfile::TempDir, tempfile::TempDir, Repository, String) {
        let (up_tmp, up_path) = init_repo();
        let up = Repository::open(&up_path).unwrap();
        commit_file(&up, "a.txt", "one\n", "first");
        commit_file(&up, "b.txt", "b\n", "second");
        let clone_tmp = tempfile::tempdir().unwrap();
        let repo = Repository::clone(&format!("file://{up_path}"), clone_tmp.path()).unwrap();
        let tip = commit_file(&up, "b.txt", "b2\n", "third");
        (up_tmp, clone_tmp, repo, tip)
    }

    #[test]
    fn fast_forward_pull_keeps_uncommitted_changes() {
        let (_up, _clone, repo, tip) = clone_one_behind();
        let root = repo.workdir().unwrap().to_path_buf();
        std::fs::write(root.join("a.txt"), "my edit\n").unwrap();
        std::fs::write(root.join("new.txt"), "untracked\n").unwrap();

        assert_eq!(
            pull(&repo, "origin", None).unwrap(),
            PullOutcome::FastForwarded
        );
        assert_eq!(repo.head().unwrap().target().unwrap().to_string(), tip);
        assert_eq!(std::fs::read_to_string(root.join("b.txt")).unwrap(), "b2\n");
        assert_eq!(
            std::fs::read_to_string(root.join("a.txt")).unwrap(),
            "my edit\n"
        );
        assert!(root.join("new.txt").exists());
        // Nothing reads as staged: the index matches the new HEAD.
        let status = crate::git::status::get_status(&repo).unwrap();
        assert!(status.staged.is_empty());
        assert_eq!(status.unstaged.len(), 2);
    }

    #[test]
    fn fast_forward_pull_refuses_to_overwrite_an_edited_file() {
        let (_up, _clone, repo, _tip) = clone_one_behind();
        let root = repo.workdir().unwrap().to_path_buf();
        let before = repo.head().unwrap().target().unwrap();
        std::fs::write(root.join("b.txt"), "my edit\n").unwrap();

        let err = pull(&repo, "origin", None).unwrap_err();
        assert!(matches!(err, CommitmentError::Refused(_)));
        assert_eq!(repo.head().unwrap().target().unwrap(), before);
        assert_eq!(
            std::fs::read_to_string(root.join("b.txt")).unwrap(),
            "my edit\n"
        );
    }

    #[test]
    fn each_credential_is_offered_once_then_it_gives_up() {
        let up = CredentialType::USER_PASS_PLAINTEXT;
        let mut o = Offered::default();
        assert_eq!(next_offer(&mut o, up, true, 0), Offer::Account);
        // The server turned the token down: not offered again.
        assert_eq!(next_offer(&mut o, up, true, 0), Offer::Helper);
        assert_eq!(next_offer(&mut o, up, true, 0), Offer::GiveUp);
        assert!(sign_in_refused("https://github.com/me/r.git", o).contains("Settings › Accounts"));

        // SSH to a URL without a user name: git asks for the name first,
        // then for a key — still without the name.
        let mut o = Offered::default();
        let ssh = CredentialType::SSH_KEY;
        assert_eq!(
            next_offer(&mut o, CredentialType::USERNAME, false, 0),
            Offer::Username
        );
        assert_eq!(next_offer(&mut o, ssh, false, 2), Offer::Agent);
        assert_eq!(next_offer(&mut o, ssh, false, 2), Offer::KeyFile(0));
        assert_eq!(next_offer(&mut o, ssh, false, 2), Offer::KeyFile(1));
        assert_eq!(next_offer(&mut o, ssh, false, 2), Offer::GiveUp);
        assert!(sign_in_refused("git@github.com:me/r.git", o).contains("SSH keys"));

        // HTTPS with nothing saved points at SSH; a saved password turned
        // down says so.
        let none = Offered::default();
        let msg = sign_in_refused("https://gitlab.example.com/g/r.git", none);
        assert!(msg.contains("no password saved") && msg.contains("git@gitlab.example.com"));
        let saved = Offered {
            helper: true,
            saved: true,
            ..Offered::default()
        };
        assert!(sign_in_refused("https://gitlab.example.com/g/r.git", saved)
            .contains("turned down the password"));
    }
}
