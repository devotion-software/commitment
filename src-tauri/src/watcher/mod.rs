//! Native filesystem watching per open repository.
//!
//! One debounced `notify` watcher per repo working tree. Each debounced batch
//! is filtered — ignored files and git's own bookkeeping (objects, logs, lock
//! files) don't count — and what's left is emitted as a `repo-changed` event
//! saying whether refs changed or only the working tree / index, so the tab
//! refreshes just what could have changed, without polling (plan §3).

use notify::RecommendedWatcher;
use notify::RecursiveMode;
use notify_debouncer_mini::{new_debouncer, Debouncer};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter};

use crate::error::CommitmentError;

/// Event name emitted when a watched repo's working tree changes.
pub const REPO_CHANGED_EVENT: &str = "repo-changed";

const DEBOUNCE: Duration = Duration::from_millis(300);

/// The `repo-changed` payload.
#[derive(Clone, serde::Serialize)]
pub struct RepoChanged {
    /// The repository's canonical path.
    pub path: String,
    /// Refs, HEAD, config or an operation's state changed (a commit, branch
    /// switch, fetch, stash, merge…), not just files: the whole tab refreshes.
    pub refs: bool,
}

/// What a changed path means for the app.
#[derive(Debug, PartialEq, Eq)]
enum Change {
    /// Not worth a refresh: ignored files, git objects, logs, lock files.
    None,
    /// A working-tree file or the index: status and the open diff.
    Files,
    /// Refs, HEAD, config, stash or an in-progress operation.
    Refs,
}

/// Where a repository keeps its git files, when that's outside its working
/// tree: a linked worktree (`.git` is a file pointing into the main repo's
/// `.git/worktrees/<name>`, with branches in the main repo's `.git`), or a
/// submodule opened on its own (`.git/modules/<name>` of its parent).
#[derive(Clone, Debug, Default)]
struct GitDirs {
    /// This checkout's own git folder (HEAD, index, its operation state).
    git_dir: Option<PathBuf>,
    /// The folder shared with the main repo (branches, packed-refs, stash,
    /// config), when it's a different one; watched, and holds `git_dir`.
    common_dir: Option<PathBuf>,
}

impl GitDirs {
    /// The git folders of the repo at `root` that lie outside it.
    fn of(repo: &git2::Repository, root: &Path) -> Self {
        let outside = |p: &Path| {
            let p = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
            (!p.starts_with(root)).then_some(p)
        };
        let git_dir = outside(repo.path());
        // A linked worktree's git folder names the shared one in `commondir`
        // (relative to itself); otherwise they're the same folder.
        let common = std::fs::read_to_string(repo.path().join("commondir"))
            .ok()
            .map(|c| repo.path().join(c.trim()));
        let common_dir = common
            .and_then(|c| outside(&c))
            .filter(|c| Some(c) != git_dir.as_ref());
        Self {
            git_dir,
            common_dir,
        }
    }

    /// The folders to watch beside the working tree.
    fn watched(&self) -> Option<&Path> {
        self.common_dir.as_deref().or(self.git_dir.as_deref())
    }
}

/// Classify a changed path inside a git folder, given its parts below it.
fn classify_git<'a>(mut parts: impl Iterator<Item = std::borrow::Cow<'a, str>>) -> Change {
    let Some(second) = parts.next() else {
        return Change::None;
    };
    let rest: Vec<_> = parts.collect();
    let name = rest.last().map(|s| s.as_ref()).unwrap_or(second.as_ref());
    if name.ends_with(".lock") {
        return Change::None;
    }
    match second.as_ref() {
        "index" => Change::Files,
        "objects" | "COMMIT_EDITMSG" | "hooks" | "info" | "description" | "gc.log" => Change::None,
        // A linked worktree's own files: it watches itself, and staging or
        // committing there changes nothing in this checkout (a new branch
        // shows in `refs`).
        "worktrees" => Change::None,
        // A submodule's git folder: only a moved HEAD or its staging can
        // change how the submodule shows in this repo's status.
        "modules" => match name {
            "HEAD" | "index" => Change::Files,
            _ => Change::None,
        },
        // Reflogs, except the stash's (the stash list lives there).
        "logs" => {
            if rest.first().map(|s| s.as_ref()) == Some("refs")
                && rest.get(1).map(|s| s.as_ref()) == Some("stash")
            {
                Change::Refs
            } else {
                Change::None
            }
        }
        _ => Change::Refs,
    }
}

