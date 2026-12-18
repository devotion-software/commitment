//! Remote management and sync: list/add remotes, fetch, pull, push.
//!
//! Credentials: a linked account, what the user's git has saved (see
//! [`super::git_credential`]), the SSH agent and key files, then the defaults.
//! `file://` remotes need no credentials, which is what the tests exercise.

use git2::{
    AnnotatedCommit, AutotagOption, Cred, CredentialType, FetchOptions, PushOptions,
    RemoteCallbacks, Repository,
};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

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
    /// Your commits were replayed on top of the remote's (pull strategy:
    /// rebase).
    Rebased,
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
    if let Some(path) = crate::git::branch_stats::checkout_paths(repo).get(branch_name) {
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

/// Rename a remote: its remote-tracking branches and every branch tracking
/// it follow (git's own rename does both).
pub fn rename_remote(repo: &Repository, old: &str, new: &str) -> Result<(), CommitmentError> {
    if old == new {
        return Ok(());
    }
    if repo.find_remote(new).is_ok() {
        return Err(CommitmentError::Refused(format!(
            "There's already a remote called “{new}”."
        )));
    }
    let problems = repo.remote_rename(old, new)?;
    if let Some(spec) = problems.iter().flatten().next() {
        // Custom fetch refspecs git couldn't rewrite: say so, it's renamed.
        return Err(CommitmentError::Refused(format!(
            "Renamed, but its fetch setting “{spec}” wasn't updated: fix it in .git/config."
        )));
    }
    Ok(())
}

/// Remove a remote, its remote-tracking branches and branches' tracking of it.
pub fn remove_remote(repo: &Repository, name: &str) -> Result<(), CommitmentError> {
    repo.remote_delete(name)?;
    Ok(())
}

/// Change a remote's URL (fetch and push).
pub fn set_remote_url(repo: &Repository, name: &str, url: &str) -> Result<(), CommitmentError> {
    let url = url.trim();
    if url.is_empty() {
        return Err(CommitmentError::Refused("The URL can't be empty.".into()));
    }
    repo.find_remote(name)?;
    repo.remote_set_url(name, url)?;
    // A separate push URL would keep pointing at the old place.
    if repo.find_remote(name)?.pushurl().is_some_and(|p| p != url) {
        repo.remote_set_pushurl(name, None)?;
    }
    Ok(())
}

/// Make local `branch` track `upstream` (a remote-tracking branch such as
/// `origin/main`), or nothing when None.
pub fn set_upstream(
    repo: &Repository,
    branch: &str,
    upstream: Option<&str>,
) -> Result<(), CommitmentError> {
    let mut b = repo.find_branch(branch, git2::BranchType::Local)?;
    if let Some(u) = upstream {
        repo.find_branch(u, git2::BranchType::Remote).map_err(|_| {
            CommitmentError::Refused(format!("There's no remote branch “{u}”: fetch first?"))
        })?;
    }
    b.set_upstream(upstream)?;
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

// ── Progress and cancelling (fetch, pull, push) ─────────────────────────────

/// How far a fetch, pull or push has got: objects received (or sent) of the
/// total, and bytes so far.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Transfer {
    /// "receiving" or "sending".
    pub phase: &'static str,
    pub done: usize,
    pub total: usize,
    pub bytes: usize,
}

type TransferSink = Box<dyn FnMut(Transfer)>;

thread_local! {
    /// The watcher of the transfer running on this thread, if any, and its
    /// cancel flag (set from another thread by the Cancel button).
    static WATCH: std::cell::RefCell<Option<(TransferSink, Arc<AtomicBool>)>> =
        const { std::cell::RefCell::new(None) };
}

/// Run `f` (a fetch, pull or push on this thread) with its progress going to
/// `sink`; setting `cancel` stops it at the next progress report.
pub fn watched<T>(
    sink: impl FnMut(Transfer) + 'static,
    cancel: Arc<AtomicBool>,
    f: impl FnOnce() -> T,
) -> T {
    WATCH.with(|w| *w.borrow_mut() = Some((Box::new(sink), cancel)));
    let out = f();
    WATCH.with(|w| *w.borrow_mut() = None);
    out
}

/// Report progress to this thread's watcher; false when it was cancelled.
fn report(t: Transfer) -> bool {
    WATCH.with(|w| match w.borrow_mut().as_mut() {
        Some((sink, cancel)) => {
            if cancel.load(Ordering::Relaxed) {
                return false;
            }
            sink(t);
            true
        }
        None => true,
    })
}

/// Whether this thread's transfer was cancelled.
fn cancelled() -> bool {
    WATCH.with(|w| {
        w.borrow()
            .as_ref()
            .is_some_and(|(_, c)| c.load(Ordering::Relaxed))
    })
}

/// Every 1% (and the last), not every object.
fn worth_reporting(last: &mut usize, done: usize, total: usize) -> bool {
    let step = (total / 100).max(1);
    if done == total || done >= *last + step || done < *last {
        *last = done;
        true
    } else {
        false
    }
}

/// Build remote callbacks with credential resolution: a linked account's token
/// (`creds`) for HTTPS, then git's own credential helper, the SSH agent and the
/// defaults — each offered once (see [`Offered`]).
pub(crate) fn callbacks(creds: RemoteCreds) -> RemoteCallbacks<'static> {
    let mut cb = RemoteCallbacks::new();
    let mut received = 0usize;
    cb.transfer_progress(move |p| {
        if !worth_reporting(&mut received, p.received_objects(), p.total_objects()) {
            return !cancelled();
        }
        report(Transfer {
            phase: "receiving",
            done: p.received_objects(),
            total: p.total_objects(),
            bytes: p.received_bytes(),
        })
    });
    let mut sent = 0usize;
    cb.push_transfer_progress(move |done, total, bytes| {
        if worth_reporting(&mut sent, done, total) {
            report(Transfer {
                phase: "sending",
                done,
                total,
                bytes,
            });
        }
    });
    // Cancelling a push: before anything is sent (libgit2 can't stop the
    // upload itself once it's going).
    cb.sideband_progress(|_| !cancelled());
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

/// What git gives pre-push on stdin: one line per ref,
/// `<local ref> <local sha> <remote ref> <remote sha>`.
fn pre_push_input(updates: &[git2::PushUpdate<'_>]) -> String {
    updates
        .iter()
        .map(|u| {
            let local = if u.dst().is_zero() {
                "(delete)"
            } else {
                u.src_refname().unwrap_or("HEAD")
            };
            format!(
                "{local} {} {} {}\n",
                u.dst(),
                u.dst_refname().unwrap_or_default(),
                u.src()
            )
        })
        .collect()
}

/// How far a clone has got: objects received of the total, and bytes.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CloneProgress {
    pub received: usize,
    pub total: usize,
    pub bytes: usize,
}

/// Clone `url` into `dest` with the same credentials as fetch and push (a
/// linked account's token, the user's saved credentials, the SSH agent, key
/// files), reporting progress as objects arrive. Blocking: run it off the
/// async runtime.
pub fn clone_repo(
    url: &str,
    dest: &Path,
    creds: RemoteCreds,
    mut progress: impl FnMut(CloneProgress) + 'static,
) -> Result<Repository, CommitmentError> {
    let mut cb = callbacks(creds);
    let mut last = 0usize;
    cb.transfer_progress(move |p| {
        // Every 1% (and the last object), not every object.
        let step = (p.total_objects() / 100).max(1);
        let received = p.received_objects();
        if received == p.total_objects() || received >= last + step {
            last = received;
            progress(CloneProgress {
                received,
                total: p.total_objects(),
                bytes: p.received_bytes(),
            });
        }
        true
    });
    let mut fetch = FetchOptions::new();
    fetch.remote_callbacks(cb);
    Ok(git2::build::RepoBuilder::new()
        .fetch_options(fetch)
        .clone(url, dest)?)
}

/// Turn `dir`, a folder that isn't a repository yet, into a copy of the
/// repository at `url` without changing a single file in it: `git init`, add
/// it as `origin`, fetch, then put the remote's default branch here, tracking
/// it, with the index filled from its last commit (`git reset
/// origin/<branch>`). The folder's files then show as changes against the
/// remote: edited, new, or (for files only the remote has) deleted. An empty
/// remote leaves an empty repository whose first push publishes the branch.
/// On any failure the `.git` it made is removed, leaving the folder as it was.
/// Blocking: run it off the async runtime.
pub fn link_to_remote(
    dir: &Path,
    url: &str,
    creds: RemoteCreds,
) -> Result<Repository, CommitmentError> {
    let url = url.trim();
    if url.is_empty() {
        return Err(CommitmentError::Refused(
            "Enter the remote repository's URL.".into(),
        ));
    }
    if !dir.is_dir() {
        return Err(CommitmentError::InvalidPath(dir.display().to_string()));
    }
    let git_dir = dir.join(".git");
    if git_dir.exists() {
        return Err(CommitmentError::Refused(
            "This folder is already a Git repository.".into(),
        ));
    }
    let linked = (|| {
        let repo = Repository::init(dir)?;
        let default = {
            let mut remote = repo.remote("origin", url)?;
            let mut opts = FetchOptions::new();
            opts.remote_callbacks(callbacks(creds));
            opts.download_tags(AutotagOption::All);
            remote.fetch::<&str>(&[], Some(&mut opts), None)?;
            // The remote's HEAD, still known after the fetch disconnected.
            remote
                .default_branch()
                .ok()
                .and_then(|b| b.as_str().map(str::to_string))
        };
        check_out_linked_branch(&repo, default.as_deref())?;
        Ok(repo)
    })();
    if linked.is_err() {
        // Only the .git made above: it didn't exist when we started.
        let _ = std::fs::remove_dir_all(&git_dir);
    }
    linked
}

/// After [`link_to_remote`]'s fetch: make `origin`'s default branch (else
/// main, master, or its only branch) the current branch at the remote's
/// commit, tracking it, and fill the index from that commit. The working tree
/// is never touched.
fn check_out_linked_branch(
    repo: &Repository,
    remote_head: Option<&str>,
) -> Result<(), CommitmentError> {
    let has = |b: &str| {
        repo.find_reference(&format!("refs/remotes/origin/{b}"))
            .is_ok()
    };
    let mut remote_branches: Vec<String> = repo
        .branches(Some(git2::BranchType::Remote))?
        .flatten()
        .filter_map(|(b, _)| b.name().ok().flatten().map(str::to_string))
        .filter_map(|n| n.strip_prefix("origin/").map(str::to_string))
        .filter(|n| n != "HEAD")
        .collect();
    remote_branches.sort();
    let branch = remote_head
        .map(|h| h.trim_start_matches("refs/heads/").to_string())
        .filter(|b| has(b))
        .or_else(|| {
            ["main", "master"]
                .into_iter()
                .find(|b| has(b))
                .map(str::to_string)
        })
        .or_else(|| remote_branches.first().cloned());
    // An empty remote: nothing to take, the first push publishes.
    let Some(branch) = branch else {
        return Ok(());
    };
    let tracking = format!("origin/{branch}");
    let commit = repo
        .find_reference(&format!("refs/remotes/{tracking}"))?
        .peel_to_commit()?;
    let mut local = repo.branch(&branch, &commit, false)?;
    local.set_upstream(Some(&tracking))?;
    repo.set_head(&format!("refs/heads/{branch}"))?;
    let mut index = repo.index()?;
    index.read_tree(&commit.tree()?)?;
    index.write()?;
    let _ = repo.reference_symbolic(
        "refs/remotes/origin/HEAD",
        &format!("refs/remotes/{tracking}"),
        true,
        "link: origin's default branch",
    );
    Ok(())
}

/// Push the current branch to `remote_name`. Creates the upstream branch if it
/// does not yet exist (refs/heads/<branch>:refs/heads/<branch>), and — when the
/// local branch has no upstream yet — sets `<remote>/<branch>` as its upstream,
/// so a freshly published branch reports ahead/behind like any other.
/// `force` overwrites the remote branch even when it isn't a fast-forward.
#[cfg(test)] // The app pushes through the `_with` forms.
pub fn push(
    repo: &Repository,
    remote_name: &str,
    creds: RemoteCreds,
    force: bool,
) -> Result<(), CommitmentError> {
    push_with(repo, remote_name, creds, force, true)
}

/// [`push`], with `verify: false` skipping the pre-push hook (`--no-verify`).
pub fn push_with(
    repo: &Repository,
    remote_name: &str,
    creds: RemoteCreds,
    force: bool,
    verify: bool,
) -> Result<(), CommitmentError> {
    let head = repo.head()?;
    if !head.is_branch() {
        return Err(CommitmentError::DetachedHead);
    }
    let short = head
        .shorthand()
        .ok_or_else(|| CommitmentError::InvalidPath("HEAD has no ref name".into()))?
        .to_string();
    push_branch_with(repo, remote_name, &short, creds, force, verify)
}

/// Push the current branch only up to `oid`, one of its commits, leaving the
/// newer ones local (`git push <remote> <oid>:<branch>`). Never forced: the
/// remote takes it only as a fast-forward.
#[cfg(test)] // The app pushes through the `_with` forms.
pub fn push_to_commit(
    repo: &Repository,
    remote_name: &str,
    oid: &str,
    creds: RemoteCreds,
) -> Result<(), CommitmentError> {
    push_to_commit_with(repo, remote_name, oid, creds, true)
}

/// [`push_to_commit`], with `verify: false` skipping the pre-push hook.
pub fn push_to_commit_with(
    repo: &Repository,
    remote_name: &str,
    oid: &str,
    creds: RemoteCreds,
    verify: bool,
) -> Result<(), CommitmentError> {
    let head = repo.head()?;
    if !head.is_branch() {
        return Err(CommitmentError::DetachedHead);
    }
    let branch_name = head
        .shorthand()
        .ok_or_else(|| CommitmentError::InvalidPath("HEAD has no ref name".into()))?
        .to_string();
    let target = repo.revparse_single(oid)?.peel_to_commit()?.id();
    let tip = head.peel_to_commit()?.id();
    if target != tip && !repo.graph_descendant_of(tip, target)? {
        return Err(CommitmentError::Refused(format!(
            "That commit isn't on {branch_name}, so it can't be pushed as part of it."
        )));
    }
    let dest = push_destination(repo, remote_name, &branch_name);
    let dest_short = dest.trim_start_matches("refs/heads/").to_string();
    super::lfs::push_objects(repo, remote_name, &branch_name)?;
    if let Some(msg) = push_refspec(
        repo,
        remote_name,
        &format!("{target}:{dest}"),
        creds,
        None,
        verify,
    )? {
        return Err(CommitmentError::Refused(format!(
            "{remote_name} refused the push to {dest_short}: {msg}"
        )));
    }
    if let Ok(mut branch) = repo.find_branch(&branch_name, git2::BranchType::Local) {
        if branch.upstream().is_err() {
            // Best effort, as in `push_branch`.
            let _ = branch.set_upstream(Some(&format!("{remote_name}/{dest_short}")));
        }
    }
    Ok(())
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
    push_branch_with(repo, remote_name, branch_name, creds, force, true)
}

/// [`push_branch`], with `verify: false` skipping the pre-push hook.
pub fn push_branch_with(
    repo: &Repository,
    remote_name: &str,
    branch_name: &str,
    creds: RemoteCreds,
    force: bool,
    verify: bool,
) -> Result<(), CommitmentError> {
    let ref_name = format!("refs/heads/{branch_name}");
    repo.find_reference(&ref_name)?;
    // Where it goes: the branch it tracks on that remote, even under another
    // name (feature → origin/main), else the same name.
    let dest = push_destination(repo, remote_name, branch_name);
    let dest_short = dest.trim_start_matches("refs/heads/").to_string();
    let plus = if force { "+" } else { "" };
    let refspec = format!("{plus}{ref_name}:{dest}");
    // A force push only overwrites what we last saw there
    // (`--force-with-lease`): our remote-tracking ref, or nothing at all for a
    // branch we have never fetched.
    let lease = force.then(|| Lease {
        ref_name: dest.clone(),
        expected: repo
            .refname_to_id(&format!("refs/remotes/{remote_name}/{dest_short}"))
            .unwrap_or_else(|_| git2::Oid::zero()),
    });

    // libgit2 runs no pre-push hook: upload the branch's LFS files first.
    super::lfs::push_objects(repo, remote_name, branch_name)?;

    if let Some(msg) = push_refspec(repo, remote_name, &refspec, creds, lease, verify)? {
        return Err(CommitmentError::Refused(format!(
            "{remote_name} refused the push to {dest_short}: {msg}"
        )));
    }

    if let Ok(mut branch) = repo.find_branch(branch_name, git2::BranchType::Local) {
        if branch.upstream().is_err() {
            // Best effort: the push itself succeeded, so a missing
            // remote-tracking ref shouldn't turn it into an error.
            let _ = branch.set_upstream(Some(&format!("{remote_name}/{branch_name}")));
        }
    }
    Ok(())
}

/// The remote ref a push of `branch_name` to `remote_name` updates: its
/// upstream's branch when it tracks one there (`branch.<name>.merge`, which
/// may have another name), else `refs/heads/<branch_name>`.
pub(crate) fn push_destination(repo: &Repository, remote_name: &str, branch_name: &str) -> String {
    let same = format!("refs/heads/{branch_name}");
    let Ok(cfg) = repo.config() else { return same };
    let tracks_here = cfg
        .get_string(&format!("branch.{branch_name}.remote"))
        .is_ok_and(|r| r == remote_name);
    match cfg.get_string(&format!("branch.{branch_name}.merge")) {
        Ok(merge) if tracks_here && merge.starts_with("refs/heads/") => merge,
        _ => same,
    }
}

/// Push tag `name` to `remote_name` (it never moves a tag already there).
pub fn push_tag(
    repo: &Repository,
    remote_name: &str,
    name: &str,
    creds: RemoteCreds,
) -> Result<(), CommitmentError> {
    let ref_name = format!("refs/tags/{name}");
    repo.find_reference(&ref_name)?;
    if let Some(msg) = push_refspec(
        repo,
        remote_name,
        &format!("{ref_name}:{ref_name}"),
        creds,
        None,
        true,
    )? {
        return Err(CommitmentError::Refused(format!(
            "{remote_name} refused the tag {name}: {msg}"
        )));
    }
    Ok(())
}

/// Delete tag `name` on `remote_name`.
pub fn delete_remote_tag(
    repo: &Repository,
    remote_name: &str,
    name: &str,
    creds: RemoteCreds,
) -> Result<(), CommitmentError> {
    if let Some(msg) = push_refspec(
        repo,
        remote_name,
        &format!(":refs/tags/{name}"),
        creds,
        None,
        true,
    )? {
        return Err(CommitmentError::Refused(format!(
            "{remote_name} refused to delete the tag {name}: {msg}"
        )));
    }
    Ok(())
}

/// What a force push expects the remote's ref to be before it overwrites it.
struct Lease {
    ref_name: String,
    /// Zero when the branch shouldn't exist there yet.
    expected: git2::Oid,
}

/// Push one refspec to `remote_name`. libgit2 reports a ref the server turned
/// down (a protected branch, a hook that said no, missing write access) only
/// through `push_update_reference`, while `push` itself still returns `Ok`, so
/// this hands back the server's reason when it refused the update.
///
/// With a `lease`, the push is cancelled before anything is sent when the
/// remote's ref no longer points where we expect, so a force push can't wipe
/// out commits someone else pushed since our last fetch.
fn push_refspec(
    repo: &Repository,
    remote_name: &str,
    refspec: &str,
    creds: RemoteCreds,
    lease: Option<Lease>,
    verify: bool,
) -> Result<Option<String>, CommitmentError> {
    let mut remote = repo.find_remote(remote_name)?;
    let mut cb = callbacks(creds);
    let stale = std::rc::Rc::new(std::cell::Cell::new(false));
    // pre-push runs where git runs it: once the remote's refs are known
    // (unless skipped, `--no-verify`).
    let hook = verify
        .then(|| super::hooks::hook_path(repo, "pre-push"))
        .flatten();
    let hook_failed = std::rc::Rc::new(std::cell::RefCell::new(None::<CommitmentError>));
    // Always: it's also where a cancelled push stops, before sending.
    {
        let stale = stale.clone();
        let hook_failed = hook_failed.clone();
        let cwd = super::hooks::repo_cwd(repo);
        let name = remote_name.to_string();
        let url = remote.url().unwrap_or(remote_name).to_string();
        cb.push_negotiation(move |updates| {
            if cancelled() {
                return Err(git2::Error::from_str("cancelled"));
            }
            if let Some(lease) = &lease {
                let moved = updates.iter().any(|u| {
                    u.dst_refname() == Some(lease.ref_name.as_str()) && u.src() != lease.expected
                });
                if moved {
                    stale.set(true);
                    return Err(git2::Error::from_str(
                        "the remote branch moved since the last fetch",
                    ));
                }
            }
            if let Some(hook) = &hook {
                let input = pre_push_input(updates);
                if let Err(e) = super::hooks::run_at(
                    hook,
                    cwd.clone(),
                    "pre-push",
                    &[&name, &url],
                    Some(&input),
                ) {
                    *hook_failed.borrow_mut() = Some(e);
                    return Err(git2::Error::from_str("the pre-push hook stopped the push"));
                }
            }
            Ok(())
        });
    }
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
    let pushed = remote.push(&[refspec], Some(&mut opts));
    drop(opts);
    if let Some(e) = hook_failed.borrow_mut().take() {
        return Err(e);
    }
    if stale.get() {
        let branch = refspec
            .rsplit(':')
            .next()
            .and_then(|r| r.strip_prefix("refs/heads/"))
            .unwrap_or(refspec);
        return Err(CommitmentError::Refused(format!(
            "Someone pushed to {remote_name}/{branch} since you last fetched. \
             Pull (or fetch) first so their commits aren't overwritten."
        )));
    }
    pushed?;
    let msg = rejected.borrow_mut().take();
    Ok(msg)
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
    if let Some(msg) = push_refspec(repo, remote_name, &refspec, creds, None, true)? {
        return Err(CommitmentError::Refused(format!(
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

/// Pull = fetch + integrate. Fast-forwards when possible; otherwise combines
/// the two as the pull strategy says (git's `pull.rebase` / `pull.ff`, see
/// [`super::pull_strategy`]): a merge or a rebase, leaving conflicts for the
/// resolver, or — fast-forward only — refuses.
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
            return Err(CommitmentError::Refused(format!(
                "{branch_name} doesn't track a remote branch, so there's nothing to pull."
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
        use super::pull_strategy::{effective, PullStrategy};
        match effective(repo) {
            PullStrategy::Merge => normal_merge(repo, &fetch_commit),
            PullStrategy::Rebase => rebase_onto_upstream(repo, upstream_oid),
            PullStrategy::FastForwardOnly => Err(CommitmentError::Refused(format!(
                "{branch_name} and its remote branch both have new commits, and pulls here \
                 only fast-forward. Merge or rebase it yourself, or change \
                 \"When pulling\" in Repository Settings."
            ))),
        }
    } else {
        Err(CommitmentError::Refused(
            "The remote branch's changes can't be brought in here.".into(),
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

/// Replay the branch's own commits on top of `upstream` (`git pull --rebase`).
/// A conflict pauses the rebase for the resolver, as a rebase from History
/// does.
fn rebase_onto_upstream(
    repo: &Repository,
    upstream: git2::Oid,
) -> Result<PullOutcome, CommitmentError> {
    use super::rebase::{rebase_todo, run_rebase, RebaseAction, RebaseTodo};
    let base = upstream.to_string();
    let todos: Vec<RebaseTodo> = rebase_todo(repo, &base)?
        .into_iter()
        .map(|c| RebaseTodo {
            oid: c.oid,
            action: RebaseAction::Pick,
            message: None,
        })
        .collect();
    let result = run_rebase(repo, &base, &todos)?;
    Ok(if result.paused.is_some() {
        PullOutcome::Conflicts
    } else {
        PullOutcome::Rebased
    })
}

fn normal_merge(
    repo: &Repository,
    fetch_commit: &AnnotatedCommit,
) -> Result<PullOutcome, CommitmentError> {
    // Staged changes would be swept into the merge commit: refuse, as git does.
    super::conflict::refuse_if_staged(repo, "pulling")?;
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
    let sig = super::commit::user_signature(repo)?;
    let head_commit = repo.head()?.peel_to_commit()?;
    let their_commit = repo.find_commit(fetch_commit.id())?;
    super::signing::write_commit(
        repo,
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
    fn a_watched_fetch_reports_progress_and_stops_when_cancelled() {
        let (_up_tmp, up_path) = init_repo();
        let up = Repository::open(&up_path).unwrap();
        commit_file(&up, "a.txt", "one\n", "first");
        let clone_tmp = tempfile::tempdir().unwrap();
        let repo = Repository::clone(&format!("file://{up_path}"), clone_tmp.path()).unwrap();
        for i in 0..5 {
            commit_file(&up, &format!("f{i}.txt"), &"x\n".repeat(50), "more");
        }

        // Cancelled before it starts: it stops, and nothing arrives.
        let cancel = Arc::new(AtomicBool::new(true));
        let res = watched(|_| {}, cancel, || fetch(&repo, "origin", None));
        assert!(res.is_err());

        // Watched: progress up to everything received.
        let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let sink = seen.clone();
        watched(
            move |t| sink.borrow_mut().push(t),
            Arc::new(AtomicBool::new(false)),
            || fetch(&repo, "origin", None),
        )
        .unwrap();
        // A local (file://) fetch may skip the network progress entirely;
        // when it reports, it ends with everything received.
        let last = seen.borrow().last().copied();
        if let Some(last) = last {
            assert_eq!(last.phase, "receiving");
            assert_eq!(last.done, last.total);
        }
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

    #[test]
    fn offers_follow_what_the_server_allows() {
        // A linked account is only offered for user/password auth.
        let mut o = Offered::default();
        assert_eq!(
            next_offer(&mut o, CredentialType::SSH_KEY, true, 0),
            Offer::Agent
        );
        assert!(!o.account);
        // No key files: straight on to giving up.
        assert_eq!(
            next_offer(&mut o, CredentialType::SSH_KEY, true, 0),
            Offer::GiveUp
        );

        // DEFAULT (e.g. Negotiate) and USERNAME are each offered once.
        let mut o = Offered::default();
        let both = CredentialType::DEFAULT | CredentialType::USERNAME;
        assert_eq!(next_offer(&mut o, both, false, 0), Offer::Default);
        assert_eq!(next_offer(&mut o, both, false, 0), Offer::Username);
        assert_eq!(next_offer(&mut o, both, false, 0), Offer::GiveUp);

        // Without a linked account, user/password goes to the helper first.
        let mut o = Offered::default();
        assert_eq!(
            next_offer(&mut o, CredentialType::USER_PASS_PLAINTEXT, false, 0),
            Offer::Helper
        );
    }

    #[test]
    fn sign_in_refused_names_the_linked_account_or_the_host() {
        let account = Offered {
            account: true,
            helper: true,
            ..Offered::default()
        };
        let msg = sign_in_refused("https://github.com/me/r.git", account);
        assert!(msg.starts_with("github.com "), "{msg}");
        assert!(msg.contains("reconnect the account"));

        // Not http and nothing offered: the plain sentence.
        let msg = sign_in_refused("file:///tmp/r.git", Offered::default());
        assert!(msg.ends_with("needs you to sign in. Link your account in Settings › Accounts."));
    }

    #[test]
    fn remote_url_is_the_fetch_url_or_none() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        add_remote(&repo, "origin", "https://example.com/x.git").unwrap();
        assert_eq!(
            remote_url(&repo, "origin").as_deref(),
            Some("https://example.com/x.git")
        );
        assert_eq!(remote_url(&repo, "upstream"), None);
        assert!(list_remotes(&repo).unwrap()[0].url == "https://example.com/x.git");
    }

    #[test]
    fn remotes_can_be_renamed_repointed_removed_and_tracked() {
        let (_t, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let first = git2::Oid::from_str(&commit_file(&repo, "a.txt", "a\n", "first")).unwrap();
        add_remote(&repo, "origin", "https://example.com/x.git").unwrap();
        repo.reference("refs/remotes/origin/main", first, true, "test")
            .unwrap();
        let head = repo.head().unwrap().shorthand().unwrap().to_string();
        set_upstream(&repo, &head, Some("origin/main")).unwrap();
        assert!(set_upstream(&repo, &head, Some("origin/nope")).is_err());

        rename_remote(&repo, "origin", "home").unwrap();
        let names: Vec<_> = list_remotes(&repo)
            .unwrap()
            .into_iter()
            .map(|r| r.name)
            .collect();
        assert_eq!(names, vec!["home".to_string()]);
        // The tracking followed it.
        let b = repo.find_branch(&head, git2::BranchType::Local).unwrap();
        assert_eq!(b.upstream().unwrap().name().unwrap(), Some("home/main"));

        set_remote_url(&repo, "home", "git@example.com:x.git").unwrap();
        assert_eq!(
            remote_url(&repo, "home").as_deref(),
            Some("git@example.com:x.git")
        );
        assert!(set_remote_url(&repo, "home", " ").is_err());

        set_upstream(&repo, &head, None).unwrap();
        assert!(repo
            .find_branch(&head, git2::BranchType::Local)
            .unwrap()
            .upstream()
            .is_err());
        add_remote(&repo, "other", "https://example.com/y.git").unwrap();
        assert!(rename_remote(&repo, "home", "other").is_err());
        remove_remote(&repo, "home").unwrap();
        assert!(remote_url(&repo, "home").is_none());
    }

    #[test]
    fn add_remote_rejects_a_duplicate_or_invalid_name() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        add_remote(&repo, "origin", "https://example.com/x.git").unwrap();
        assert!(add_remote(&repo, "origin", "https://example.com/y.git").is_err());
        assert!(add_remote(&repo, "bad name", "https://example.com/y.git").is_err());
        // The original is untouched and nothing else was added.
        let remotes = list_remotes(&repo).unwrap();
        assert_eq!(remotes.len(), 1);
        assert_eq!(remotes[0].url, "https://example.com/x.git");
    }

    #[test]
    fn operations_on_an_unknown_remote_are_errors() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "one\n", "first");
        let main = repo.head().unwrap().shorthand().unwrap().to_string();
        assert!(fetch(&repo, "nowhere", None).is_err());
        assert!(pull(&repo, "nowhere", None).is_err());
        assert!(push(&repo, "nowhere", None, false).is_err());
        assert!(push_branch(&repo, "nowhere", &main, None, false).is_err());
        assert!(delete_remote_branch(&repo, "nowhere", &main, None).is_err());
    }

    /// A bare "server" repo seeded (by pushing) from a working repo, and a
    /// clone of the server. Commit in `seed` and push it to simulate
    /// teammates; `main` is the default branch's name.
    struct Server {
        _dirs: Vec<tempfile::TempDir>,
        bare: Repository,
        seed: Repository,
        clone: Repository,
        main: String,
    }

    fn server() -> Server {
        let (seed_tmp, seed_path) = init_repo();
        let seed = Repository::open(&seed_path).unwrap();
        commit_file(&seed, "a.txt", "one\n", "first");
        let main = seed.head().unwrap().shorthand().unwrap().to_string();

        let bare_tmp = tempfile::tempdir().unwrap();
        let bare = Repository::init_bare(bare_tmp.path()).unwrap();
        bare.set_head(&format!("refs/heads/{main}")).unwrap();
        let url = format!("file://{}", bare_tmp.path().to_str().unwrap());
        add_remote(&seed, "origin", &url).unwrap();
        push(&seed, "origin", None, false).unwrap();

        let clone_tmp = tempfile::tempdir().unwrap();
        let clone = Repository::clone(&url, clone_tmp.path()).unwrap();
        // Pulls merge here whatever the machine's own git config says, and
        // commit as the test identity (CI machines have none of their own).
        let mut config = clone.config().unwrap();
        config.set_str("pull.rebase", "false").unwrap();
        config.set_str("user.name", "Tester").unwrap();
        config.set_str("user.email", "tester@example.com").unwrap();
        Server {
            _dirs: vec![seed_tmp, bare_tmp, clone_tmp],
            bare,
            seed,
            clone,
            main,
        }
    }

    fn read(repo: &Repository, rel: &str) -> String {
        std::fs::read_to_string(repo.workdir().unwrap().join(rel)).unwrap()
    }

    #[test]
    fn push_publishes_the_branch_and_sets_its_upstream() {
        let s = server();
        // The seed's push created the branch on the server and tracks it.
        assert_eq!(
            s.bare
                .refname_to_id(&format!("refs/heads/{}", s.main))
                .unwrap(),
            s.seed.head().unwrap().target().unwrap()
        );
        let b = s
            .seed
            .find_branch(&s.main, git2::BranchType::Local)
            .unwrap();
        assert_eq!(
            b.upstream().unwrap().name().unwrap().unwrap(),
            format!("origin/{}", s.main)
        );
        assert_eq!(read(&s.clone, "a.txt"), "one\n");
    }

    #[test]
    fn pre_push_sees_the_refs_and_can_stop_the_push() {
        let s = server();
        let before = s
            .bare
            .refname_to_id(&format!("refs/heads/{}", s.main))
            .unwrap();
        commit_file(&s.seed, "b.txt", "two\n", "second");
        let log = s.seed.path().join("pre-push.log");
        crate::git::hooks::install(
            &s.seed,
            "pre-push",
            &format!(
                "echo \"$1\" >> '{0}'\ncat >> '{0}'\necho 'tests failed'\nexit 1",
                log.display()
            ),
        );
        match push(&s.seed, "origin", None, false).unwrap_err() {
            CommitmentError::HookFailed { hook, output } => {
                assert_eq!(hook, "pre-push");
                assert_eq!(output, "tests failed");
            }
            e => panic!("{e}"),
        }
        let new = s.seed.head().unwrap().target().unwrap();
        let seen = std::fs::read_to_string(&log).unwrap();
        let r = format!("refs/heads/{}", s.main);
        assert_eq!(seen, format!("origin\n{r} {new} {r} {before}\n"));
        assert_eq!(s.bare.refname_to_id(&r).unwrap(), before, "nothing pushed");

        // Push anyway (`--no-verify`) skips the hook.
        std::fs::remove_file(&log).unwrap();
        push_with(&s.seed, "origin", None, false, false).unwrap();
        assert_eq!(s.bare.refname_to_id(&r).unwrap(), new);
        assert!(!log.exists(), "the hook didn't run");

        commit_file(&s.seed, "c.txt", "three\n", "third");
        let new = s.seed.head().unwrap().target().unwrap();
        crate::git::hooks::install(&s.seed, "pre-push", "exit 0");
        push(&s.seed, "origin", None, false).unwrap();
        assert_eq!(s.bare.refname_to_id(&r).unwrap(), new);
    }

    #[test]
    fn push_to_commit_pushes_the_older_commits_and_keeps_the_newer_local() {
        let s = server();
        let r = format!("refs/heads/{}", s.main);
        let second = commit_file(&s.seed, "b.txt", "two\n", "second");
        let third = commit_file(&s.seed, "c.txt", "three\n", "third");
        commit_file(&s.seed, "d.txt", "four\n", "fourth");
        push_to_commit(&s.seed, "origin", &third, None).unwrap();
        assert_eq!(s.bare.refname_to_id(&r).unwrap().to_string(), third);
        // The remote-tracking ref follows, so one commit is left to push.
        let tracking = s
            .seed
            .refname_to_id(&format!("refs/remotes/origin/{}", s.main))
            .unwrap();
        assert_eq!(tracking.to_string(), third);
        // Going back is not a fast-forward: refused, nothing moves.
        assert!(push_to_commit(&s.seed, "origin", &second, None).is_err());
        assert_eq!(s.bare.refname_to_id(&r).unwrap().to_string(), third);
    }

    #[test]
    fn push_to_commit_refuses_a_commit_off_the_branch() {
        let s = server();
        let tip = s.seed.head().unwrap().peel_to_commit().unwrap();
        s.seed.branch("side", &tip, false).unwrap();
        s.seed.set_head("refs/heads/side").unwrap();
        s.seed.checkout_head(None).unwrap();
        let off = commit_file(&s.seed, "x.txt", "x\n", "elsewhere");
        s.seed.set_head(&format!("refs/heads/{}", s.main)).unwrap();
        s.seed
            .checkout_head(Some(git2::build::CheckoutBuilder::new().force()))
            .unwrap();
        assert!(matches!(
            push_to_commit(&s.seed, "origin", &off, None),
            Err(CommitmentError::Refused(_))
        ));
    }

    #[test]
    fn push_branch_publishes_a_branch_that_isnt_checked_out() {
        let s = server();
        let tip = s.clone.head().unwrap().peel_to_commit().unwrap();
        s.clone.branch("side", &tip, false).unwrap();

        push_branch(&s.clone, "origin", "side", None, false).unwrap();
        assert_eq!(s.bare.refname_to_id("refs/heads/side").unwrap(), tip.id());
        // HEAD didn't move.
        assert_eq!(s.clone.head().unwrap().shorthand(), Some(s.main.as_str()));
        let side = s
            .clone
            .find_branch("side", git2::BranchType::Local)
            .unwrap();
        assert_eq!(
            side.upstream().unwrap().name().unwrap(),
            Some("origin/side")
        );
    }

    #[test]
    fn push_goes_to_the_upstream_even_under_another_name() {
        let s = server();
        let tip = s.clone.head().unwrap().peel_to_commit().unwrap();
        let mut local = s.clone.branch("feature", &tip, false).unwrap();
        // feature tracks origin/<main>.
        local
            .set_upstream(Some(&format!("origin/{}", s.main)))
            .unwrap();
        s.clone.set_head("refs/heads/feature").unwrap();
        let new = commit_file(&s.clone, "c.txt", "three\n", "on feature");
        push_branch(&s.clone, "origin", "feature", None, false).unwrap();
        assert_eq!(
            s.bare
                .refname_to_id(&format!("refs/heads/{}", s.main))
                .unwrap()
                .to_string(),
            new
        );
        assert!(
            s.bare.refname_to_id("refs/heads/feature").is_err(),
            "no new branch made"
        );
    }

    #[test]
    fn push_branch_of_an_unknown_branch_is_an_error() {
        let s = server();
        assert!(push_branch(&s.clone, "origin", "ghost", None, false).is_err());
        assert!(s.bare.find_reference("refs/heads/ghost").is_err());
    }

    #[test]
    fn push_from_a_detached_head_is_refused() {
        let s = server();
        let tip = s.clone.head().unwrap().target().unwrap();
        s.clone.set_head_detached(tip).unwrap();
        assert!(matches!(
            push(&s.clone, "origin", None, false).unwrap_err(),
            CommitmentError::DetachedHead
        ));
    }

    #[test]
    fn non_fast_forward_push_needs_force() {
        let s = server();
        // A teammate pushes first.
        commit_file(&s.seed, "a.txt", "theirs\n", "theirs");
        push(&s.seed, "origin", None, false).unwrap();
        let theirs = s.seed.head().unwrap().target().unwrap();
        // Our clone has its own commit on top of the old tip.
        let ours = commit_file(&s.clone, "b.txt", "ours\n", "ours");
        let server_ref = format!("refs/heads/{}", s.main);

        assert!(push(&s.clone, "origin", None, false).is_err());
        assert_eq!(s.bare.refname_to_id(&server_ref).unwrap(), theirs);

        // Force, without having seen their commit: the lease refuses.
        let err = push(&s.clone, "origin", None, true).unwrap_err();
        assert!(
            matches!(&err, CommitmentError::Refused(m) if m.contains("since you last fetched")),
            "{err:?}"
        );
        assert_eq!(s.bare.refname_to_id(&server_ref).unwrap(), theirs);

        // Once fetched, forcing over it is a deliberate choice and goes through.
        fetch(&s.clone, "origin", None).unwrap();
        push(&s.clone, "origin", None, true).unwrap();
        assert_eq!(s.bare.refname_to_id(&server_ref).unwrap().to_string(), ours);
    }

    #[test]
    fn clone_reports_progress_and_checks_out() {
        let s = server();
        let dest = tempfile::tempdir().unwrap();
        let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let sink = seen.clone();
        let url = format!("file://{}", s.bare.path().display());
        let repo = clone_repo(&url, &dest.path().join("c"), None, move |p| {
            sink.borrow_mut().push(p)
        })
        .unwrap();
        assert_eq!(read(&repo, "a.txt"), "one\n");
        let seen = seen.borrow();
        let last = seen.last().expect("progress reported");
        assert!(last.total > 0 && last.received == last.total);
    }

    #[test]
    fn diverging_after_a_rewrite_reads_as_rewritten_but_a_teammates_push_doesnt() {
        let status = |r: &Repository| crate::git::status::get_status(r).unwrap();

        // A teammate pushed; we committed our own: both sides changed.
        let s = server();
        commit_file(&s.seed, "a.txt", "theirs\n", "theirs");
        push(&s.seed, "origin", None, false).unwrap();
        commit_file(&s.clone, "b.txt", "ours\n", "ours");
        fetch(&s.clone, "origin", None).unwrap();
        let st = status(&s.clone);
        assert_eq!((st.ahead, st.behind), (1, 1));
        assert!(!st.upstream_rewritten, "a pull, not a force push");

        // We pushed, then amended that commit here.
        let s = server();
        commit_file(&s.clone, "b.txt", "first\n", "mine");
        push(&s.clone, "origin", None, false).unwrap();
        let parent = s
            .clone
            .head()
            .unwrap()
            .peel_to_commit()
            .unwrap()
            .parent(0)
            .unwrap();
        s.clone
            .reset(parent.as_object(), git2::ResetType::Soft, None)
            .unwrap();
        commit_file(&s.clone, "b.txt", "amended\n", "mine, amended");
        let st = status(&s.clone);
        assert_eq!((st.ahead, st.behind), (1, 1));
        assert!(st.upstream_rewritten);
    }

    #[test]
    fn force_push_of_a_branch_we_never_fetched_is_refused() {
        let s = server();
        let tip = s.seed.head().unwrap().peel_to_commit().unwrap();
        s.seed.branch("side", &tip, false).unwrap();
        push_branch(&s.seed, "origin", "side", None, false).unwrap();
        // The clone makes its own "side" without fetching the server's.
        let mine = s.clone.head().unwrap().peel_to_commit().unwrap();
        s.clone.branch("side", &mine, true).unwrap();
        assert!(push_branch(&s.clone, "origin", "side", None, true).is_err());
        assert_eq!(s.bare.refname_to_id("refs/heads/side").unwrap(), tip.id());
    }

    #[test]
    fn fetch_updates_remote_branches_and_tags_but_not_local_ones() {
        let s = server();
        let before = s.clone.head().unwrap().target().unwrap();
        let new_tip = commit_file(&s.seed, "b.txt", "two\n", "second");
        push(&s.seed, "origin", None, false).unwrap();
        let tip = s.seed.head().unwrap().peel_to_commit().unwrap();
        s.seed.branch("feature", &tip, false).unwrap();
        push_branch(&s.seed, "origin", "feature", None, false).unwrap();
        // A lightweight tag on the server.
        s.bare
            .reference("refs/tags/v1.0", tip.id(), false, "tag")
            .unwrap();

        fetch(&s.clone, "origin", None).unwrap();
        let tracking = |name: &str| {
            s.clone
                .find_branch(name, git2::BranchType::Remote)
                .unwrap()
                .get()
                .target()
                .unwrap()
                .to_string()
        };
        assert_eq!(tracking(&format!("origin/{}", s.main)), new_tip);
        assert_eq!(tracking("origin/feature"), new_tip);
        assert_eq!(
            s.clone.refname_to_id("refs/tags/v1.0").unwrap().to_string(),
            new_tip
        );
        // The checked-out branch and its files haven't moved.
        assert_eq!(s.clone.head().unwrap().target().unwrap(), before);
        assert!(!s.clone.workdir().unwrap().join("b.txt").exists());
    }

    #[test]
    fn pull_without_an_upstream_is_an_error() {
        let s = server();
        let tip = s.clone.head().unwrap().peel_to_commit().unwrap();
        s.clone.branch("solo", &tip, false).unwrap();
        s.clone.set_head("refs/heads/solo").unwrap();
        let err = pull(&s.clone, "origin", None).unwrap_err();
        assert!(
            err.to_string()
                .contains("solo doesn't track a remote branch"),
            "{err}"
        );
    }

    #[test]
    fn pull_on_a_detached_head_is_refused() {
        let s = server();
        let tip = s.clone.head().unwrap().target().unwrap();
        s.clone.set_head_detached(tip).unwrap();
        assert!(matches!(
            pull(&s.clone, "origin", None).unwrap_err(),
            CommitmentError::DetachedHead
        ));
    }

    #[test]
    fn pull_with_local_only_commits_is_up_to_date() {
        let s = server();
        let ours = commit_file(&s.clone, "b.txt", "ours\n", "ours");
        assert_eq!(
            pull(&s.clone, "origin", None).unwrap(),
            PullOutcome::UpToDate
        );
        assert_eq!(s.clone.head().unwrap().target().unwrap().to_string(), ours);
    }

    #[test]
    fn diverged_pull_makes_a_merge_commit() {
        let s = server();
        commit_file(&s.seed, "theirs.txt", "t\n", "theirs");
        push(&s.seed, "origin", None, false).unwrap();
        let theirs = s.seed.head().unwrap().target().unwrap();
        let ours = commit_file(&s.clone, "ours.txt", "o\n", "ours");

        assert_eq!(pull(&s.clone, "origin", None).unwrap(), PullOutcome::Merged);
        let head = s.clone.head().unwrap().peel_to_commit().unwrap();
        assert_eq!(head.parent_count(), 2);
        assert_eq!(head.parent_id(0).unwrap().to_string(), ours);
        assert_eq!(head.parent_id(1).unwrap(), theirs);
        assert_eq!(head.summary(), Some("Merge remote-tracking branch"));
        assert_eq!(read(&s.clone, "theirs.txt"), "t\n");
        assert_eq!(read(&s.clone, "ours.txt"), "o\n");
        assert_eq!(s.clone.state(), git2::RepositoryState::Clean);
        // Still on the branch.
        assert_eq!(s.clone.head().unwrap().shorthand(), Some(s.main.as_str()));
    }

    #[test]
    fn diverged_pull_rebases_when_the_strategy_says_so() {
        let s = server();
        commit_file(&s.seed, "theirs.txt", "t\n", "theirs");
        push(&s.seed, "origin", None, false).unwrap();
        let theirs = s.seed.head().unwrap().target().unwrap();
        commit_file(&s.clone, "ours.txt", "o\n", "ours");
        s.clone
            .config()
            .unwrap()
            .set_str("pull.rebase", "true")
            .unwrap();

        assert_eq!(
            pull(&s.clone, "origin", None).unwrap(),
            PullOutcome::Rebased
        );
        let head = s.clone.head().unwrap().peel_to_commit().unwrap();
        // One line of history: our commit, now on top of theirs.
        assert_eq!(head.parent_count(), 1);
        assert_eq!(head.parent_id(0).unwrap(), theirs);
        assert_eq!(head.summary(), Some("ours"));
        assert_eq!(read(&s.clone, "theirs.txt"), "t\n");
        assert_eq!(read(&s.clone, "ours.txt"), "o\n");
        assert_eq!(s.clone.head().unwrap().shorthand(), Some(s.main.as_str()));
    }

    #[test]
    fn diverged_pull_is_refused_when_only_fast_forwards_are_allowed() {
        let s = server();
        commit_file(&s.seed, "theirs.txt", "t\n", "theirs");
        push(&s.seed, "origin", None, false).unwrap();
        let ours = commit_file(&s.clone, "ours.txt", "o\n", "ours");
        s.clone
            .config()
            .unwrap()
            .set_str("pull.ff", "only")
            .unwrap();

        let err = pull(&s.clone, "origin", None).unwrap_err();
        assert!(err.to_string().contains("only fast-forward"), "{err}");
        assert_eq!(s.clone.head().unwrap().target().unwrap().to_string(), ours);
    }

    #[test]
    fn diverged_pull_with_conflicts_leaves_the_merge_in_progress() {
        let s = server();
        commit_file(&s.seed, "a.txt", "theirs\n", "theirs");
        push(&s.seed, "origin", None, false).unwrap();
        let ours = commit_file(&s.clone, "a.txt", "ours\n", "ours");

        assert_eq!(
            pull(&s.clone, "origin", None).unwrap(),
            PullOutcome::Conflicts
        );
        assert_eq!(s.clone.head().unwrap().target().unwrap().to_string(), ours);
        assert!(s.clone.index().unwrap().has_conflicts());
        assert_eq!(s.clone.state(), git2::RepositoryState::Merge);
        assert!(read(&s.clone, "a.txt").contains("<<<<<<<"));
    }

    #[test]
    fn diverged_pull_refuses_while_changes_are_staged() {
        let s = server();
        commit_file(&s.seed, "theirs.txt", "t\n", "theirs");
        push(&s.seed, "origin", None, false).unwrap();
        let ours = commit_file(&s.clone, "ours.txt", "o\n", "ours");
        // Stage an edit without committing it.
        crate::git::test_support::write_file(s.clone.workdir().unwrap(), "a.txt", "staged\n");
        let mut index = s.clone.index().unwrap();
        index.add_path(std::path::Path::new("a.txt")).unwrap();
        index.write().unwrap();

        let err = pull(&s.clone, "origin", None).unwrap_err();
        assert!(matches!(err, CommitmentError::Refused(_)), "{err}");
        assert_eq!(s.clone.head().unwrap().target().unwrap().to_string(), ours);
        assert_eq!(s.clone.state(), git2::RepositoryState::Clean);
        assert!(!s.clone.workdir().unwrap().join("theirs.txt").exists());
        assert_eq!(read(&s.clone, "a.txt"), "staged\n");
    }

    #[test]
    fn pull_branch_with_only_local_commits_is_up_to_date() {
        let s = server();
        let tip = s.clone.head().unwrap().peel_to_commit().unwrap();
        let mut side = s.clone.branch("side", &tip, false).unwrap();
        push_branch(&s.clone, "origin", "side", None, false).unwrap();
        side.set_upstream(Some("origin/side")).unwrap();
        // A local commit on side (not checked out).
        let sig = crate::git::test_support::sig();
        let local = s
            .clone
            .commit(
                Some("refs/heads/side"),
                &sig,
                &sig,
                "local",
                &tip.tree().unwrap(),
                &[&tip],
            )
            .unwrap();

        assert_eq!(
            pull_branch(&s.clone, "side", None).unwrap(),
            BranchPullOutcome::UpToDate
        );
        assert_eq!(s.clone.refname_to_id("refs/heads/side").unwrap(), local);
    }

    #[test]
    fn pull_branch_whose_remote_branch_is_gone_has_no_upstream() {
        let s = server();
        let tip = s.clone.head().unwrap().peel_to_commit().unwrap();
        s.clone.branch("side", &tip, false).unwrap();
        push_branch(&s.clone, "origin", "side", None, false).unwrap();
        fetch(&s.clone, "origin", None).unwrap();
        // Deleted on the server (and its remote-tracking ref dropped).
        delete_remote_branch(&s.clone, "origin", "side", None).unwrap();
        assert!(s.bare.find_reference("refs/heads/side").is_err());

        assert_eq!(
            pull_branch(&s.clone, "side", None).unwrap(),
            BranchPullOutcome::NoUpstream
        );
        assert!(s.clone.find_branch("side", git2::BranchType::Local).is_ok());
    }

    // ── link_to_remote ──────────────────────────────────────────────────────

    /// A folder of files that isn't a repository yet.
    fn link_folder(files: &[(&str, &str)]) -> tempfile::TempDir {
        let tmp = tempfile::tempdir().unwrap();
        for (rel, contents) in files {
            crate::git::test_support::write_file(tmp.path(), rel, contents);
        }
        tmp
    }

    fn file_text(dir: &Path, rel: &str) -> String {
        std::fs::read_to_string(dir.join(rel)).unwrap()
    }

    fn link_status(repo: &Repository, rel: &str) -> git2::Status {
        let mut opts = git2::StatusOptions::new();
        opts.include_untracked(true);
        repo.statuses(Some(&mut opts))
            .unwrap()
            .iter()
            .find(|e| e.path() == Some(rel))
            .map(|e| e.status())
            .unwrap_or(git2::Status::CURRENT)
    }

    #[test]
    fn linking_keeps_every_file_and_shows_the_differences_as_changes() {
        let (_up_tmp, up_path) = init_repo();
        let up = Repository::open(&up_path).unwrap();
        commit_file(&up, "same.txt", "same\n", "first");
        commit_file(&up, "edited.txt", "theirs\n", "second");
        let tip = commit_file(&up, "remote-only.txt", "remote\n", "third");
        let main = up.head().unwrap().shorthand().unwrap().to_string();

        let folder = link_folder(&[
            ("same.txt", "same\n"),
            ("edited.txt", "mine\n"),
            ("new.txt", "new\n"),
        ]);
        let repo = link_to_remote(folder.path(), &format!("file://{up_path}"), None).unwrap();

        // Not one file changed, and none added.
        assert_eq!(file_text(folder.path(), "same.txt"), "same\n");
        assert_eq!(file_text(folder.path(), "edited.txt"), "mine\n");
        assert_eq!(file_text(folder.path(), "new.txt"), "new\n");
        assert!(!folder.path().join("remote-only.txt").exists());

        // On the remote's branch, at its commit, tracking it.
        let head = repo.head().unwrap();
        assert_eq!(head.shorthand(), Some(main.as_str()));
        assert_eq!(head.target().unwrap().to_string(), tip);
        let branch = repo.find_branch(&main, git2::BranchType::Local).unwrap();
        assert_eq!(
            branch.upstream().unwrap().name().unwrap(),
            Some(format!("origin/{main}").as_str())
        );
        assert_eq!(
            repo.find_remote("origin").unwrap().url(),
            Some(format!("file://{up_path}").as_str())
        );

        // The differences are unstaged changes.
        assert_eq!(link_status(&repo, "same.txt"), git2::Status::CURRENT);
        assert_eq!(link_status(&repo, "edited.txt"), git2::Status::WT_MODIFIED);
        assert_eq!(link_status(&repo, "new.txt"), git2::Status::WT_NEW);
        assert_eq!(
            link_status(&repo, "remote-only.txt"),
            git2::Status::WT_DELETED
        );
    }

    #[test]
    fn linking_takes_the_remotes_default_branch() {
        let (_up_tmp, up_path) = init_repo();
        let up = Repository::open(&up_path).unwrap();
        commit_file(&up, "a.txt", "one\n", "first");
        let first = up.head().unwrap().peel_to_commit().unwrap();
        up.branch("trunk", &first, false).unwrap();
        up.set_head("refs/heads/trunk").unwrap();
        let trunk_tip = commit_file(&up, "b.txt", "two\n", "on trunk");

        let folder = link_folder(&[("a.txt", "one\n")]);
        let repo = link_to_remote(folder.path(), &format!("file://{up_path}"), None).unwrap();
        assert_eq!(repo.head().unwrap().shorthand(), Some("trunk"));
        assert_eq!(
            repo.head().unwrap().target().unwrap().to_string(),
            trunk_tip
        );
    }

    #[test]
    fn linking_to_an_empty_remote_leaves_an_empty_repository() {
        let (_up_tmp, up_path) = init_repo();
        let folder = link_folder(&[("a.txt", "one\n")]);
        let repo = link_to_remote(folder.path(), &format!("file://{up_path}"), None).unwrap();
        assert!(repo.head().is_err(), "no commits yet");
        assert!(repo.find_remote("origin").is_ok());
        assert_eq!(file_text(folder.path(), "a.txt"), "one\n");
        assert_eq!(link_status(&repo, "a.txt"), git2::Status::WT_NEW);
    }

    #[test]
    fn a_failed_link_leaves_the_folder_as_it_was() {
        let folder = link_folder(&[("a.txt", "one\n")]);
        let missing = folder.path().join("no-such-remote");
        let err = link_to_remote(
            folder.path(),
            &format!("file://{}", missing.display()),
            None,
        );
        assert!(err.is_err());
        assert!(!folder.path().join(".git").exists());
        assert_eq!(file_text(folder.path(), "a.txt"), "one\n");
        let names: Vec<_> = std::fs::read_dir(folder.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, vec![std::ffi::OsString::from("a.txt")]);
    }

    #[test]
    fn linking_refuses_a_folder_that_is_already_a_repository() {
        let (_tmp, path) = init_repo();
        let linked = link_to_remote(Path::new(&path), "https://example.com/x.git", None);
        assert!(matches!(linked, Err(CommitmentError::Refused(_))));
        assert!(Path::new(&path).join(".git").exists(), "left alone");
    }

    #[test]
    fn linking_needs_a_url() {
        let folder = link_folder(&[("a.txt", "one\n")]);
        assert!(matches!(
            link_to_remote(folder.path(), "  ", None),
            Err(CommitmentError::Refused(_))
        ));
        assert!(!folder.path().join(".git").exists());
    }
}
