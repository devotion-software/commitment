//! Background monitoring & native notifications.
//!
//! A background task polls the forge (CI/PR activity) and fetches the current
//! branch for each repository that has notifications on, compares against the
//! previous snapshot, and dispatches native OS notifications for meaningful
//! changes — only the kinds the user has turned on. The change detection is
//! pure and unit-tested; the polling loop and OS dispatch are wiring.

pub mod poller;

use std::collections::HashMap;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

/// What a notification is about, so each kind can be turned off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum NoticeKind {
    /// A pipeline failed on your branch or one of your pull requests.
    CiFailed,
    /// …and passed again after failing.
    CiPassed,
    /// The current branch's remote copy has commits you don't have.
    NewCommits,
    /// New comments on your pull requests.
    Comments,
    /// Someone opened a pull request.
    NewPr,
    /// A pull request was merged or closed.
    PrClosed,
}

/// Which kinds of notification are on. Saved as JSON; a kind missing from
/// what's saved takes its default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct NotifyKinds {
    pub ci_failed: bool,
    pub ci_passed: bool,
    pub new_commits: bool,
    pub comments: bool,
    pub new_pr: bool,
    pub pr_closed: bool,
}

impl Default for NotifyKinds {
    fn default() -> Self {
        Self {
            ci_failed: true,
            ci_passed: false,
            new_commits: true,
            comments: true,
            new_pr: false,
            pr_closed: false,
        }
    }
}

impl NotifyKinds {
    pub fn allows(&self, kind: NoticeKind) -> bool {
        match kind {
            NoticeKind::CiFailed => self.ci_failed,
            NoticeKind::CiPassed => self.ci_passed,
            NoticeKind::NewCommits => self.new_commits,
            NoticeKind::Comments => self.comments,
            NoticeKind::NewPr => self.new_pr,
            NoticeKind::PrClosed => self.pr_closed,
        }
    }

    /// Whether anything needs the forge (everything but new commits does).
    pub fn wants_forge(&self) -> bool {
        self.ci_failed || self.ci_passed || self.comments || self.new_pr || self.pr_closed
    }
}

/// State of a single PR that we track between polls.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrState {
    pub title: String,
    /// "open" | "draft" | ...
    pub state: String,
    /// Aggregate CI state: "success" | "failure" | "pending" | "none".
    pub ci_state: String,
    pub comment_count: usize,
    /// Yours: you opened it, or it's the branch you have checked out. Pipeline
    /// and comment notices are only for these.
    pub mine: bool,
}

/// Snapshot of a repo's open PRs, keyed by PR number.
pub type RepoSnapshot = HashMap<u64, PrState>;

/// The checked-out branch, tracked between polls.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BranchState {
    pub branch: String,
    /// Its pipeline's state, when no pull request covers the branch (a pull
    /// request's own notices cover it otherwise). "none" when there isn't one.
    pub ci_state: Option<String>,
    /// The remote branch's tip after the last fetch.
    pub upstream_tip: Option<String>,
    /// The remote branch's name ("origin/main").
    pub upstream: Option<String>,
    /// Commits on the remote branch that the local one doesn't have.
    pub behind: usize,
    /// The newest of those: its summary and author.
    pub newest: Option<(String, String)>,
}

/// A notification to surface to the user.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Notice {
    pub kind: NoticeKind,
    pub title: String,
    pub body: String,
}

fn notice(kind: NoticeKind, title: String, body: String) -> Notice {
    Notice { kind, title, body }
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
    let mut numbers: Vec<&u64> = new.keys().collect();
    numbers.sort();
    for number in numbers {
        let cur = &new[number];
        match old.get(number) {
            None => notices.push(notice(
                NoticeKind::NewPr,
                format!("{repo}: new pull request #{number}"),
                cur.title.clone(),
            )),
            Some(prev) => {
                if cur.mine && prev.ci_state != cur.ci_state {
                    if cur.ci_state == "failure" {
                        notices.push(notice(
                            NoticeKind::CiFailed,
                            format!("{repo}: pipeline failed on #{number}"),
                            cur.title.clone(),
                        ));
                    } else if cur.ci_state == "success" && prev.ci_state == "failure" {
                        notices.push(notice(
                            NoticeKind::CiPassed,
                            format!("{repo}: pipeline passed on #{number}"),
                            cur.title.clone(),
                        ));
                    }
                }
                if cur.mine && cur.comment_count > prev.comment_count {
                    let n = cur.comment_count - prev.comment_count;
                    notices.push(notice(
                        NoticeKind::Comments,
                        format!("{repo}: {n} new comment{} on #{number}", plural(n)),
                        cur.title.clone(),
                    ));
                }
            }
        }
    }

    // PRs that disappeared (merged/closed).
    let mut gone: Vec<(&u64, &PrState)> =
        old.iter().filter(|(n, _)| !new.contains_key(n)).collect();
    gone.sort_by_key(|(n, _)| **n);
    for (number, prev) in gone {
        notices.push(notice(
            NoticeKind::PrClosed,
            format!("{repo}: pull request #{number} closed"),
            prev.title.clone(),
        ));
    }

    notices
}