/// Classify one changed path of the repository at `root` (its working tree,
/// or a git folder of it outside the tree: see [`GitDirs`]). `ignored` says
/// whether a working-tree path is ignored: matched by the repo's .gitignore
/// rules and not tracked (a tracked file stays in the status, ignored or not).
fn classify(
    root: &Path,
    dirs: &GitDirs,
    path: &Path,
    mut ignored: impl FnMut(&Path) -> bool,
) -> Change {
    let parts_of = |rel: &'_ Path| {
        rel.components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
    };
    if let Some(rel) = dirs
        .git_dir
        .as_deref()
        .and_then(|g| path.strip_prefix(g).ok())
    {
        return classify_git(parts_of(rel).into_iter().map(std::borrow::Cow::Owned));
    }
    if let Some(rel) = dirs
        .common_dir
        .as_deref()
        .and_then(|c| path.strip_prefix(c).ok())
    {
        // Shared with the main repo and its other worktrees: only branches,
        // tags, the stash and config concern this checkout.
        let parts = parts_of(rel);
        return match parts.first().map(String::as_str) {
            Some("refs" | "packed-refs" | "config") => {
                classify_git(parts.into_iter().map(std::borrow::Cow::Owned))
            }
            Some("logs") if parts.get(1).map(String::as_str) == Some("refs") => {
                classify_git(parts.into_iter().map(std::borrow::Cow::Owned))
            }
            _ => Change::None,
        };
    }
    let Ok(rel) = path.strip_prefix(root) else {
        return Change::None;
    };
    let mut parts = rel.components().map(|c| c.as_os_str().to_string_lossy());
    let Some(first) = parts.next() else {
        // The root folder itself: something in it was added or removed, or
        // the system lost track of what changed beneath it (an FSEvents
        // "rescan this folder"). Re-read the status either way.
        return Change::Files;
    };
    if first != ".git" {
        return if ignored(rel) {
            Change::None
        } else {
            Change::Files
        };
    }
    classify_git(parts)
}

/// Whether the file `rel` is in the index (a lookup, cheap even for the
/// thousands of paths a build writes into an ignored folder). A folder's own
/// event doesn't count: its tracked files report their changes themselves.
/// Without an index, say yes, so a change is never missed for want of one.
fn is_tracked(index: Option<&git2::Index>, rel: &Path) -> bool {
    let Some(index) = index else { return true };
    let rel = rel.to_string_lossy().replace('\\', "/");
    index.get_path(Path::new(&rel), 0).is_some()
}

/// Manages one debounced watcher per repository, keyed by canonical path.
#[derive(Default)]
pub struct WatcherManager {
    watchers: Mutex<HashMap<PathBuf, Debouncer<RecommendedWatcher>>>,
    /// Repos that couldn't be watched (or only partly), and why: the app
    /// falls back to checking them itself.
    failed: Mutex<HashMap<PathBuf, String>>,
}

