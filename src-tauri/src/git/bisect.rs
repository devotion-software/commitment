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
            },
            None => BisectState {
                in_progress: false,
                current: None,
                remaining: 0,
                first_bad: None,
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
            // The current `bad` is the first bad commit. Restore the original HEAD.
            session.first_bad = Some(session.bad);
            session.current = None;
            restore_head(repo, &session.original)?;
            return Ok(BisectState {
                in_progress: false,
                current: None,
                remaining: 0,
                first_bad: Some(session.bad.to_string()),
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
        })
    }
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
}
