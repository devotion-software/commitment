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

/// Classify one changed path inside the repository at `root`. `ignored` says
/// whether a working-tree path is ignored: matched by the repo's .gitignore
/// rules and not tracked (a tracked file stays in the status, ignored or not).
fn classify(root: &Path, path: &Path, mut ignored: impl FnMut(&Path) -> bool) -> Change {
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
}

impl WatcherManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Begin watching `path`'s working tree (idempotent). Emits
    /// [`REPO_CHANGED_EVENT`] with the canonical path on each debounced batch.
    pub fn watch(&self, app: &AppHandle, path: &str) -> Result<(), CommitmentError> {
        let canonical = std::fs::canonicalize(path)
            .map_err(|_| CommitmentError::InvalidPath(path.to_string()))?;

        let mut guard = self
            .watchers
            .lock()
            .map_err(|_| CommitmentError::Db("watcher lock poisoned".into()))?;
        if guard.contains_key(&canonical) {
            return Ok(());
        }

        let app_handle = app.clone();
        let emit_path = canonical.to_string_lossy().into_owned();
        let root = canonical.clone();
        // Its own handle, for the ignore rules (kept for the watcher's life).
        let repo = git2::Repository::open(&canonical).ok();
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
                match classify(&root, &e.path, &mut ignored) {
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

        guard.insert(canonical, debouncer);
        Ok(())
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
            for key in keys {
                guard.remove(&key);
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
        let c = |p: &str| classify(root, Path::new(p), never);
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
        assert_eq!(c("/elsewhere/x"), Change::None);
        // The root itself (a rescan of everything beneath it).
        assert_eq!(c("/r"), Change::Files);
        let ignore_target = |p: &Path| p.starts_with("target");
        assert_eq!(
            classify(root, Path::new("/r/target/debug/x"), ignore_target),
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
    fn unwatch_missing_is_noop() {
        let mgr = WatcherManager::new();
        mgr.unwatch("/definitely/not/watched");
        assert_eq!(mgr.len(), 0);
    }
}