impl WatcherManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Begin watching `path`'s working tree (idempotent). Emits
    /// [`REPO_CHANGED_EVENT`] with the canonical path on each debounced batch.
    /// A failure is remembered for [`Self::failure`].
    pub fn watch(&self, app: &AppHandle, path: &str) -> Result<(), CommitmentError> {
        let canonical = std::fs::canonicalize(path)
            .map_err(|_| CommitmentError::InvalidPath(path.to_string()))?;
        let result = self.try_watch(app, &canonical);
        if let Ok(mut failed) = self.failed.lock() {
            match &result {
                Ok(true) => {
                    failed.remove(&canonical);
                }
                Ok(false) => {}
                Err(e) => {
                    failed.insert(canonical.clone(), e.to_string());
                }
            }
        }
        result.map(|_| ())
    }

    /// Why `path` isn't (fully) watched, or None when it is (or isn't open).
    pub fn failure(&self, path: &str) -> Option<String> {
        let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| PathBuf::from(path));
        self.failed.lock().ok()?.get(&canonical).cloned()
    }

    /// Watch `canonical`; Ok(false) when it already was.
    fn try_watch(&self, app: &AppHandle, canonical: &Path) -> Result<bool, CommitmentError> {
        let canonical = canonical.to_path_buf();

        let mut guard = self
            .watchers
            .lock()
            .map_err(|_| CommitmentError::Db("watcher lock poisoned".into()))?;
        if guard.contains_key(&canonical) {
            return Ok(false);
        }

        let app_handle = app.clone();
        let emit_path = canonical.to_string_lossy().into_owned();
        let root = canonical.clone();
        // Its own handle, for the ignore rules (kept for the watcher's life).
        let repo = git2::Repository::open(&canonical).ok();
        let dirs = repo
            .as_ref()
            .map(|r| GitDirs::of(r, &canonical))
            .unwrap_or_default();
        let extra = dirs.watched().map(Path::to_path_buf);
        let mut debouncer = new_debouncer(DEBOUNCE, move |res| {
            let events: Vec<notify_debouncer_mini::DebouncedEvent> = match res {
                Ok(events) => events,
                // The watcher dropped or lost events (a queue overflow, a
                // rescan): what changed is unknown, so refresh everything.
                Err(_) => {
                    let _ = app_handle.emit(
                        REPO_CHANGED_EVENT,
                        RepoChanged {
                            path: emit_path.clone(),
                            refs: true,
                        },
                    );
                    return;
                }
            };
            // The index, read at most once per batch, and only if an ignored
            // path turns up (to tell tracked files from untracked ones).
            let mut index: Option<Option<git2::Index>> = None;
            let mut ignored = |rel: &Path| {
                let Some(r) = repo.as_ref() else { return false };
                if !r.is_path_ignored(rel).unwrap_or(false) {
                    return false;
                }
                let index = index.get_or_insert_with(|| {
                    r.index().ok().map(|mut i| {
                        let _ = i.read(false);
                        i
                    })
                });
                !is_tracked(index.as_ref(), rel)
            };
            let mut files = false;
            let mut refs = false;
            for e in &events {
                match classify(&root, &dirs, &e.path, &mut ignored) {
                    Change::Refs => {
                        refs = true;
                        break;
                    }
                    Change::Files => files = true,
                    Change::None => {}
                }
            }
            if files || refs {
                let payload = RepoChanged {
                    path: emit_path.clone(),
                    refs,
                };
                let _ = app_handle.emit(REPO_CHANGED_EVENT, payload);
            }
        })
        .map_err(|e| CommitmentError::Io(std::io::Error::other(e.to_string())))?;

        debouncer
            .watcher()
            .watch(&canonical, RecursiveMode::Recursive)
            .map_err(|e| CommitmentError::Io(std::io::Error::other(e.to_string())))?;
        // A worktree's (or a lone submodule's) git files live elsewhere:
        // staging, committing or switching branch from a terminal only
        // shows there.
        // If that fails, the working tree is still watched; the failure is
        // reported all the same, so the app checks the rest itself.
        let extra_failed = extra.and_then(|extra| {
            debouncer
                .watcher()
                .watch(&extra, RecursiveMode::Recursive)
                .err()
        });

        guard.insert(canonical, debouncer);
        match extra_failed {
            Some(e) => Err(CommitmentError::Io(std::io::Error::other(e.to_string()))),
            None => Ok(true),
        }
    }

    /// Stop watching `path` (idempotent). Dropping the debouncer stops its thread.
    pub fn unwatch(&self, path: &str) {
        let keys: Vec<PathBuf> = {
            let mut out = Vec::new();
            if let Ok(canon) = std::fs::canonicalize(path) {
                out.push(canon);
            }
            out.push(PathBuf::from(path));
            out
        };
        if let Ok(mut guard) = self.watchers.lock() {
            for key in &keys {
                guard.remove(key);
            }
        }
        if let Ok(mut failed) = self.failed.lock() {
            for key in &keys {
                failed.remove(key);
            }
        }
    }

    /// Number of active watchers (tests/diagnostics).
    #[allow(dead_code)]
    pub fn len(&self) -> usize {
        self.watchers.lock().map(|g| g.len()).unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_changed_paths() {
        let root = Path::new("/r");
        let never = |_: &Path| false;
        let none = GitDirs::default();
        let c = |p: &str| classify(root, &none, Path::new(p), never);
        assert_eq!(c("/r/src/main.rs"), Change::Files);
        assert_eq!(c("/r/.git/index"), Change::Files);
        assert_eq!(c("/r/.git/index.lock"), Change::None);
        assert_eq!(c("/r/.git/objects/ab/cdef"), Change::None);
        assert_eq!(c("/r/.git/logs/HEAD"), Change::None);
        assert_eq!(c("/r/.git/logs/refs/stash"), Change::Refs);
        assert_eq!(c("/r/.git/HEAD"), Change::Refs);
        assert_eq!(c("/r/.git/refs/heads/main"), Change::Refs);
        assert_eq!(c("/r/.git/refs/heads/main.lock"), Change::None);
        assert_eq!(c("/r/.git/packed-refs"), Change::Refs);
        assert_eq!(c("/r/.git/MERGE_HEAD"), Change::Refs);
        // Linked worktrees and submodules don't refresh the main checkout's refs.
        assert_eq!(c("/r/.git/worktrees/wt/index"), Change::None);
        assert_eq!(c("/r/.git/worktrees/wt/HEAD"), Change::None);
        assert_eq!(c("/r/.git/worktrees/wt/rebase-merge/done"), Change::None);
        assert_eq!(c("/r/.git/modules/sub/HEAD"), Change::Files);
        assert_eq!(c("/r/.git/modules/sub/index"), Change::Files);
        assert_eq!(c("/r/.git/modules/sub/refs/heads/main"), Change::None);
        assert_eq!(c("/r/.git/modules/sub/FETCH_HEAD"), Change::None);
        assert_eq!(c("/r/.git/modules/a/modules/b/HEAD"), Change::Files);
        assert_eq!(c("/elsewhere/x"), Change::None);
        // The root itself (a rescan of everything beneath it).
        assert_eq!(c("/r"), Change::Files);
        let ignore_target = |p: &Path| p.starts_with("target");
        assert_eq!(
            classify(root, &none, Path::new("/r/target/debug/x"), ignore_target),
            Change::None
        );
    }

    #[test]
    fn tracked_files_count_even_when_gitignore_matches_them() {
        let dir = tempfile::tempdir().unwrap();
        let repo = git2::Repository::init(dir.path()).unwrap();
        std::fs::write(dir.path().join(".gitignore"), "*.log\nbuild/\n").unwrap();
        std::fs::create_dir(dir.path().join("build")).unwrap();
        std::fs::write(dir.path().join("kept.log"), "x").unwrap();
        std::fs::write(dir.path().join("build/out.txt"), "x").unwrap();
        std::fs::write(dir.path().join("other.log"), "x").unwrap();
        let mut index = repo.index().unwrap();
        // Force-added despite .gitignore.
        index.add_path(Path::new("kept.log")).unwrap();
        index.add_path(Path::new("build/out.txt")).unwrap();
        index.write().unwrap();

        let ignored = |rel: &str| {
            let rel = Path::new(rel);
            repo.is_path_ignored(rel).unwrap() && !is_tracked(Some(&index), rel)
        };
        assert!(!ignored("kept.log"));
        assert!(!ignored("build/out.txt"));
        assert!(ignored("other.log"));
        assert!(ignored("build/new.txt"));
    }

    #[test]
    fn classifies_a_worktrees_git_files_outside_it() {
        let root = Path::new("/wt");
        let dirs = GitDirs {
            git_dir: Some(PathBuf::from("/main/.git/worktrees/wt")),
            common_dir: Some(PathBuf::from("/main/.git")),
        };
        let c = |p: &str| classify(root, &dirs, Path::new(p), |_: &Path| false);
        assert_eq!(c("/wt/src/a.rs"), Change::Files);
        assert_eq!(c("/main/.git/worktrees/wt/index"), Change::Files);
        assert_eq!(c("/main/.git/worktrees/wt/HEAD"), Change::Refs);
        assert_eq!(c("/main/.git/worktrees/wt/index.lock"), Change::None);
        assert_eq!(c("/main/.git/refs/heads/feature"), Change::Refs);
        assert_eq!(c("/main/.git/packed-refs"), Change::Refs);
        assert_eq!(c("/main/.git/logs/refs/stash"), Change::Refs);
        // The main checkout's and other worktrees' own files don't concern it.
        assert_eq!(c("/main/.git/index"), Change::None);
        assert_eq!(c("/main/.git/HEAD"), Change::None);
        assert_eq!(c("/main/.git/worktrees/other/index"), Change::None);
        assert_eq!(c("/main/.git/objects/ab/cd"), Change::None);
    }

    #[test]
    fn finds_a_linked_worktrees_git_dirs() {
        let dir = tempfile::tempdir().unwrap();
        let main = dir.path().join("main");
        let repo = git2::Repository::init(&main).unwrap();
        let sig = git2::Signature::now("t", "t@example.com").unwrap();
        let tree = repo
            .find_tree(repo.index().unwrap().write_tree().unwrap())
            .unwrap();
        repo.commit(Some("HEAD"), &sig, &sig, "init", &tree, &[])
            .unwrap();
        let wt_path = dir.path().join("wt");
        repo.worktree("wt", &wt_path, None).unwrap();
        let wt_root = std::fs::canonicalize(&wt_path).unwrap();
        let wt = git2::Repository::open(&wt_root).unwrap();
        let dirs = GitDirs::of(&wt, &wt_root);
        let main_git = std::fs::canonicalize(main.join(".git")).unwrap();
        assert_eq!(dirs.common_dir.as_deref(), Some(main_git.as_path()));
        assert!(dirs
            .git_dir
            .unwrap()
            .starts_with(main_git.join("worktrees")));
        // A plain repo keeps its git files inside: nothing extra to watch.
        let main_root = std::fs::canonicalize(&main).unwrap();
        let plain = GitDirs::of(&repo, &main_root);
        assert!(plain.watched().is_none());
    }

    #[test]
    fn unwatch_missing_is_noop() {
        let mgr = WatcherManager::new();
        mgr.unwatch("/definitely/not/watched");
        assert_eq!(mgr.len(), 0);
    }
    #[test]
    fn git_bookkeeping_doesnt_count_but_state_does() {
        let root = Path::new("/r");
        let none = GitDirs::default();
        let c = |p: &str| classify(root, &none, Path::new(p), |_: &Path| false);
        // The .git folder itself: nothing to say what changed in it.
        assert_eq!(c("/r/.git"), Change::None);
        for p in [
            "/r/.git/COMMIT_EDITMSG",
            "/r/.git/hooks/pre-commit",
            "/r/.git/info/exclude",
            "/r/.git/description",
            "/r/.git/gc.log",
            "/r/.git/logs/refs/heads/main",
            "/r/.git/logs/refs/remotes/origin/main",
            "/r/.git/config.lock",
            "/r/.git/HEAD.lock",
            "/r/.git/rebase-merge/done.lock",
        ] {
            assert_eq!(c(p), Change::None, "{p}");
        }
        for p in [
            "/r/.git/config",
            "/r/.git/FETCH_HEAD",
            "/r/.git/ORIG_HEAD",
            "/r/.git/refs/stash",
            "/r/.git/refs/tags/v1",
            "/r/.git/refs/remotes/origin/main",
            "/r/.git/rebase-merge/done",
            "/r/.git/CHERRY_PICK_HEAD",
            "/r/.git/BISECT_LOG",
        ] {
            assert_eq!(c(p), Change::Refs, "{p}");
        }
        // A working-tree file whose name merely looks like git's.
        assert_eq!(c("/r/src/.git-keep"), Change::Files);
        assert_eq!(c("/r/docs/index"), Change::Files);
        assert_eq!(c("/r/build.lock"), Change::Files);
    }

    #[test]
    fn the_ignore_check_sees_paths_relative_to_the_root_and_only_for_the_tree() {
        let root = Path::new("/r");
        let none = GitDirs::default();
        let mut asked = Vec::new();
        let mut ignored = |rel: &Path| {
            asked.push(rel.to_path_buf());
            rel.starts_with("node_modules")
        };
        assert_eq!(
            classify(
                root,
                &none,
                Path::new("/r/node_modules/x/y.js"),
                &mut ignored
            ),
            Change::None
        );
        assert_eq!(
            classify(root, &none, Path::new("/r/src/a.rs"), &mut ignored),
            Change::Files
        );
        // Git's own files, the root and paths elsewhere never ask.
        classify(root, &none, Path::new("/r/.git/HEAD"), &mut ignored);
        classify(root, &none, Path::new("/r"), &mut ignored);
        classify(root, &none, Path::new("/other/a"), &mut ignored);
        assert_eq!(
            asked,
            vec![
                PathBuf::from("node_modules/x/y.js"),
                PathBuf::from("src/a.rs")
            ]
        );
    }

    #[test]
    fn only_branches_tags_stash_and_config_of_a_shared_git_folder_count() {
        let root = Path::new("/wt");
        let dirs = GitDirs {
            git_dir: Some(PathBuf::from("/main/.git/worktrees/wt")),
            common_dir: Some(PathBuf::from("/main/.git")),
        };
        let c = |p: &str| classify(root, &dirs, Path::new(p), |_: &Path| true);
        assert_eq!(c("/main/.git/config"), Change::Refs);
        assert_eq!(c("/main/.git/refs/tags/v1"), Change::Refs);
        assert_eq!(c("/main/.git/refs/stash"), Change::Refs);
        assert_eq!(c("/main/.git/refs/heads/main.lock"), Change::None);
        assert_eq!(c("/main/.git/config.lock"), Change::None);
        assert_eq!(c("/main/.git/logs/HEAD"), Change::None);
        assert_eq!(c("/main/.git/logs/refs/heads/main"), Change::None);
        assert_eq!(c("/main/.git/FETCH_HEAD"), Change::None);
        assert_eq!(c("/main/.git/MERGE_HEAD"), Change::None);
        assert_eq!(c("/main/.git"), Change::None);
        assert_eq!(c("/main/src/a.rs"), Change::None);
        // Its own git folder isn't subject to the ignore rules.
        assert_eq!(c("/main/.git/worktrees/wt/index"), Change::Files);
        assert_eq!(c("/main/.git/worktrees/wt/rebase-merge/done"), Change::Refs);
        assert_eq!(c("/main/.git/worktrees/wt"), Change::None);
        // The working tree still goes through them.
        assert_eq!(c("/wt/src/a.rs"), Change::None);
    }

    #[test]
    fn classifies_a_lone_submodules_git_folder() {
        let root = Path::new("/parent/sub");
        let dirs = GitDirs {
            git_dir: Some(PathBuf::from("/parent/.git/modules/sub")),
            common_dir: None,
        };
        assert_eq!(dirs.watched(), Some(Path::new("/parent/.git/modules/sub")));
        let c = |p: &str| classify(root, &dirs, Path::new(p), |_: &Path| false);
        assert_eq!(c("/parent/.git/modules/sub/index"), Change::Files);
        assert_eq!(c("/parent/.git/modules/sub/HEAD"), Change::Refs);
        assert_eq!(c("/parent/.git/modules/sub/objects/ab/cd"), Change::None);
        assert_eq!(c("/parent/.git/modules/sub/logs/refs/stash"), Change::Refs);
        assert_eq!(c("/parent/.git/index"), Change::None);
        assert_eq!(c("/parent/sub/file.txt"), Change::Files);
    }

    #[test]
    fn a_worktree_watches_the_shared_folder() {
        let dirs = GitDirs {
            git_dir: Some(PathBuf::from("/main/.git/worktrees/wt")),
            common_dir: Some(PathBuf::from("/main/.git")),
        };
        assert_eq!(dirs.watched(), Some(Path::new("/main/.git")));
        assert_eq!(GitDirs::default().watched(), None);
    }

    #[test]
    fn finds_a_separate_git_dir() {
        let dir = tempfile::tempdir().unwrap();
        let git_dir = dir.path().join("store.git");
        let work = dir.path().join("work");
        std::fs::create_dir(&work).unwrap();
        let mut opts = git2::RepositoryInitOptions::new();
        opts.workdir_path(&work).no_dotgit_dir(true);
        git2::Repository::init_opts(&git_dir, &opts).unwrap();

        let root = std::fs::canonicalize(&work).unwrap();
        let repo = git2::Repository::open(&root).unwrap();
        let dirs = GitDirs::of(&repo, &root);
        let canon_git = std::fs::canonicalize(&git_dir).unwrap();
        assert_eq!(dirs.git_dir.as_deref(), Some(canon_git.as_path()));
        // No `commondir`: nothing shared beyond it.
        assert_eq!(dirs.common_dir, None);
        assert_eq!(dirs.watched(), Some(canon_git.as_path()));
        // And its files classify as git files, not working-tree ones.
        assert_eq!(
            classify(&root, &dirs, &canon_git.join("HEAD"), |_: &Path| false),
            Change::Refs
        );
    }

    #[test]
    fn a_linked_worktree_watches_the_main_git_folder() {
        let dir = tempfile::tempdir().unwrap();
        let main = dir.path().join("main");
        let repo = git2::Repository::init(&main).unwrap();
        crate::git::test_support::commit_file(&repo, "a.txt", "a\n", "init");
        let wt_path = dir.path().join("wt");
        repo.worktree("wt", &wt_path, None).unwrap();
        let wt_root = std::fs::canonicalize(&wt_path).unwrap();
        let wt = git2::Repository::open(&wt_root).unwrap();
        let dirs = GitDirs::of(&wt, &wt_root);
        let main_git = std::fs::canonicalize(main.join(".git")).unwrap();
        assert_eq!(dirs.watched(), Some(main_git.as_path()));
        // A branch made from the main checkout reaches the worktree...
        assert_eq!(
            classify(
                &wt_root,
                &dirs,
                &main_git.join("refs/heads/topic"),
                |_: &Path| false
            ),
            Change::Refs
        );
        // ...its own staging does too, the main checkout's doesn't.
        let own = dirs.git_dir.clone().unwrap();
        assert_eq!(
            classify(&wt_root, &dirs, &own.join("index"), |_: &Path| false),
            Change::Files
        );
        assert_eq!(
            classify(&wt_root, &dirs, &main_git.join("index"), |_: &Path| false),
            Change::None
        );
    }

    #[test]
    fn is_tracked_without_an_index_says_yes_and_ignores_folders() {
        assert!(is_tracked(None, Path::new("anything")));
        let dir = tempfile::tempdir().unwrap();
        let repo = git2::Repository::init(dir.path()).unwrap();
        crate::git::test_support::commit_file(&repo, "sub/dir/f.txt", "x\n", "c");
        let index = repo.index().unwrap();
        assert!(is_tracked(Some(&index), Path::new("sub/dir/f.txt")));
        // Windows-style separators are normalised.
        assert!(is_tracked(Some(&index), Path::new("sub\\dir\\f.txt")));
        // A folder isn't an index entry.
        assert!(!is_tracked(Some(&index), Path::new("sub/dir")));
        assert!(!is_tracked(Some(&index), Path::new("sub/dir/g.txt")));
    }

    #[test]
    fn failures_are_found_by_any_spelling_of_the_path_and_cleared_by_unwatch() {
        let dir = tempfile::tempdir().unwrap();
        let canonical = std::fs::canonicalize(dir.path()).unwrap();
        // A spelling with a `.` in it, so it differs from the canonical one.
        let spelled = dir.path().join(".").to_string_lossy().into_owned();
        let mgr = WatcherManager::new();
        assert_eq!(mgr.failure(&spelled), None);
        mgr.failed
            .lock()
            .unwrap()
            .insert(canonical.clone(), "too many files".into());
        assert_eq!(mgr.failure(&spelled).as_deref(), Some("too many files"));
        assert_eq!(
            mgr.failure(canonical.to_str().unwrap()).as_deref(),
            Some("too many files")
        );
        mgr.unwatch(&spelled);
        assert_eq!(mgr.failure(&spelled), None);
    }

    #[test]
    fn a_vanished_folder_is_still_unwatched_by_its_recorded_path() {
        let mgr = WatcherManager::new();
        let gone = PathBuf::from("/definitely/not/here");
        mgr.failed
            .lock()
            .unwrap()
            .insert(gone.clone(), "deleted".into());
        // Can't be canonicalised, so it's looked up as given.
        assert_eq!(
            mgr.failure("/definitely/not/here").as_deref(),
            Some("deleted")
        );
        mgr.unwatch("/definitely/not/here");
        assert!(mgr.failed.lock().unwrap().is_empty());
    }
}
