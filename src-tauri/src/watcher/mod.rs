//! Native filesystem watching per open repository.
//!
//! One debounced `notify` watcher per repo working tree. Debounced change
//! batches are emitted to the frontend as a `repo-changed` event carrying the
//! repo's canonical path, so the matching tab refreshes its status without
//! polling (plan §3).

use notify::RecommendedWatcher;
use notify::RecursiveMode;
use notify_debouncer_mini::{new_debouncer, Debouncer};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter};

use crate::error::CommitmentError;

/// Event name emitted when a watched repo's working tree changes.
pub const REPO_CHANGED_EVENT: &str = "repo-changed";

const DEBOUNCE: Duration = Duration::from_millis(300);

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
        let mut debouncer = new_debouncer(DEBOUNCE, move |res| {
            if let Ok(events) = res {
                let events: Vec<_> = events;
                if !events.is_empty() {
                    let _ = app_handle.emit(REPO_CHANGED_EVENT, emit_path.clone());
                }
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
    fn unwatch_missing_is_noop() {
        let mgr = WatcherManager::new();
        mgr.unwatch("/definitely/not/watched");
        assert_eq!(mgr.len(), 0);
    }
}
