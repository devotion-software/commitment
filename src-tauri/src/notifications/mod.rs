//! Background monitoring & native notifications.
//!
//! A background task polls the forge (CI/PR activity) for repos the user has
//! opted into, compares against the previous snapshot, and dispatches native OS
//! notifications for meaningful changes. The change-detection is pure and
//! unit-tested; the polling loop and OS dispatch are wiring.

pub mod poller;

use std::collections::HashMap;
use std::sync::Mutex;

use serde::Serialize;

/// State of a single PR that we track between polls.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrState {
    pub title: String,
    /// "open" | "draft" | ...
    pub state: String,
    /// Aggregate CI state: "success" | "failure" | "pending" | "none".
    pub ci_state: String,
    pub comment_count: usize,
}

/// Snapshot of a repo's open PRs, keyed by PR number.
pub type RepoSnapshot = HashMap<u64, PrState>;

/// A notification to surface to the user.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Notice {
    pub title: String,
    pub body: String,
}

/// Compare the previous and current snapshot of a repo, producing notices for
/// meaningful changes. Returns nothing on the first observation (`old = None`)
/// to avoid a burst of notifications at startup.
pub fn detect_changes(repo: &str, old: Option<&RepoSnapshot>, new: &RepoSnapshot) -> Vec<Notice> {
    let Some(old) = old else {
        return Vec::new();
    };
    let mut notices = Vec::new();

    // New PRs and changes to existing ones.
    for (number, cur) in new {
        match old.get(number) {
            None => notices.push(Notice {
                title: format!("{repo}: new pull request #{number}"),
                body: cur.title.clone(),
            }),
            Some(prev) => {
                if prev.ci_state != cur.ci_state {
                    if cur.ci_state == "failure" {
                        notices.push(Notice {
                            title: format!("{repo}: CI failed on #{number}"),
                            body: cur.title.clone(),
                        });
                    } else if cur.ci_state == "success" && prev.ci_state != "none" {
                        notices.push(Notice {
                            title: format!("{repo}: CI passed on #{number}"),
                            body: cur.title.clone(),
                        });
                    }
                }
                if cur.comment_count > prev.comment_count {
                    let n = cur.comment_count - prev.comment_count;
                    notices.push(Notice {
                        title: format!("{repo}: {n} new comment{} on #{number}", plural(n)),
                        body: cur.title.clone(),
                    });
                }
            }
        }
    }

    // PRs that disappeared (merged/closed).
    for (number, prev) in old {
        if !new.contains_key(number) {
            notices.push(Notice {
                title: format!("{repo}: pull request #{number} closed"),
                body: prev.title.clone(),
            });
        }
    }

    notices
}

fn plural(n: usize) -> &'static str {
    if n == 1 {
        ""
    } else {
        "s"
    }
}

/// Holds the last snapshot per repo so background polls can detect changes.
#[derive(Default)]
pub struct NotificationManager {
    snapshots: Mutex<HashMap<String, RepoSnapshot>>,
}

impl NotificationManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Swap in a new snapshot for `repo`, returning the previous one.
    pub fn update(&self, repo: &str, snapshot: RepoSnapshot) -> Option<RepoSnapshot> {
        let mut guard = self.snapshots.lock().ok()?;
        guard.insert(repo.to_string(), snapshot)
    }

    /// Compare `snapshot` against the stored one and record it, returning the
    /// notices for any changes.
    pub fn observe(&self, repo: &str, snapshot: RepoSnapshot) -> Vec<Notice> {
        let previous = {
            let guard = match self.snapshots.lock() {
                Ok(g) => g,
                Err(_) => return Vec::new(),
            };
            guard.get(repo).cloned()
        };
        let notices = detect_changes(repo, previous.as_ref(), &snapshot);
        self.update(repo, snapshot);
        notices
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pr(title: &str, ci: &str, comments: usize) -> PrState {
        PrState {
            title: title.into(),
            state: "open".into(),
            ci_state: ci.into(),
            comment_count: comments,
        }
    }

    fn snap(entries: &[(u64, PrState)]) -> RepoSnapshot {
        entries.iter().cloned().collect()
    }

    #[test]
    fn first_observation_is_silent() {
        let new = snap(&[(1, pr("A", "success", 0))]);
        assert!(detect_changes("repo", None, &new).is_empty());
    }

    #[test]
    fn detects_new_pr() {
        let old = snap(&[]);
        let new = snap(&[(5, pr("Add feature", "pending", 0))]);
        let notices = detect_changes("repo", Some(&old), &new);
        assert_eq!(notices.len(), 1);
        assert!(notices[0].title.contains("new pull request #5"));
    }

    #[test]
    fn detects_ci_failure() {
        let old = snap(&[(1, pr("A", "pending", 0))]);
        let new = snap(&[(1, pr("A", "failure", 0))]);
        let notices = detect_changes("repo", Some(&old), &new);
        assert_eq!(notices.len(), 1);
        assert!(notices[0].title.contains("CI failed on #1"));
    }

    #[test]
    fn detects_ci_recovery() {
        let old = snap(&[(1, pr("A", "failure", 0))]);
        let new = snap(&[(1, pr("A", "success", 0))]);
        let notices = detect_changes("repo", Some(&old), &new);
        assert!(notices.iter().any(|n| n.title.contains("CI passed on #1")));
    }

    #[test]
    fn no_notice_for_first_ci_success() {
        // none → success should not fire (initial green state).
        let old = snap(&[(1, pr("A", "none", 0))]);
        let new = snap(&[(1, pr("A", "success", 0))]);
        assert!(detect_changes("repo", Some(&old), &new).is_empty());
    }

    #[test]
    fn detects_new_comments() {
        let old = snap(&[(1, pr("A", "success", 2))]);
        let new = snap(&[(1, pr("A", "success", 5))]);
        let notices = detect_changes("repo", Some(&old), &new);
        assert_eq!(notices.len(), 1);
        assert!(notices[0].title.contains("3 new comments on #1"));
    }

    #[test]
    fn single_comment_is_singular() {
        let old = snap(&[(1, pr("A", "success", 0))]);
        let new = snap(&[(1, pr("A", "success", 1))]);
        let notices = detect_changes("repo", Some(&old), &new);
        assert!(notices[0].title.contains("1 new comment on #1"));
        assert!(!notices[0].title.contains("comments"));
    }

    #[test]
    fn detects_closed_pr() {
        let old = snap(&[(1, pr("A", "success", 0))]);
        let new = snap(&[]);
        let notices = detect_changes("repo", Some(&old), &new);
        assert_eq!(notices.len(), 1);
        assert!(notices[0].title.contains("#1 closed"));
    }

    #[test]
    fn no_change_no_notices() {
        let old = snap(&[(1, pr("A", "success", 3))]);
        let new = snap(&[(1, pr("A", "success", 3))]);
        assert!(detect_changes("repo", Some(&old), &new).is_empty());
    }

    #[test]
    fn manager_observe_records_and_compares() {
        let mgr = NotificationManager::new();
        // First observe: silent, records.
        assert!(mgr
            .observe("repo", snap(&[(1, pr("A", "pending", 0))]))
            .is_empty());
        // Second observe with a failure: one notice.
        let notices = mgr.observe("repo", snap(&[(1, pr("A", "failure", 0))]));
        assert_eq!(notices.len(), 1);
    }
}
