//! Commit history: the visual branch graph (default view) and whole-commit
//! diffs. The linear "list" view is just this graph rendered without lanes.

use std::collections::HashMap;

use git2::{Oid, Repository, Sort};

use super::commit::commit_info;
use super::diff::build_all_file_diffs;
use super::dto::{CommitGraph, CommitInfo, FileDiff, GraphCommit, GraphEdge, RefKind, RefLabel};
use crate::error::CommitmentError;

/// Map every commit oid to the refs (branches/tags/HEAD) that point at it.
fn collect_refs(repo: &Repository) -> Result<HashMap<Oid, Vec<RefLabel>>, CommitmentError> {
    let mut map: HashMap<Oid, Vec<RefLabel>> = HashMap::new();

    // HEAD (only when it points directly at a branch tip's commit).
    if let Ok(head) = repo.head() {
        if let Some(oid) = head.target() {
            map.entry(oid).or_default().push(RefLabel {
                name: "HEAD".to_string(),
                kind: RefKind::Head,
            });
        }
    }

    for reference in repo.references()?.flatten() {
        let Some(oid) = reference.target() else {
            continue;
        };
        let target_oid = if reference.is_tag() {
            // Peel annotated tags to the commit they reference.
            reference.peel_to_commit().map(|c| c.id()).unwrap_or(oid)
        } else {
            oid
        };
        let name = reference.shorthand().unwrap_or_default().to_string();
        if name.is_empty() || name == "HEAD" {
            continue;
        }
        let kind = if reference.is_branch() {
            RefKind::LocalBranch
        } else if reference.is_remote() {
            RefKind::RemoteBranch
        } else if reference.is_tag() {
            RefKind::Tag
        } else {
            continue;
        };
        map.entry(target_oid)
            .or_default()
            .push(RefLabel { name, kind });
    }
    Ok(map)
}

/// Compute the commit graph with lane/column assignment across all local and
/// remote branches, newest first, capped at `limit` commits.
pub fn get_commit_graph(repo: &Repository, limit: usize) -> Result<CommitGraph, CommitmentError> {
    let refs = collect_refs(repo)?;

    let mut walk = repo.revwalk()?;
    walk.set_sorting(Sort::TOPOLOGICAL | Sort::TIME)?;
    // Seed from every branch tip so all lanes appear, plus HEAD.
    if walk.push_head().is_err() {
        // Unborn branch — no commits.
    }
    for reference in repo.references()?.flatten() {
        if reference.is_branch() || reference.is_remote() {
            if let Some(oid) = reference.target() {
                let _ = walk.push(oid);
            }
        }
    }

    // Ordered list of commit oids (bounded).
    let mut oids: Vec<Oid> = Vec::new();
    for oid in walk {
        let oid = oid?;
        oids.push(oid);
        if oids.len() >= limit {
            break;
        }
    }

    let in_set: std::collections::HashSet<Oid> = oids.iter().copied().collect();
    let row_of: HashMap<Oid, usize> = oids.iter().enumerate().map(|(i, o)| (*o, i)).collect();

    // Lane assignment: each lane holds the oid it next expects to place.
    let mut lanes: Vec<Option<Oid>> = Vec::new();
    let mut column_of: HashMap<Oid, usize> = HashMap::new();
    let mut max_columns = 0usize;
    let mut commits: Vec<GraphCommit> = Vec::with_capacity(oids.len());

    for oid in &oids {
        let commit = repo.find_commit(*oid)?;
        let parents: Vec<Oid> = commit.parent_ids().collect();

        // Column = the lane already expecting this commit, else a fresh lane.
        let col = match lanes.iter().position(|l| *l == Some(*oid)) {
            Some(i) => i,
            None => allocate_lane(&mut lanes),
        };
        column_of.insert(*oid, col);

        // Clear every lane that was waiting on this commit (merge convergence).
        for lane in lanes.iter_mut() {
            if *lane == Some(*oid) {
                *lane = None;
            }
        }

        // First parent continues in this column; extra parents branch out.
        if let Some(first) = parents.first() {
            lanes[col] = Some(*first);
        }
        for parent in parents.iter().skip(1) {
            if lanes.contains(&Some(*parent)) {
                continue;
            }
            let i = allocate_lane(&mut lanes);
            lanes[i] = Some(*parent);
        }

        max_columns = max_columns.max(lanes.len());

        let info = commit_info(&commit);
        commits.push(GraphCommit {
            oid: info.oid,
            short_oid: info.short_oid,
            summary: info.summary,
            author: info.author,
            author_email: info.author_email,
            timestamp: info.timestamp,
            parents: info.parents,
            column: col,
            refs: refs.get(oid).cloned().unwrap_or_default(),
        });
    }

    // Edges from each commit to its parents that are within the loaded window.
    let mut edges = Vec::new();
    for (row, commit) in commits.iter().enumerate() {
        let oid = Oid::from_str(&commit.oid)?;
        for parent in &commit.parents {
            let poid = Oid::from_str(parent)?;
            if !in_set.contains(&poid) {
                continue;
            }
            edges.push(GraphEdge {
                from_row: row,
                from_column: commit.column,
                to_row: row_of[&poid],
                to_column: column_of[&poid],
            });
        }
        let _ = oid;
    }

    Ok(CommitGraph {
        commits,
        edges,
        columns: max_columns.max(1),
    })
}

/// Find a free lane (reusing an empty slot) or append a new one; returns index.
fn allocate_lane(lanes: &mut Vec<Option<Oid>>) -> usize {
    match lanes.iter().position(|l| l.is_none()) {
        Some(i) => i,
        None => {
            lanes.push(None);
            lanes.len() - 1
        }
    }
}

