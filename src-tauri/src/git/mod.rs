//! Git engine — thin, well-tested wrappers around `git2`.
//!
//! All `git2` interaction lives here. Commands look repositories up in the
//! [`RepoRegistry`] (keyed by canonical working-directory path) and run
//! operations under a per-repo mutex, since `git2::Repository` is `Send` but
//! not `Sync`.

use dashmap::DashMap;
use git2::Repository;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::error::CommitmentError;

pub mod bisect;
pub mod blame;
pub mod branch;
pub mod branch_actions;
pub mod branch_stats;
pub mod cherrypick;
pub mod combined;
pub mod commit;
pub mod commit_actions;
pub mod commit_template;
pub mod conflict;
pub mod datewalk;
pub mod diff;
pub mod dto;
pub mod fuzzy;
pub mod git_credential;
pub mod history;
pub mod hooks;
pub mod hunk;
pub mod ignore;
pub mod lfs;
pub mod memo;
pub mod move_commits;
pub(crate) mod patch;
pub mod project_info;
pub mod pull_strategy;
pub mod rebase;
pub mod reflog;
pub mod remote;
pub mod search;
pub mod signing;
pub mod stage;
pub mod stash;
pub mod stash_info;
pub mod status;
pub mod submodule;
pub mod tag;
pub mod worktree;

#[cfg(test)]
mod edge_tests;
#[cfg(test)]
mod flow_tests;

/// Handle to an open repository, shared across commands/threads.
pub type RepoHandle = Arc<Mutex<Repository>>;

/// Concurrent registry of open repository handles across all tabs.
#[derive(Default)]
pub struct RepoRegistry {
    repos: DashMap<PathBuf, RepoHandle>,
}

impl RepoRegistry {
    pub fn new() -> Self {
        Self {
            repos: DashMap::new(),
        }
    }

    /// Canonical key for a repository: the canonicalised working directory
    /// (or the git dir for bare repos).
    fn canonical_key(repo: &Repository) -> Result<PathBuf, CommitmentError> {
        let path = repo.workdir().unwrap_or_else(|| repo.path());
        std::fs::canonicalize(path).map_err(CommitmentError::Io)
    }

    /// Open and register the repository located *exactly* at `path`. Unlike
    /// `Repository::discover`, this does not walk up the directory tree, so a
    /// folder that merely sits inside a repository is rejected rather than
    /// silently resolving to the enclosing repo. Returns its canonical key as a
    /// string (the identity used by every other command).
    pub fn open(&self, path: &str) -> Result<String, CommitmentError> {
        let p = Path::new(path);
        if !p.exists() {
            return Err(CommitmentError::InvalidPath(path.to_string()));
        }
        let repo = Repository::open(p).map_err(|_| CommitmentError::RepoNotFound(path.into()))?;
        let key = Self::canonical_key(&repo)?;
        let key_str = key.to_string_lossy().into_owned();
        self.repos
            .entry(key)
            .or_insert_with(|| Arc::new(Mutex::new(repo)));
        Ok(key_str)
    }

    /// Search `path` and its ancestors for an enclosing repository *without*
    /// registering it. Returns the canonical key of the discovered repo, or
    /// `None` if neither `path` nor any parent is a git repository. Used to
    /// offer "open the parent repository" when a picked folder is not itself a
    /// repo root.
    pub fn find_parent_repo(&self, path: &str) -> Result<Option<String>, CommitmentError> {
        let p = Path::new(path);
        if !p.exists() {
            return Err(CommitmentError::InvalidPath(path.to_string()));
        }
        match Repository::discover(p) {
            Ok(repo) => {
                let key = Self::canonical_key(&repo)?;
                Ok(Some(key.to_string_lossy().into_owned()))
            }
            Err(_) => Ok(None),
        }
    }

    /// Initialise a new repository at `path` (creating the directory if needed)
    /// and register it. Returns its canonical key.
    pub fn init(&self, path: &str) -> Result<String, CommitmentError> {
        std::fs::create_dir_all(path).map_err(CommitmentError::Io)?;
        let repo = Repository::init(path)?;
        let key = Self::canonical_key(&repo)?;
        let key_str = key.to_string_lossy().into_owned();
        self.repos
            .entry(key)
            .or_insert_with(|| Arc::new(Mutex::new(repo)));
        Ok(key_str)
    }

    /// Register a repository made elsewhere (a clone). Returns its canonical key.
    pub fn adopt(&self, repo: Repository) -> Result<String, CommitmentError> {
        let key = Self::canonical_key(&repo)?;
        let key_str = key.to_string_lossy().into_owned();
        self.repos
            .entry(key)
            .or_insert_with(|| Arc::new(Mutex::new(repo)));
        Ok(key_str)
    }

