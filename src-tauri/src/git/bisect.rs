//! Guided bisect.
//!
//! libgit2 has no bisect primitive, so this maintains bisect state per repo and
//! drives the search: candidates are the commits reachable from `bad` but not
//! from any `good`, and the next commit to test is the midpoint of that set in
//! topological order (exact for linear history, a good heuristic for DAGs).

use std::collections::HashSet;

use dashmap::DashMap;
use git2::{Oid, Repository, Sort};

use super::dto::BisectState;
use crate::error::CommitmentError;

/// Where HEAD pointed before the bisect started, so we can restore it.
#[derive(Clone)]
enum OriginalHead {
    Branch(String),
    Detached(Oid),
}

/// In-progress bisect state for one repository.
struct BisectSession {
    good: HashSet<Oid>,
    bad: Oid,
    skipped: HashSet<Oid>,
    original: OriginalHead,
    current: Option<Oid>,
    first_bad: Option<Oid>,
    /// Skipped commits that could be the first bad one instead.
    possibly_first_bad: Vec<Oid>,
}

/// Manages bisect sessions across open repos (keyed by canonical path).
#[derive(Default)]
pub struct BisectManager {
    sessions: DashMap<String, BisectSession>,
}

impl BisectManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Begin a bisect between `good` and `bad`, checking out the first midpoint.
    pub fn start(
        &self,
        repo: &Repository,
        key: &str,
        good: &str,
        bad: &str,
    ) -> Result<BisectState, CommitmentError> {
        let good_oid = repo.revparse_single(good)?.peel_to_commit()?.id();
        let bad_oid = repo.revparse_single(bad)?.peel_to_commit()?.id();

        let original = match repo.head() {
            Ok(h) if h.is_branch() => OriginalHead::Branch(
                h.name()
                    .ok_or_else(|| CommitmentError::InvalidPath("HEAD has no name".into()))?
                    .to_string(),
            ),
            Ok(h) => OriginalHead::Detached(h.target().ok_or(CommitmentError::DetachedHead)?),
            Err(e) => return Err(e.into()),
        };

        let mut session = BisectSession {
            good: HashSet::from([good_oid]),
            bad: bad_oid,
            skipped: HashSet::new(),
            original,
            current: None,
            first_bad: None,
            possibly_first_bad: Vec::new(),
        };
        let state = self.advance(repo, &mut session)?;
        self.sessions.insert(key.to_string(), session);
        Ok(state)
    }

    /// Mark the currently-checked-out commit as good/bad/skip and advance.
    pub fn mark(
        &self,
        repo: &Repository,
        key: &str,
        status: &str,
    ) -> Result<BisectState, CommitmentError> {
        let mut session = self
            .sessions
            .get_mut(key)
            .ok_or_else(|| CommitmentError::InvalidPath("no bisect in progress".into()))?;
        let current = session
            .current
            .ok_or_else(|| CommitmentError::InvalidPath("no commit under test".into()))?;
        match status {
            "good" => {
                session.good.insert(current);
            }
            "bad" => {
                session.bad = current;
            }
            "skip" => {
                session.skipped.insert(current);
            }
            other => {
                return Err(CommitmentError::InvalidPath(format!(
                    "invalid bisect mark: {other}"
                )))
            }
        }
        self.advance(repo, &mut session)
    }

    /// Restore the original HEAD and clear the session.
    pub fn reset(&self, repo: &Repository, key: &str) -> Result<(), CommitmentError> {
        if let Some((_, session)) = self.sessions.remove(key) {
            restore_head(repo, &session.original)?;
        }
        Ok(())
    }

    /// Current snapshot (or a not-in-progress default).
    pub fn state(&self, key: &str) -> BisectState {
        match self.sessions.get(key) {
            Some(s) => BisectState {
                in_progress: s.first_bad.is_none(),
                current: s.current.map(|o| o.to_string()),
                remaining: 0,
                first_bad: s.first_bad.map(|o| o.to_string()),
                possibly_first_bad: hex(&s.possibly_first_bad),
            },
            None => BisectState {
                in_progress: false,
                current: None,
                remaining: 0,
                first_bad: None,
                possibly_first_bad: Vec::new(),
            },
        }
    }

    /// Recompute candidates and either check out the next midpoint or conclude.
    fn advance(
        &self,
        repo: &Repository,
        session: &mut BisectSession,
    ) -> Result<BisectState, CommitmentError> {
        let mut testable = candidates(repo, &session.good, session.bad, &session.skipped)?;
        testable.retain(|o| *o != session.bad);

        if testable.is_empty() {
            // The current `bad` is the first bad commit, unless it's one of the
            // skipped commits still between it and the good ones. Restore the
            // original HEAD.
            let possibly: Vec<Oid> = candidates(repo, &session.good, session.bad, &HashSet::new())?
                .into_iter()
                .filter(|o| session.skipped.contains(o))
                .collect();
            session.first_bad = Some(session.bad);
            session.possibly_first_bad = possibly;
            session.current = None;
            restore_head(repo, &session.original)?;
            return Ok(BisectState {
                in_progress: false,
                current: None,
                remaining: 0,
                first_bad: Some(session.bad.to_string()),
                possibly_first_bad: hex(&session.possibly_first_bad),
            });
        }

        let mid = testable[testable.len() / 2];
        checkout_commit(repo, mid)?;
        session.current = Some(mid);
        Ok(BisectState {
            in_progress: true,
            current: Some(mid.to_string()),
            remaining: testable.len(),
            first_bad: None,
            possibly_first_bad: Vec::new(),
        })
    }
}