/// Notices for the checked-out branch: its pipeline failing (or passing again)
/// and new commits arriving on its remote copy. Silent on the first look, and
/// after switching branches.
pub fn detect_branch_changes(
    repo: &str,
    old: Option<&BranchState>,
    new: &BranchState,
) -> Vec<Notice> {
    let Some(old) = old.filter(|o| o.branch == new.branch) else {
        return Vec::new();
    };
    let mut notices = Vec::new();
    let branch = &new.branch;

    if let (Some(prev), Some(cur)) = (&old.ci_state, &new.ci_state) {
        if prev != cur {
            if cur == "failure" {
                notices.push(notice(
                    NoticeKind::CiFailed,
                    format!("{repo}: pipeline failed on {branch}"),
                    "The latest pipeline on your branch failed.".into(),
                ));
            } else if cur == "success" && prev == "failure" {
                notices.push(notice(
                    NoticeKind::CiPassed,
                    format!("{repo}: pipeline passed on {branch}"),
                    "The pipeline on your branch is green again.".into(),
                ));
            }
        }
    }

    // New commits: the remote tip moved and there's something to pull.
    if new.behind > 0 && new.upstream_tip.is_some() && new.upstream_tip != old.upstream_tip {
        let n = new.behind;
        let from = new.upstream.as_deref().unwrap_or("the remote");
        let body = match &new.newest {
            Some((summary, author)) if n == 1 => format!("{author}: {summary}"),
            Some((summary, author)) => format!("Newest, by {author}: {summary}"),
            None => format!("Pull to bring {branch} up to date with {from}."),
        };
        notices.push(notice(
            NoticeKind::NewCommits,
            format!("{repo}: {n} new commit{} to pull on {branch}", plural(n)),
            body,
        ));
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
    branches: Mutex<HashMap<String, BranchState>>,
}

impl NotificationManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Compare `snapshot` against the one stored for the repository at `path`
    /// and record it, returning the notices for any changes. Snapshots are
    /// keyed by the full path, so two repositories with the same folder name
    /// don't overwrite each other; `name` is only what the notices show.
    pub fn observe(&self, path: &str, name: &str, snapshot: RepoSnapshot) -> Vec<Notice> {
        let Ok(mut guard) = self.snapshots.lock() else {
            return Vec::new();
        };
        let notices = detect_changes(name, guard.get(path), &snapshot);
        guard.insert(path.to_string(), snapshot);
        notices
    }

    /// The snapshot last recorded for the repository at `path`.
    pub fn snapshot(&self, path: &str) -> Option<RepoSnapshot> {
        self.snapshots.lock().ok()?.get(path).cloned()
    }

    /// The branch state last recorded for the repository at `path`.
    pub fn branch_state(&self, path: &str) -> Option<BranchState> {
        self.branches.lock().ok()?.get(path).cloned()
    }

    /// The same for the checked-out branch.
    pub fn observe_branch(&self, path: &str, name: &str, state: BranchState) -> Vec<Notice> {
        let Ok(mut guard) = self.branches.lock() else {
            return Vec::new();
        };
        let notices = detect_branch_changes(name, guard.get(path), &state);
        guard.insert(path.to_string(), state);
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
            mine: true,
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
        assert!(notices[0].title.contains("pipeline failed on #1"));
    }

    #[test]
    fn detects_ci_recovery() {
        let old = snap(&[(1, pr("A", "failure", 0))]);
        let new = snap(&[(1, pr("A", "success", 0))]);
        let notices = detect_changes("repo", Some(&old), &new);
        assert!(notices
            .iter()
            .any(|n| n.title.contains("pipeline passed on #1")));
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
            .observe("/r/repo", "repo", snap(&[(1, pr("A", "pending", 0))]))
            .is_empty());
        // Second observe with a failure: one notice.
        let notices = mgr.observe("/r/repo", "repo", snap(&[(1, pr("A", "failure", 0))]));
        assert_eq!(notices.len(), 1);
    }

    #[test]
    fn repositories_with_the_same_folder_name_keep_their_own_snapshots() {
        let mgr = NotificationManager::new();
        let work = snap(&[(1, pr("A", "failure", 0))]);
        let home = snap(&[(7, pr("B", "success", 2))]);
        assert!(mgr.observe("/work/app", "app", work.clone()).is_empty());
        assert!(mgr.observe("/home/app", "app", home.clone()).is_empty());
        // Polling each again, unchanged, says nothing.
        assert!(mgr.observe("/work/app", "app", work).is_empty());
        assert!(mgr.observe("/home/app", "app", home).is_empty());
    }

    #[test]
    fn only_your_pull_requests_report_pipelines_and_comments() {
        let mut theirs = pr("A", "pending", 0);
        theirs.mine = false;
        let mut failed = pr("A", "failure", 3);
        failed.mine = false;
        let old = snap(&[(1, theirs)]);
        let new = snap(&[(1, failed)]);
        assert!(detect_changes("repo", Some(&old), &new).is_empty());
    }

    #[test]
    fn notices_carry_their_kind_so_they_can_be_turned_off() {
        let old = snap(&[(1, pr("A", "pending", 0))]);
        let new = snap(&[(1, pr("A", "failure", 0)), (2, pr("B", "none", 0))]);
        let kinds: Vec<NoticeKind> = detect_changes("repo", Some(&old), &new)
            .into_iter()
            .map(|n| n.kind)
            .collect();
        assert_eq!(kinds, vec![NoticeKind::CiFailed, NoticeKind::NewPr]);
        let defaults = NotifyKinds::default();
        assert!(defaults.allows(NoticeKind::CiFailed));
        assert!(!defaults.allows(NoticeKind::NewPr));
    }

    #[test]
    fn saved_kinds_fill_in_missing_ones_with_defaults() {
        let k: NotifyKinds = serde_json::from_str(r#"{"newCommits":false}"#).unwrap();
        assert!(!k.new_commits);
        assert!(k.ci_failed);
    }

    fn branch(ci: Option<&str>, tip: Option<&str>, behind: usize) -> BranchState {
        BranchState {
            branch: "feature".into(),
            ci_state: ci.map(str::to_string),
            upstream_tip: tip.map(str::to_string),
            upstream: Some("origin/feature".into()),
            behind,
            newest: Some(("Fix the build".into(), "Sam".into())),
        }
    }

    #[test]
    fn new_commits_on_the_remote_branch_are_reported_once() {
        let first = branch(None, Some("a"), 0);
        assert!(detect_branch_changes("repo", None, &first).is_empty());
        let arrived = branch(None, Some("b"), 2);
        let notices = detect_branch_changes("repo", Some(&first), &arrived);
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0].kind, NoticeKind::NewCommits);
        assert!(notices[0]
            .title
            .contains("2 new commits to pull on feature"));
        assert!(notices[0].body.contains("Sam"));
        // Same tip next time: nothing more.
        assert!(detect_branch_changes("repo", Some(&arrived), &arrived.clone()).is_empty());
    }

    #[test]
    fn a_failing_branch_pipeline_is_reported() {
        let old = branch(Some("pending"), Some("a"), 0);
        let new = branch(Some("failure"), Some("a"), 0);
        let notices = detect_branch_changes("repo", Some(&old), &new);
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0].kind, NoticeKind::CiFailed);
        assert!(notices[0].title.contains("pipeline failed on feature"));
    }

    #[test]
    fn switching_branches_is_silent() {
        let mut old = branch(Some("pending"), Some("a"), 0);
        old.branch = "main".into();
        let new = branch(Some("failure"), Some("b"), 3);
        assert!(detect_branch_changes("repo", Some(&old), &new).is_empty());
    }
}