    /// Drop the handle for `path` (called when a tab closes). Idempotent.
    pub fn close(&self, path: &str) {
        // Try the canonical form first, then the raw path, so callers can pass
        // either the key returned by `open` or the original path.
        if let Ok(canon) = std::fs::canonicalize(path) {
            self.repos.remove(&canon);
        }
        self.repos.remove(&PathBuf::from(path));
    }

    /// Number of currently-open repositories (used in tests / diagnostics).
    #[allow(dead_code)]
    pub fn len(&self) -> usize {
        self.repos.len()
    }

    #[allow(dead_code)]
    pub fn is_empty(&self) -> bool {
        self.repos.is_empty()
    }

    /// Look up an open repository handle, opening it on demand if the registry
    /// was evicted or the tab predates this process.
    fn handle(&self, path: &str) -> Result<RepoHandle, CommitmentError> {
        let canon = std::fs::canonicalize(path)
            .map_err(|_| CommitmentError::RepoNotFound(path.to_string()))?;
        if let Some(h) = self.repos.get(&canon) {
            return Ok(h.clone());
        }
        // Not present — discover and insert.
        self.open(path)?;
        self.repos
            .get(&canon)
            .map(|h| h.clone())
            .ok_or_else(|| CommitmentError::RepoNotOpen(path.to_string()))
    }

    /// Run `f` with a locked reference to the repository at `path`.
    pub fn with_repo<T>(
        &self,
        path: &str,
        f: impl FnOnce(&Repository) -> Result<T, CommitmentError>,
    ) -> Result<T, CommitmentError> {
        let handle = self.handle(path)?;
        let repo = handle
            .lock()
            .map_err(|_| CommitmentError::RepoNotOpen(path.to_string()))?;
        reload_index(&repo);
        with_lfs_content(&repo, f)
    }

    /// Run `f` on a fresh handle to the repository at `path`, on a blocking
    /// thread and without the registry's lock: for long network operations
    /// (fetch, pull, push) and slow reads (the graph, branch stats, stashes),
    /// so status and diffs aren't held up meanwhile.
    /// (libgit2 handles are independent; its own lock files guard writes.)
    pub async fn detached<T: Send + 'static>(
        &self,
        path: &str,
        f: impl FnOnce(&Repository) -> Result<T, CommitmentError> + Send + 'static,
    ) -> Result<T, CommitmentError> {
        let path = path.to_string();
        tokio::task::spawn_blocking(move || {
            let repo =
                Repository::open(&path).map_err(|_| CommitmentError::RepoNotFound(path.clone()))?;
            with_lfs_content(&repo, f)
        })
        .await
        .map_err(|e| CommitmentError::Io(std::io::Error::other(e.to_string())))?
    }

    /// [`Self::detached`] for operations that need `&mut Repository`.
    pub async fn detached_mut<T: Send + 'static>(
        &self,
        path: &str,
        f: impl FnOnce(&mut Repository) -> Result<T, CommitmentError> + Send + 'static,
    ) -> Result<T, CommitmentError> {
        let path = path.to_string();
        tokio::task::spawn_blocking(move || {
            let mut repo =
                Repository::open(&path).map_err(|_| CommitmentError::RepoNotFound(path.clone()))?;
            let before = WorktreeMark::of(&repo);
            let out = f(&mut repo);
            before.restore_lfs_if_moved(&repo);
            out
        })
        .await
        .map_err(|e| CommitmentError::Io(std::io::Error::other(e.to_string())))?
    }

    /// Run `f` with a locked mutable reference to the repository at `path`.
    /// Needed for operations that take `&mut Repository` (stash, rebase).
    pub fn with_repo_mut<T>(
        &self,
        path: &str,
        f: impl FnOnce(&mut Repository) -> Result<T, CommitmentError>,
    ) -> Result<T, CommitmentError> {
        let handle = self.handle(path)?;
        let mut repo = handle
            .lock()
            .map_err(|_| CommitmentError::RepoNotOpen(path.to_string()))?;
        reload_index(&repo);
        let before = WorktreeMark::of(&repo);
        let out = f(&mut repo);
        before.restore_lfs_if_moved(&repo);
        out
    }
}

/// Run `f`, then put real content back into any LFS files it checked out as
/// pointers (see [`WorktreeMark`]).
fn with_lfs_content<T>(
    repo: &Repository,
    f: impl FnOnce(&Repository) -> Result<T, CommitmentError>,
) -> Result<T, CommitmentError> {
    let before = WorktreeMark::of(repo);
    let out = f(repo);
    before.restore_lfs_if_moved(repo);
    out
}