fn hex(oids: &[Oid]) -> Vec<String> {
    oids.iter().map(Oid::to_string).collect()
}

/// Commits reachable from `bad` but not from any `good`, minus `skipped`.
fn candidates(
    repo: &Repository,
    good: &HashSet<Oid>,
    bad: Oid,
    skipped: &HashSet<Oid>,
) -> Result<Vec<Oid>, CommitmentError> {
    let mut walk = repo.revwalk()?;
    walk.set_sorting(Sort::TOPOLOGICAL | Sort::TIME)?;
    walk.push(bad)?;
    for g in good {
        let _ = walk.hide(*g);
    }
    let mut out = Vec::new();
    for oid in walk {
        let oid = oid?;
        if !skipped.contains(&oid) {
            out.push(oid);
        }
    }
    Ok(out)
}

fn checkout_commit(repo: &Repository, oid: Oid) -> Result<(), CommitmentError> {
    let commit = repo.find_commit(oid)?;
    repo.checkout_tree(
        commit.as_object(),
        Some(git2::build::CheckoutBuilder::default().force()),
    )?;
    repo.set_head_detached(oid)?;
    Ok(())
}

fn restore_head(repo: &Repository, original: &OriginalHead) -> Result<(), CommitmentError> {
    match original {
        OriginalHead::Branch(name) => repo.set_head(name)?,
        OriginalHead::Detached(oid) => repo.set_head_detached(*oid)?,
    }
    repo.checkout_head(Some(git2::build::CheckoutBuilder::default().force()))?;
    Ok(())
}

/// Test-only inspector: currently-checked-out bisect commit.
#[cfg(test)]
impl BisectManager {
    fn current_oid(&self, key: &str) -> Option<String> {
        self.sessions
            .get(key)
            .and_then(|s| s.current.map(|o| o.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::test_support::{commit_file, init_repo};
    use std::collections::HashMap;

    #[test]
    fn bisect_finds_the_first_bad_commit() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();

        // Linear history c0..c6; the "bug" is introduced at c4.
        let mut oids = Vec::new();
        for i in 0..7 {
            let content = if i >= 4 { "buggy\n" } else { "ok\n" };
            oids.push(commit_file(&repo, "f.txt", content, &format!("c{i}")));
        }
        let index: HashMap<String, usize> = oids
            .iter()
            .cloned()
            .enumerate()
            .map(|(i, o)| (o, i))
            .collect();

        let mgr = BisectManager::new();
        let key = "repo";
        let mut state = mgr.start(&repo, key, &oids[0], &oids[6]).unwrap();

        // Drive the search: a commit is "bad" iff its index >= 4.
        let mut guard = 0;
        while state.in_progress {
            let current = mgr.current_oid(key).unwrap();
            let idx = index[&current];
            let verdict = if idx >= 4 { "bad" } else { "good" };
            state = mgr.mark(&repo, key, verdict).unwrap();
            guard += 1;
            assert!(guard < 20, "bisect did not converge");
        }

        assert_eq!(state.first_bad.as_deref(), Some(oids[4].as_str()));
        assert!(state.possibly_first_bad.is_empty());
    }

    #[test]
    fn reset_restores_original_branch() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let good = commit_file(&repo, "f.txt", "a\n", "c0");
        let bad = commit_file(&repo, "f.txt", "b\n", "c1");
        commit_file(&repo, "f.txt", "c\n", "c2");
        let bad = commit_file(&repo, "f.txt", "d\n", &format!("c3 {bad}"));

        let original_head = repo.head().unwrap().target().unwrap();

        let mgr = BisectManager::new();
        mgr.start(&repo, "repo", &good, &bad).unwrap();
        // Now detached at some midpoint.
        assert!(repo.head_detached().unwrap());

        mgr.reset(&repo, "repo").unwrap();
        assert!(!repo.head_detached().unwrap());
        assert_eq!(repo.head().unwrap().target().unwrap(), original_head);
    }

    /// Linear history c0..c{n-1} on one file, returning the commit ids.
    fn linear(repo: &Repository, n: usize) -> Vec<String> {
        (0..n)
            .map(|i| commit_file(repo, "f.txt", &format!("v{i}\n"), &format!("c{i}")))
            .collect()
    }

    fn file_text(repo: &Repository) -> String {
        std::fs::read_to_string(repo.workdir().unwrap().join("f.txt")).unwrap()
    }

    #[test]
    fn start_checks_out_the_midpoint_and_reports_candidates() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let oids = linear(&repo, 5);

        let mgr = BisectManager::new();
        let state = mgr.start(&repo, "k", &oids[0], &oids[4]).unwrap();
        // Candidates other than bad: c1, c2, c3 (newest first) → midpoint c2.
        assert!(state.in_progress);
        assert_eq!(state.remaining, 3);
        assert_eq!(state.current.as_deref(), Some(oids[2].as_str()));
        assert_eq!(state.first_bad, None);
        assert!(repo.head_detached().unwrap());
        assert_eq!(repo.head().unwrap().target().unwrap().to_string(), oids[2]);
        assert_eq!(file_text(&repo), "v2\n");
    }

