//! A lazy newest-first commit walk.
//!
//! A libgit2 revwalk with any sorting (TIME, TOPOLOGICAL) reads every
//! reachable commit before yielding the first, so `.take(500)` still costs the
//! whole history. This walk keeps a heap of the frontier by committer time and
//! only reads a commit's parents as it yields it — git log's default date
//! order — so taking N commits costs about N commit reads.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashSet};

use git2::{Oid, Repository};

pub struct DateWalk<'r> {
    repo: &'r Repository,
    /// Newest first; at equal times, the one found first (so a tip comes
    /// before the parent it shares with another tip made the same second).
    heap: BinaryHeap<(i64, Reverse<u64>, Oid)>,
    seen: HashSet<Oid>,
    first_parent: bool,
    found: u64,
}

impl<'r> DateWalk<'r> {
    /// Walk from `tips` (duplicates and unknown oids are skipped), following
    /// only first parents when `first_parent`.
    pub fn new(
        repo: &'r Repository,
        tips: impl IntoIterator<Item = Oid>,
        first_parent: bool,
    ) -> Self {
        let mut walk = Self {
            repo,
            heap: BinaryHeap::new(),
            seen: HashSet::new(),
            first_parent,
            found: 0,
        };
        for oid in tips {
            walk.push(oid);
        }
        walk
    }

    /// From HEAD (if born) plus `tips`.
    pub fn from_head(
        repo: &'r Repository,
        tips: impl IntoIterator<Item = Oid>,
        first_parent: bool,
    ) -> Self {
        let head = repo.head().ok().and_then(|h| h.target());
        Self::new(repo, head.into_iter().chain(tips), first_parent)
    }

    fn push(&mut self, oid: Oid) {
        if !self.seen.insert(oid) {
            return;
        }
        if let Ok(commit) = self.repo.find_commit(oid) {
            self.found += 1;
            self.heap
                .push((commit.time().seconds(), Reverse(self.found), oid));
        }
    }
}

impl Iterator for DateWalk<'_> {
    type Item = Oid;

    fn next(&mut self) -> Option<Oid> {
        let (_, _, oid) = self.heap.pop()?;
        if let Ok(commit) = self.repo.find_commit(oid) {
            let parents: Vec<Oid> = if self.first_parent {
                commit.parent_ids().take(1).collect()
            } else {
                commit.parent_ids().collect()
            };
            for p in parents {
                self.push(p);
            }
        }
        Some(oid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::test_support::init_repo;

    #[test]
    fn yields_newest_first_and_follows_parents_lazily() {
        let (_dir, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let sig = |t| git2::Signature::new("A", "a@x", &git2::Time::new(t, 0)).unwrap();
        let tree = {
            let mut idx = repo.index().unwrap();
            repo.find_tree(idx.write_tree().unwrap()).unwrap()
        };
        let c1 = repo
            .commit(None, &sig(100), &sig(100), "1", &tree, &[])
            .unwrap();
        let p1 = repo.find_commit(c1).unwrap();
        let c2 = repo
            .commit(None, &sig(200), &sig(200), "2", &tree, &[&p1])
            .unwrap();
        let p2 = repo.find_commit(c2).unwrap();
        let c3 = repo
            .commit(None, &sig(300), &sig(300), "3", &tree, &[&p2])
            .unwrap();
        let side = repo
            .commit(None, &sig(250), &sig(250), "side", &tree, &[&p1])
            .unwrap();

        let all: Vec<Oid> = DateWalk::new(&repo, [c3, side], false).collect();
        assert_eq!(all, vec![c3, side, c2, c1]);
        let two: Vec<Oid> = DateWalk::new(&repo, [c3, c3], false).take(2).collect();
        assert_eq!(two, vec![c3, c2]);
    }
}