/// Where HEAD pointed and when the index was last written, in a repository
/// that uses Git LFS (`None` elsewhere, so other repositories pay nothing).
/// libgit2 writes LFS files out as their pointers, since it has no smudge
/// filter; anything that writes the working tree (a branch switch, pull,
/// merge, rebase, stash, discard) moves HEAD or rewrites the index, and then
/// `git lfs checkout` swaps the pointers for the files.
struct WorktreeMark(Option<(Option<git2::Oid>, Option<std::time::SystemTime>)>);

impl WorktreeMark {
    fn of(repo: &Repository) -> Self {
        if repo.is_bare() || !lfs::uses_lfs(repo) {
            return Self(None);
        }
        Self(Some(Self::now(repo)))
    }

    fn now(repo: &Repository) -> (Option<git2::Oid>, Option<std::time::SystemTime>) {
        let head = repo.head().ok().and_then(|h| h.target());
        let index = std::fs::metadata(repo.path().join("index"))
            .and_then(|m| m.modified())
            .ok();
        (head, index)
    }

    fn restore_lfs_if_moved(self, repo: &Repository) {
        let Some(before) = self.0 else { return };
        if Self::now(repo) == before {
            return;
        }
        // Best effort: the operation itself succeeded; files whose objects
        // aren't downloaded yet stay pointers until an LFS pull.
        if let Err(e) = lfs::smudge_worktree(repo) {
            eprintln!("git lfs checkout: {e}");
        }
        reload_index(repo);
    }
}

/// libgit2 caches a handle's index in memory and doesn't re-read it when
/// another handle (a `detached` pull, checkout, stash…) or the git CLI rewrites
/// `.git/index`, so status would diff the new HEAD against the old index and
/// show every pulled file as half-staged. Re-read it if it changed on disk
/// (a cheap stat when it hasn't).
fn reload_index(repo: &Repository) {
    if let Ok(mut index) = repo.index() {
        let _ = index.read(false);
    }
}