    #[test]
    fn adjacent_good_and_bad_concludes_immediately_without_moving_head() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let oids = linear(&repo, 3);
        let branch_ref = repo.head().unwrap().name().unwrap().to_string();

        let mgr = BisectManager::new();
        let state = mgr.start(&repo, "k", &oids[1], &oids[2]).unwrap();
        assert!(!state.in_progress);
        assert_eq!(state.current, None);
        assert_eq!(state.first_bad.as_deref(), Some(oids[2].as_str()));
        // Back on the branch it started from.
        assert!(!repo.head_detached().unwrap());
        assert_eq!(repo.head().unwrap().name().unwrap(), branch_ref);
        // The finished session is still reported until reset.
        let snapshot = mgr.state("k");
        assert!(!snapshot.in_progress);
        assert_eq!(snapshot.first_bad.as_deref(), Some(oids[2].as_str()));
    }

    #[test]
    fn start_accepts_revspecs_and_rejects_unknown_ones() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let oids = linear(&repo, 4);

        let mgr = BisectManager::new();
        assert!(mgr.start(&repo, "k", "no-such-rev", "HEAD").is_err());
        assert!(mgr.start(&repo, "k", &oids[0], "nope").is_err());
        // A failed start leaves no session and HEAD on its branch.
        assert!(!mgr.state("k").in_progress);
        assert!(!repo.head_detached().unwrap());

        let state = mgr.start(&repo, "k", "HEAD~3", "HEAD").unwrap();
        assert!(state.in_progress);
        assert_eq!(state.remaining, 2);
    }

    #[test]
    fn mark_without_a_session_or_with_a_bad_verdict_is_an_error() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let oids = linear(&repo, 5);
        let mgr = BisectManager::new();

        let err = mgr.mark(&repo, "k", "good").unwrap_err();
        assert!(err.to_string().contains("no bisect in progress"));

        mgr.start(&repo, "k", &oids[0], &oids[4]).unwrap();
        let before = mgr.current_oid("k");
        let err = mgr.mark(&repo, "k", "maybe").unwrap_err();
        assert!(err.to_string().contains("invalid bisect mark: maybe"));
        // The bad verdict didn't change anything.
        assert_eq!(mgr.current_oid("k"), before);
        assert!(mgr.state("k").in_progress);
    }

    #[test]
    fn mark_after_the_search_concluded_is_an_error() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let oids = linear(&repo, 2);
        let mgr = BisectManager::new();
        mgr.start(&repo, "k", &oids[0], &oids[1]).unwrap();

        let err = mgr.mark(&repo, "k", "bad").unwrap_err();
        assert!(err.to_string().contains("no commit under test"));
    }

    #[test]
    fn skipping_moves_to_another_candidate_and_still_finds_the_culprit() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let oids = linear(&repo, 7);
        let mgr = BisectManager::new();

        // c0 good, c6 bad; the bug arrives at c2. The first midpoint (c3)
        // is skipped.
        let first = mgr.start(&repo, "k", &oids[0], &oids[6]).unwrap();
        let skipped = first.current.clone().unwrap();
        let next = mgr.mark(&repo, "k", "skip").unwrap();
        assert!(next.in_progress);
        assert_ne!(next.current.as_deref(), Some(skipped.as_str()));
        assert_eq!(next.remaining, first.remaining - 1);

        let mut state = next;
        for _ in 0..20 {
            if !state.in_progress {
                break;
            }
            let cur = state.current.clone().unwrap();
            assert_ne!(cur, skipped, "a skipped commit is never offered again");
            let idx = oids.iter().position(|o| *o == cur).unwrap();
            state = mgr
                .mark(&repo, "k", if idx >= 2 { "bad" } else { "good" })
                .unwrap();
        }
        assert_eq!(state.first_bad.as_deref(), Some(oids[2].as_str()));
    }

    /// Documents current behaviour: when the culprit itself is skipped, the
    /// search reports the next bad commit after it as the first bad one
    /// (git would say "the first bad commit could be any of" both).
    #[test]
    fn skipping_the_culprit_says_it_could_be_the_first_bad_one() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let oids = linear(&repo, 7);
        let mgr = BisectManager::new();

        // The bug arrives at c3, which is the first midpoint; skip it.
        let first = mgr.start(&repo, "k", &oids[0], &oids[6]).unwrap();
        assert_eq!(first.current.as_deref(), Some(oids[3].as_str()));
        let mut state = mgr.mark(&repo, "k", "skip").unwrap();
        for _ in 0..20 {
            if !state.in_progress {
                break;
            }
            let cur = state.current.clone().unwrap();
            let idx = oids.iter().position(|o| *o == cur).unwrap();
            state = mgr
                .mark(&repo, "k", if idx >= 3 { "bad" } else { "good" })
                .unwrap();
        }
        assert_eq!(state.first_bad.as_deref(), Some(oids[4].as_str()));
        assert_eq!(state.possibly_first_bad, vec![oids[3].clone()]);
        assert_eq!(mgr.state("k").possibly_first_bad, vec![oids[3].clone()]);
    }

    #[test]
    fn each_session_is_kept_separately_by_key() {
        let (_t1, p1) = init_repo();
        let (_t2, p2) = init_repo();
        let r1 = Repository::open(&p1).unwrap();
        let r2 = Repository::open(&p2).unwrap();
        let a = linear(&r1, 5);
        let b = linear(&r2, 3);

        let mgr = BisectManager::new();
        mgr.start(&r1, "one", &a[0], &a[4]).unwrap();
        mgr.start(&r2, "two", &b[0], &b[2]).unwrap();
        assert_eq!(mgr.current_oid("one").as_deref(), Some(a[2].as_str()));
        assert_eq!(mgr.current_oid("two").as_deref(), Some(b[1].as_str()));

        mgr.reset(&r1, "one").unwrap();
        assert!(!mgr.state("one").in_progress);
        assert!(mgr.state("two").in_progress);
        assert!(!r1.head_detached().unwrap());
        assert!(r2.head_detached().unwrap());
    }

    #[test]
    fn reset_without_a_session_is_a_no_op() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        linear(&repo, 2);
        let head = repo.head().unwrap().target().unwrap();
        let mgr = BisectManager::new();
        mgr.reset(&repo, "k").unwrap();
        assert_eq!(repo.head().unwrap().target().unwrap(), head);
        let s = mgr.state("k");
        assert!(!s.in_progress && s.current.is_none() && s.first_bad.is_none());
    }

    #[test]
    fn reset_returns_to_a_detached_start_and_restores_files() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let oids = linear(&repo, 6);
        // Start from a detached HEAD at c5.
        let start = git2::Oid::from_str(&oids[5]).unwrap();
        repo.set_head_detached(start).unwrap();

        let mgr = BisectManager::new();
        mgr.start(&repo, "k", &oids[0], &oids[5]).unwrap();
        assert_ne!(file_text(&repo), "v5\n");

        mgr.reset(&repo, "k").unwrap();
        assert!(repo.head_detached().unwrap());
        assert_eq!(repo.head().unwrap().target().unwrap(), start);
        assert_eq!(file_text(&repo), "v5\n");
    }
}