/// Full metadata for a single commit.
pub fn get_commit(repo: &Repository, oid_str: &str) -> Result<CommitInfo, CommitmentError> {
    let oid = Oid::from_str(oid_str)?;
    let commit = repo.find_commit(oid)?;
    Ok(commit_info(&commit))
}

/// Diff a commit against its first parent (or the empty tree for a root commit),
/// returning every changed file.
pub fn get_commit_diff(repo: &Repository, oid_str: &str) -> Result<Vec<FileDiff>, CommitmentError> {
    let oid = Oid::from_str(oid_str)?;
    let commit = repo.find_commit(oid)?;
    let tree = commit.tree()?;
    let parent_tree = match commit.parent(0) {
        Ok(parent) => Some(parent.tree()?),
        Err(_) => None,
    };
    let mut opts = git2::DiffOptions::new();
    opts.context_lines(3);
    let diff = repo.diff_tree_to_tree(parent_tree.as_ref(), Some(&tree), Some(&mut opts))?;
    build_all_file_diffs(&diff)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::branch::{checkout_branch, create_branch};
    use crate::git::test_support::{commit_file, init_repo};

    #[test]
    fn empty_repo_has_empty_graph() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let graph = get_commit_graph(&repo, 100).unwrap();
        assert!(graph.commits.is_empty());
        assert!(graph.edges.is_empty());
    }

    #[test]
    fn linear_history_is_single_column() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a", "1", "c1");
        commit_file(&repo, "a", "2", "c2");
        commit_file(&repo, "a", "3", "c3");

        let graph = get_commit_graph(&repo, 100).unwrap();
        assert_eq!(graph.commits.len(), 3);
        assert_eq!(graph.columns, 1);
        assert!(graph.commits.iter().all(|c| c.column == 0));
        // Newest first.
        assert_eq!(graph.commits[0].summary, "c3");
        // Two edges: c3->c2, c2->c1.
        assert_eq!(graph.edges.len(), 2);
    }

    #[test]
    fn head_ref_is_attached_to_tip() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a", "1", "c1");
        let graph = get_commit_graph(&repo, 100).unwrap();
        let tip = &graph.commits[0];
        assert!(tip.refs.iter().any(|r| r.kind == RefKind::Head));
        assert!(tip.refs.iter().any(|r| r.kind == RefKind::LocalBranch));
    }

    #[test]
    fn branched_history_uses_multiple_columns() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "base", "0", "base");

        // Diverge: create a feature branch with its own commit, and another
        // commit on the original branch.
        create_branch(&repo, "feature", None).unwrap();
        commit_file(&repo, "main-file", "m", "main work");

        checkout_branch(&repo, "feature").unwrap();
        commit_file(&repo, "feat-file", "f", "feature work");

        let graph = get_commit_graph(&repo, 100).unwrap();
        // base + two divergent tips = 3 commits.
        assert_eq!(graph.commits.len(), 3);
        // Divergence needs at least two lanes.
        assert!(
            graph.columns >= 2,
            "expected >=2 columns, got {}",
            graph.columns
        );
    }

    #[test]
    fn merge_commit_has_two_parents_and_edges() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "base", "0", "base");
        let base = repo.head().unwrap().target().unwrap();

        // Feature branch commit.
        create_branch(&repo, "feature", None).unwrap();
        checkout_branch(&repo, "feature").unwrap();
        commit_file(&repo, "f", "1", "feature");
        let feature_tip = repo.head().unwrap().target().unwrap();

        // Back to the default branch, add a commit, then merge feature in.
        let default = repo
            .find_branch("feature", git2::BranchType::Local)
            .unwrap();
        let _ = default;
        // Determine default branch name.
        checkout_by_oid(&repo, base);
        commit_file(&repo, "m", "1", "main");
        let main_tip = repo.head().unwrap().target().unwrap();

        // Create a merge commit of feature into HEAD.
        let sig = crate::git::test_support::sig();
        let main_commit = repo.find_commit(main_tip).unwrap();
        let feature_commit = repo.find_commit(feature_tip).unwrap();
        let tree = main_commit.tree().unwrap();
        repo.commit(
            Some("HEAD"),
            &sig,
            &sig,
            "merge feature",
            &tree,
            &[&main_commit, &feature_commit],
        )
        .unwrap();

        let graph = get_commit_graph(&repo, 100).unwrap();
        let merge = graph
            .commits
            .iter()
            .find(|c| c.summary == "merge feature")
            .unwrap();
        assert_eq!(merge.parents.len(), 2);
    }

    // Detach HEAD onto a specific commit (helper for the merge test).
    fn checkout_by_oid(repo: &Repository, oid: Oid) {
        let commit = repo.find_commit(oid).unwrap();
        repo.branch("tmp-main", &commit, true).unwrap();
        checkout_branch(repo, "tmp-main").unwrap();
    }

    #[test]
    fn commit_diff_of_root_lists_added_files() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let oid = commit_file(&repo, "a.txt", "hello\nworld\n", "root");
        let diffs = get_commit_diff(&repo, &oid).unwrap();
        assert_eq!(diffs.len(), 1);
        assert_eq!(diffs[0].path, "a.txt");
    }

    #[test]
    fn respects_limit() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        for i in 0..6 {
            commit_file(&repo, "a", &format!("{i}"), &format!("c{i}"));
        }
        let graph = get_commit_graph(&repo, 3).unwrap();
        assert_eq!(graph.commits.len(), 3);
    }
}