/// The working-tree file at repo-relative `rel`, refusing anything that could
/// point outside the working tree: an absolute path, `..`, `.` or a drive
/// prefix. Every command that writes or deletes a file by a path it was
/// given goes through this.
pub(crate) fn workdir_file(repo: &Repository, rel: &str) -> Result<PathBuf, CommitmentError> {
    let path = Path::new(rel);
    if rel.is_empty()
        || !path
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
    {
        return Err(CommitmentError::InvalidPath(rel.to_string()));
    }
    let workdir = repo
        .workdir()
        .ok_or_else(|| CommitmentError::InvalidPath("bare repository".into()))?;
    Ok(workdir.join(path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::test_support::init_repo;

    #[test]
    fn open_registers_repo_and_is_idempotent() {
        let (_tmp, path) = init_repo();
        let reg = RepoRegistry::new();
        let key1 = reg.open(&path).unwrap();
        let key2 = reg.open(&path).unwrap();
        assert_eq!(key1, key2);
        assert_eq!(reg.len(), 1);
    }

    #[test]
    fn status_sees_an_index_rewritten_by_another_handle() {
        use crate::git::test_support::commit_file;
        let (_tmp, path) = init_repo();
        let reg = RepoRegistry::new();
        reg.open(&path).unwrap();
        let other = Repository::open(&path).unwrap();
        commit_file(&other, "a.txt", "one\n", "first");
        // Prime the registry's cached index, then move HEAD on in another handle.
        reg.with_repo(&path, crate::git::status::get_status)
            .unwrap();
        commit_file(&other, "b.txt", "two\n", "second");
        let status = reg
            .with_repo(&path, crate::git::status::get_status)
            .unwrap();
        assert!(status.staged.is_empty(), "{:?}", status.staged);
        assert!(status.unstaged.is_empty(), "{:?}", status.unstaged);
    }

    #[test]
    fn open_nonexistent_path_errors() {
        let reg = RepoRegistry::new();
        let err = reg.open("/no/such/path/hopefully").unwrap_err();
        assert!(matches!(err, CommitmentError::InvalidPath(_)));
    }

    #[test]
    fn init_creates_and_registers_a_new_repo() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("fresh");
        let reg = RepoRegistry::new();
        let key = reg.init(path.to_str().unwrap()).unwrap();
        assert!(!key.is_empty());
        assert_eq!(reg.len(), 1);
        // The new repo is a real, non-bare git repo.
        let bare = reg
            .with_repo(path.to_str().unwrap(), |r| Ok(r.is_bare()))
            .unwrap();
        assert!(!bare);
    }

    #[test]
    fn open_non_repo_dir_errors() {
        let tmp = tempfile::tempdir().unwrap();
        let reg = RepoRegistry::new();
        let err = reg.open(tmp.path().to_str().unwrap()).unwrap_err();
        assert!(matches!(err, CommitmentError::RepoNotFound(_)));
    }

    #[test]
    fn open_subdir_of_repo_errors() {
        // A folder *inside* a repo is not a repo root, so strict open rejects it
        // rather than silently resolving to the enclosing repository.
        let (_tmp, path) = init_repo();
        let sub = std::path::Path::new(&path).join("nested");
        std::fs::create_dir_all(&sub).unwrap();
        let reg = RepoRegistry::new();
        let err = reg.open(sub.to_str().unwrap()).unwrap_err();
        assert!(matches!(err, CommitmentError::RepoNotFound(_)));
    }

    #[test]
    fn find_parent_repo_discovers_enclosing_root() {
        let (_tmp, path) = init_repo();
        let sub = std::path::Path::new(&path).join("nested");
        std::fs::create_dir_all(&sub).unwrap();
        let reg = RepoRegistry::new();
        // A subdir resolves to the repo root, which matches the key open() gives.
        let found = reg.find_parent_repo(sub.to_str().unwrap()).unwrap();
        let root_key = reg.open(&path).unwrap();
        assert_eq!(found, Some(root_key));
        // Discovery must not register the repo on its own.
        assert_eq!(
            reg.find_parent_repo(sub.to_str().unwrap())
                .unwrap()
                .is_some(),
            true
        );
    }

    #[test]
    fn find_parent_repo_returns_none_outside_a_repo() {
        let tmp = tempfile::tempdir().unwrap();
        let reg = RepoRegistry::new();
        let found = reg.find_parent_repo(tmp.path().to_str().unwrap()).unwrap();
        assert_eq!(found, None);
    }

    #[test]
    fn close_removes_handle() {
        let (_tmp, path) = init_repo();
        let reg = RepoRegistry::new();
        reg.open(&path).unwrap();
        assert_eq!(reg.len(), 1);
        reg.close(&path);
        assert!(reg.is_empty());
    }

    #[test]
    fn with_repo_reopens_after_close() {
        let (_tmp, path) = init_repo();
        let reg = RepoRegistry::new();
        reg.open(&path).unwrap();
        reg.close(&path);
        // with_repo transparently reopens.
        let is_bare = reg.with_repo(&path, |r| Ok(r.is_bare())).unwrap();
        assert!(!is_bare);
        assert_eq!(reg.len(), 1);
    }
}

/// Shared test helpers for constructing throwaway repositories.
#[cfg(test)]
pub mod test_support {
    use git2::{Repository, Signature};
    use std::fs;
    use std::path::Path;
    use tempfile::TempDir;

    /// Create an empty initialised repo in a fresh temp dir.
    /// Returns the TempDir guard (keep it alive) and its path string.
    pub fn init_repo() -> (TempDir, String) {
        let tmp = tempfile::tempdir().unwrap();
        let repo = Repository::init(tmp.path()).unwrap();
        // Commits need an identity; don't depend on the machine's git config.
        let mut config = repo.config().unwrap();
        config.set_str("user.name", "Tester").unwrap();
        config.set_str("user.email", "tester@example.com").unwrap();
        let path = tmp.path().to_str().unwrap().to_string();
        (tmp, path)
    }

    /// A deterministic signature for test commits.
    pub fn sig() -> Signature<'static> {
        Signature::new(
            "Tester",
            "tester@example.com",
            &git2::Time::new(1_600_000_000, 0),
        )
        .unwrap()
    }

    /// Write a file (creating parent dirs) inside the repo working tree.
    pub fn write_file(root: &Path, rel: &str, contents: &str) {
        let full = root.join(rel);
        if let Some(parent) = full.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(full, contents).unwrap();
    }

    /// Stage `rel` and create a commit, returning the new commit oid string.
    pub fn commit_file(repo: &Repository, rel: &str, contents: &str, message: &str) -> String {
        let root = repo.workdir().unwrap();
        write_file(root, rel, contents);
        let mut index = repo.index().unwrap();
        index.add_path(Path::new(rel)).unwrap();
        index.write().unwrap();
        let tree_id = index.write_tree().unwrap();
        let tree = repo.find_tree(tree_id).unwrap();
        let signature = sig();
        let parents: Vec<git2::Commit> = match repo.head().ok().and_then(|h| h.target()) {
            Some(oid) => vec![repo.find_commit(oid).unwrap()],
            None => vec![],
        };
        let parent_refs: Vec<&git2::Commit> = parents.iter().collect();
        let oid = repo
            .commit(
                Some("HEAD"),
                &signature,
                &signature,
                message,
                &tree,
                &parent_refs,
            )
            .unwrap();
        oid.to_string()
    }
}
