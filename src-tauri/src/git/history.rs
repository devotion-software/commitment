//! Commit history: the visual branch graph (default view) and whole-commit
//! diffs. The linear "list" view is just this graph rendered without lanes.

use std::collections::HashMap;

use git2::{Oid, Repository, Sort};

use super::commit::commit_info;
use super::datewalk::DateWalk;
use super::fuzzy;
use super::memo::Memo;

/// A commit's +/− line counts (fixed for a commit id), reused across refreshes.
static COMMIT_STATS: Memo<Oid, (usize, usize)> = Memo::new(20_000);
use super::diff::{build_file_diff, delta_status};
use super::dto::{
    BranchComparison, CommitFile, CommitGraph, CommitInfo, FileDiff, GraphCommit, GraphEdge,
    RefKind, RefLabel, RemoteOverview, UnpushedCommit,
};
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

/// Commits reachable from HEAD that changed `file` (added, edited or
/// deleted it), newest first: up to `limit` of them, looking back at most
/// `scan` commits.
pub fn file_history(
    repo: &Repository,
    file: &str,
    limit: usize,
    scan: usize,
) -> Result<Vec<String>, CommitmentError> {
    let walk = DateWalk::from_head(repo, [], false);
    let path = std::path::Path::new(file);
    let entry_id = |tree: &git2::Tree| tree.get_path(path).ok().map(|e| e.id());
    let mut out = Vec::new();
    for oid in walk.take(scan) {
        let commit = repo.find_commit(oid)?;
        let here = entry_id(&commit.tree()?);
        let before = match commit.parent(0) {
            Ok(p) => entry_id(&p.tree()?),
            Err(_) => None,
        };
        if here != before {
            out.push(commit.id().to_string());
            if out.len() >= limit {
                break;
            }
        }
    }
    Ok(out)
}

/// Compute the commit graph with lane/column assignment across all local and
/// remote branches, newest first, capped at `limit` commits.
pub fn get_commit_graph(repo: &Repository, limit: usize) -> Result<CommitGraph, CommitmentError> {
    let mut tips = Vec::new();
    for reference in repo.references()?.flatten() {
        if reference.is_branch() || reference.is_remote() {
            if let Some(oid) = reference.target() {
                tips.push(oid);
            }
        }
    }
    graph_from(repo, limit, tips, false)
}

/// The graph for History's default "This branch + main" filter: HEAD and its
/// upstream, plus the base branch (`main`) and its remote copy, following
/// first parents only — merges show as one commit rather than pulling in the
/// merged branch's history (and its lanes).
pub fn get_branch_graph(repo: &Repository, limit: usize) -> Result<CommitGraph, CommitmentError> {
    let mut tips = Vec::new();
    let mut add_branch = |name: &str| {
        if let Ok(b) = repo.find_branch(name, git2::BranchType::Local) {
            tips.extend(b.get().target());
            if let Some(up) = b.upstream().ok().and_then(|u| u.get().target()) {
                tips.push(up);
            }
        }
    };
    if let Ok(head) = repo.head() {
        if head.is_branch() {
            if let Some(name) = head.shorthand() {
                add_branch(name);
            }
        }
    }
    if let Some(base) = super::branch_stats::base_branch(repo) {
        add_branch(&base);
    }
    graph_from(repo, limit, tips, true)
}

/// The graph of every commit reachable from HEAD and `tips` (by first parents
/// only when `first_parent`).
fn graph_from(
    repo: &Repository,
    limit: usize,
    tips: Vec<Oid>,
    first_parent: bool,
) -> Result<CommitGraph, CommitmentError> {
    let refs = collect_refs(repo)?;

    // Newest first, read lazily: only the commits shown are visited.
    let oids: Vec<Oid> = DateWalk::from_head(repo, tips, first_parent)
        .take(limit)
        .collect();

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
        // (Only for parents that will appear: one outside the loaded window —
        // or left out by a first-parent walk — would hold a lane forever.)
        for parent in parents.iter().skip(1) {
            if lanes.contains(&Some(*parent)) || !in_set.contains(parent) {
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

/// Search commits by a substring of the message, author name/email, or oid
/// prefix (case-insensitive), newest first, capped at `limit` matches.
pub fn search_commits(
    repo: &Repository,
    query: &str,
    limit: usize,
) -> Result<Vec<CommitInfo>, CommitmentError> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return Ok(Vec::new());
    }
    // HEAD plus all branch tips, so the search spans the whole graph.
    let tips: Vec<Oid> = repo
        .references()?
        .flatten()
        .filter(|r| r.is_branch() || r.is_remote())
        .filter_map(|r| r.target())
        .collect();
    let walk = DateWalk::from_head(repo, tips, false);

    // Fuzzy: a commit's summary or author matches when the query's letters
    // appear in order (an exact SHA prefix or a phrase in the full message
    // also counts). Best matches first, newer first among equals.
    let mut scored: Vec<(f64, usize, CommitInfo)> = Vec::new();
    // Bound the scan so huge repos stay responsive.
    let scan_cap = 5_000usize;
    for (scanned, oid) in walk.enumerate() {
        if scanned >= scan_cap {
            break;
        }
        let commit = repo.find_commit(oid)?;
        let author = commit.author();
        let summary = commit.summary().unwrap_or("");
        let who = format!(
            "{} {}",
            author.name().unwrap_or(""),
            author.email().unwrap_or("")
        );
        let by_sha = oid.to_string().starts_with(&needle).then_some(3000.0);
        let in_message = commit
            .message()
            .unwrap_or("")
            .to_lowercase()
            .contains(&needle)
            .then_some(1000.0);
        let best = [
            by_sha,
            fuzzy::score(summary, query),
            in_message,
            fuzzy::score(&who, query).map(|s| s * 0.8),
        ]
        .into_iter()
        .flatten()
        .fold(None, |acc: Option<f64>, s| {
            Some(acc.map_or(s, |a| a.max(s)))
        });
        if let Some(s) = best {
            scored.push((s, scanned, commit_info(&commit)));
        }
    }
    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    Ok(scored.into_iter().take(limit).map(|(_, _, c)| c).collect())
}

/// List the tracked file paths in the HEAD tree (for the command palette's file
/// search), capped at `limit`.
pub fn list_tree_files(repo: &Repository, limit: usize) -> Result<Vec<String>, CommitmentError> {
    let tree = match repo.head() {
        Ok(head) => head.peel_to_tree()?,
        Err(e) if e.code() == git2::ErrorCode::UnbornBranch => return Ok(Vec::new()),
        Err(e) => return Err(e.into()),
    };
    let mut files = Vec::new();
    tree.walk(git2::TreeWalkMode::PreOrder, |dir, entry| {
        if files.len() >= limit {
            return git2::TreeWalkResult::Abort;
        }
        if entry.kind() == Some(git2::ObjectType::Blob) {
            let name = entry.name().unwrap_or("");
            files.push(format!("{dir}{name}"));
        }
        git2::TreeWalkResult::Ok
    })?;
    Ok(files)
}

/// Commits listed per side of a comparison.
const COMPARE_COMMIT_LIMIT: usize = 200;

/// Commits on `from` and not on `hide`, newest first (at most the limit).
fn commits_between(
    repo: &Repository,
    from: Oid,
    hide: Oid,
) -> Result<Vec<CommitInfo>, CommitmentError> {
    let mut walk = repo.revwalk()?;
    walk.set_sorting(Sort::TOPOLOGICAL | Sort::TIME)?;
    walk.push(from)?;
    walk.hide(hide)?;
    let mut out = Vec::new();
    for oid in walk.take(COMPARE_COMMIT_LIMIT) {
        out.push(commit_info(&repo.find_commit(oid?)?));
    }
    Ok(out)
}

/// The diff a comparison shows. `since_split`: what `compare` changed since
/// it and `base` split (a pull request's view: the merge base against
/// `compare`); otherwise `base`'s tip against `compare`'s, which also undoes
/// whatever `base` gained since.
fn comparison_diff<'r>(
    repo: &'r Repository,
    base: &str,
    compare: &str,
    since_split: bool,
) -> Result<(git2::Diff<'r>, Oid, Oid, Option<Oid>), CommitmentError> {
    let base_oid = repo.revparse_single(base)?.peel_to_commit()?.id();
    let compare_oid = repo.revparse_single(compare)?.peel_to_commit()?.id();
    let merge_base = repo.merge_base(base_oid, compare_oid).ok();
    let from = if since_split {
        merge_base.unwrap_or(base_oid)
    } else {
        base_oid
    };
    let old = repo.find_commit(from)?.tree()?;
    let new = repo.find_commit(compare_oid)?.tree()?;
    let diff = tree_diff(repo, Some(&old), &new)?;
    Ok((diff, base_oid, compare_oid, merge_base))
}

/// Compare two branches (or any revisions): the commits each has that the
/// other doesn't, and the files that differ — see [`comparison_diff`].
pub fn compare_branches(
    repo: &Repository,
    base: &str,
    compare: &str,
    since_split: bool,
) -> Result<BranchComparison, CommitmentError> {
    let (diff, base_oid, compare_oid, merge_base) =
        comparison_diff(repo, base, compare, since_split)?;
    let (ahead, behind) = repo.graph_ahead_behind(compare_oid, base_oid)?;
    Ok(BranchComparison {
        base: base.to_string(),
        compare: compare.to_string(),
        ahead,
        behind,
        ahead_commits: commits_between(repo, compare_oid, base_oid)?,
        behind_commits: commits_between(repo, base_oid, compare_oid)?,
        merge_base: merge_base.map(|o| o.to_string()),
        since_split,
        files: diff_files(&diff)?,
    })
}

/// One file's diff in a comparison.
pub fn compare_file_diff(
    repo: &Repository,
    base: &str,
    compare: &str,
    since_split: bool,
    file: &str,
) -> Result<FileDiff, CommitmentError> {
    let (diff, ..) = comparison_diff(repo, base, compare, since_split)?;
    build_file_diff(&diff, file)?
        .ok_or_else(|| CommitmentError::InvalidPath(format!("{file} doesn't differ")))
}

/// Commits on HEAD that aren't on its remote yet, newest first: those not in
/// the branch's upstream, or — with no upstream (an unpublished branch, a
/// detached HEAD) — not on any remote-tracking branch. Each carries its line
/// counts against its first parent. At most `limit`.
pub fn unpushed_commits(
    repo: &Repository,
    limit: usize,
) -> Result<Vec<UnpushedCommit>, CommitmentError> {
    let head = match repo.head() {
        Ok(h) => h,
        Err(e) if e.code() == git2::ErrorCode::UnbornBranch => return Ok(Vec::new()),
        Err(e) => return Err(e.into()),
    };
    let head_oid = head.peel_to_commit()?.id();

    let upstream = head
        .is_branch()
        .then(|| head.shorthand().map(str::to_string))
        .flatten()
        .and_then(|name| repo.find_branch(&name, git2::BranchType::Local).ok())
        .and_then(|b| b.upstream().ok())
        .and_then(|u| u.get().target());
    let has_remote_refs = repo
        .references_glob("refs/remotes/*")?
        .flatten()
        .next()
        .is_some();
    // Hiding what's on a remote bounds the walk; with nothing to hide, every
    // commit is unpushed, so take the newest `limit` lazily (a sorted revwalk
    // would read the whole history first).
    let oids: Vec<Oid> = if upstream.is_none() && !has_remote_refs {
        DateWalk::new(repo, [head_oid], false).take(limit).collect()
    } else {
        let mut walk = repo.revwalk()?;
        walk.set_sorting(Sort::TOPOLOGICAL | Sort::TIME)?;
        walk.push(head_oid)?;
        match upstream {
            Some(oid) => walk.hide(oid)?,
            None => walk.hide_glob("refs/remotes/*")?,
        }
        walk.take(limit).collect::<Result<_, _>>()?
    };

    let mut out = Vec::new();
    for oid in oids {
        let commit = repo.find_commit(oid)?;
        let (additions, deletions) = COMMIT_STATS.get_or(oid, || {
            let stats = || -> Result<(usize, usize), git2::Error> {
                let tree = commit.tree()?;
                let parent_tree = match commit.parent(0) {
                    Ok(parent) => Some(parent.tree()?),
                    Err(_) => None,
                };
                let s = repo
                    .diff_tree_to_tree(parent_tree.as_ref(), Some(&tree), None)?
                    .stats()?;
                Ok((s.insertions(), s.deletions()))
            };
            stats().unwrap_or((0, 0))
        });
        out.push(UnpushedCommit {
            info: commit_info(&commit),
            additions,
            deletions,
        });
    }
    Ok(out)
}

/// Where the current branch stands on its remote: the upstream's latest
/// commit, how HEAD compares with the base branch (its remote copy, e.g.
/// `origin/main`, when there is one — that's where merges land), and when the
/// repo last fetched.
pub fn remote_overview(repo: &Repository) -> Result<RemoteOverview, CommitmentError> {
    let last_fetched = std::fs::metadata(repo.path().join("FETCH_HEAD"))
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64);
    let empty = RemoteOverview {
        latest: None,
        base: None,
        base_ref: None,
        on_base: false,
        base_behind: None,
        base_ahead: None,
        last_fetched,
    };
    let head = match repo.head() {
        Ok(h) => h,
        Err(e) if e.code() == git2::ErrorCode::UnbornBranch => return Ok(empty),
        Err(e) => return Err(e.into()),
    };
    let head_oid = head.peel_to_commit()?.id();
    let local = head
        .is_branch()
        .then(|| head.shorthand().map(str::to_string))
        .flatten()
        .and_then(|name| repo.find_branch(&name, git2::BranchType::Local).ok());

    let latest = local
        .as_ref()
        .and_then(|b| b.upstream().ok())
        .and_then(|u| u.get().target())
        .and_then(|oid| repo.find_commit(oid).ok())
        .map(|c| commit_info(&c));

    let base = super::branch_stats::base_branch(repo);
    let current = local
        .as_ref()
        .and_then(|b| b.name().ok().flatten().map(str::to_string));
    let on_base = base.is_some() && base == current;
    // The base's remote copy when it has one, else the base itself.
    let base_branch = base
        .as_deref()
        .and_then(|b| repo.find_branch(b, git2::BranchType::Local).ok());
    let base_upstream = base_branch.as_ref().and_then(|b| b.upstream().ok());
    let base_oid = base_upstream
        .as_ref()
        .and_then(|u| u.get().target())
        .or_else(|| base_branch.as_ref().and_then(|b| b.get().target()));
    let base_ref = base_upstream
        .as_ref()
        .and_then(|u| u.name().ok().flatten().map(str::to_string))
        .or_else(|| base.clone());
    let (base_ahead, base_behind) = match base_oid {
        Some(b) if !on_base => match repo.graph_ahead_behind(head_oid, b) {
            Ok((ahead, behind)) => (Some(ahead), Some(behind)),
            Err(_) => (None, None),
        },
        _ => (None, None),
    };

    Ok(RemoteOverview {
        latest,
        base,
        base_ref,
        on_base,
        base_behind,
        base_ahead,
        last_fetched,
    })
}

/// Full metadata for a single commit.
pub fn get_commit(repo: &Repository, oid_str: &str) -> Result<CommitInfo, CommitmentError> {
    // A full id, or a revision such as HEAD (the commit box's Amend).
    let commit = match Oid::from_str(oid_str) {
        Ok(oid) if oid_str.len() == 40 => repo.find_commit(oid)?,
        _ => repo.revparse_single(oid_str)?.peel_to_commit()?,
    };
    Ok(commit_info(&commit))
}

/// Diff a commit against its first parent (or the empty tree for a root commit),
/// returning every changed file.
/// Files bigger than this show as binary in History (no line diff).
const COMMIT_DIFF_MAX_FILE_BYTES: i64 = 1024 * 1024;

/// The diff a commit made against its first parent, with renames detected.
fn commit_diff<'r>(repo: &'r Repository, oid_str: &str) -> Result<git2::Diff<'r>, CommitmentError> {
    let oid = Oid::from_str(oid_str)?;
    let commit = repo.find_commit(oid)?;
    let tree = commit.tree()?;
    let parent_tree = match commit.parent(0) {
        Ok(parent) => Some(parent.tree()?),
        Err(_) => None,
    };
    tree_diff(repo, parent_tree.as_ref(), &tree)
}

/// Two trees' diff, with renames detected.
fn tree_diff<'r>(
    repo: &'r Repository,
    old: Option<&git2::Tree<'_>>,
    new: &git2::Tree<'_>,
) -> Result<git2::Diff<'r>, CommitmentError> {
    let mut opts = git2::DiffOptions::new();
    opts.context_lines(3).max_size(COMMIT_DIFF_MAX_FILE_BYTES);
    let mut diff = repo.diff_tree_to_tree(old, Some(new), Some(&mut opts))?;
    // Detect renames/copies so a moved file shows as a single Renamed entry
    // (with its old path) rather than an add + delete pair. Bounded, so a
    // huge commit doesn't compare every add with every delete.
    let mut find = git2::DiffFindOptions::new();
    find.renames(true).rename_limit(1000);
    diff.find_similar(Some(&mut find))?;
    Ok(diff)
}

/// The files a commit changed, with their +/− counts (History's file list).
pub fn get_commit_files(repo: &Repository, oid: &str) -> Result<Vec<CommitFile>, CommitmentError> {
    diff_files(&commit_diff(repo, oid)?)
}

/// Each file a diff touches, with its +/− counts.
fn diff_files(diff: &git2::Diff<'_>) -> Result<Vec<CommitFile>, CommitmentError> {
    let mut out = Vec::with_capacity(diff.deltas().len());
    for (idx, delta) in diff.deltas().enumerate() {
        let new_path = delta
            .new_file()
            .path()
            .map(|p| p.to_string_lossy().into_owned());
        let old_path = delta
            .old_file()
            .path()
            .map(|p| p.to_string_lossy().into_owned());
        let (binary, additions, deletions) = match git2::Patch::from_diff(diff, idx)? {
            Some(patch) => {
                let binary = patch.delta().flags().contains(git2::DiffFlags::BINARY);
                let (_, add, del) = patch.line_stats()?;
                (binary, add, del)
            }
            None => (true, 0, 0),
        };
        let path = new_path.clone().or(old_path.clone()).unwrap_or_default();
        out.push(CommitFile {
            old_path: old_path.filter(|op| Some(op.as_str()) != new_path.as_deref()),
            path,
            status: delta_status(delta.status()),
            binary,
            additions,
            deletions,
        });
    }
    Ok(out)
}

/// One file's diff in a commit (opened in History's file list).
pub fn get_commit_file_diff(
    repo: &Repository,
    oid: &str,
    file: &str,
) -> Result<FileDiff, CommitmentError> {
    let diff = commit_diff(repo, oid)?;
    build_file_diff(&diff, file)?
        .ok_or_else(|| CommitmentError::InvalidPath(format!("{file} isn't in this commit")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::branch::{checkout_branch, create_branch};
    use crate::git::dto::{DiffLineKind, FileStatus};
    use crate::git::status::current_branch;
    use crate::git::test_support::{commit_file, init_repo};

    #[test]
    fn file_history_lists_only_commits_that_touched_the_file() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let a1 = commit_file(&repo, "a.txt", "one\n", "add a");
        commit_file(&repo, "b.txt", "x\n", "add b");
        let a2 = commit_file(&repo, "a.txt", "two\n", "edit a");
        let got = file_history(&repo, "a.txt", 10, 100).unwrap();
        assert_eq!(got, vec![a2.to_string(), a1.to_string()]);
    }

    #[test]
    fn branch_graph_leaves_out_other_branches() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "one\n", "first");
        let main = current_branch(&repo).unwrap().0.unwrap();
        create_branch(&repo, "other", None).unwrap();
        checkout_branch(&repo, "other").unwrap();
        commit_file(&repo, "o.txt", "x\n", "on other");
        checkout_branch(&repo, &main).unwrap();
        commit_file(&repo, "b.txt", "y\n", "on main");
        let summaries =
            |g: CommitGraph| g.commits.into_iter().map(|c| c.summary).collect::<Vec<_>>();
        let all = summaries(get_commit_graph(&repo, 100).unwrap());
        let branch = summaries(get_branch_graph(&repo, 100).unwrap());
        assert!(all.contains(&"on other".to_string()));
        assert!(!branch.contains(&"on other".to_string()));
        assert!(branch.contains(&"on main".to_string()));
    }

    #[test]
    fn branch_graph_shows_a_merge_as_one_commit_on_one_lane() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "one\n", "first");
        let main = current_branch(&repo).unwrap().0.unwrap();
        create_branch(&repo, "topic", None).unwrap();
        checkout_branch(&repo, "topic").unwrap();
        let topic = commit_file(&repo, "t.txt", "x\n", "on topic");
        checkout_branch(&repo, &main).unwrap();
        let head = commit_file(&repo, "m.txt", "y\n", "on main");
        // Merge topic into main.
        let sig = git2::Signature::now("T", "t@x").unwrap();
        let ours = repo.find_commit(Oid::from_str(&head).unwrap()).unwrap();
        let theirs = repo.find_commit(Oid::from_str(&topic).unwrap()).unwrap();
        let mut idx = repo.merge_commits(&ours, &theirs, None).unwrap();
        let tree = repo.find_tree(idx.write_tree_to(&repo).unwrap()).unwrap();
        repo.commit(
            Some("HEAD"),
            &sig,
            &sig,
            "merge topic",
            &tree,
            &[&ours, &theirs],
        )
        .unwrap();
        repo.find_branch("topic", git2::BranchType::Local)
            .unwrap()
            .delete()
            .unwrap();
        let g = get_branch_graph(&repo, 100).unwrap();
        let summaries: Vec<_> = g.commits.iter().map(|c| c.summary.as_str()).collect();
        assert!(summaries.contains(&"merge topic"));
        assert!(!summaries.contains(&"on topic"));
        assert_eq!(g.columns, 1);
    }

    #[test]
    fn remote_overview_compares_with_main_and_reads_the_upstream_tip() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let first = commit_file(&repo, "a.txt", "one\n", "first");
        let main = current_branch(&repo).unwrap().0.unwrap();
        // On the base branch itself.
        assert!(remote_overview(&repo).unwrap().on_base || main != "main");

        create_branch(&repo, "feature", None).unwrap();
        checkout_branch(&repo, "feature").unwrap();
        commit_file(&repo, "b.txt", "x\n", "on feature");
        // main moves on by one commit.
        checkout_branch(&repo, &main).unwrap();
        commit_file(&repo, "c.txt", "y\n", "on main");
        checkout_branch(&repo, "feature").unwrap();
        // Give feature an upstream at `first`.
        repo.remote("origin", "https://example.com/acme/web.git")
            .unwrap();
        repo.reference(
            "refs/remotes/origin/feature",
            Oid::from_str(&first).unwrap(),
            true,
            "test",
        )
        .unwrap();
        let mut cfg = repo.config().unwrap();
        cfg.set_str("branch.feature.remote", "origin").unwrap();
        cfg.set_str("branch.feature.merge", "refs/heads/feature")
            .unwrap();

        let o = remote_overview(&repo).unwrap();
        assert!(!o.on_base);
        assert_eq!(o.base.as_deref(), Some(main.as_str()));
        assert_eq!((o.base_ahead, o.base_behind), (Some(1), Some(1)));
        assert_eq!(o.latest.unwrap().summary, "first");
    }

    #[test]
    fn unpushed_commits_without_a_remote_lists_every_commit_with_counts() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        assert!(unpushed_commits(&repo, 50).unwrap().is_empty());
        commit_file(&repo, "a.txt", "one\n", "first");
        commit_file(&repo, "a.txt", "one\ntwo\nthree\n", "second");
        let commits = unpushed_commits(&repo, 50).unwrap();
        assert_eq!(commits.len(), 2);
        assert_eq!(commits[0].info.summary, "second");
        assert_eq!((commits[0].additions, commits[0].deletions), (2, 0));
        assert_eq!(unpushed_commits(&repo, 1).unwrap().len(), 1);
    }

    #[test]
    fn unpushed_commits_stop_at_the_remote_tracking_branch() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let pushed = commit_file(&repo, "a.txt", "one\n", "pushed");
        // Pretend `pushed` is what the remote has.
        repo.reference(
            "refs/remotes/origin/main",
            Oid::from_str(&pushed).unwrap(),
            true,
            "test",
        )
        .unwrap();
        commit_file(&repo, "a.txt", "one\ntwo\n", "local");
        let commits = unpushed_commits(&repo, 50).unwrap();
        assert_eq!(commits.len(), 1);
        assert_eq!(commits[0].info.summary, "local");
    }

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
    fn commit_diff_detects_a_rename() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        // Commit a file with enough content that rename detection is confident.
        let content: String = (1..=30).map(|n| format!("line {n} of content\n")).collect();
        commit_file(&repo, "original.txt", &content, "add original");

        // Rename it (identical content) and commit the move.
        let wd = repo.workdir().unwrap();
        std::fs::rename(wd.join("original.txt"), wd.join("renamed.txt")).unwrap();
        let mut index = repo.index().unwrap();
        index
            .remove_path(std::path::Path::new("original.txt"))
            .unwrap();
        index.add_path(std::path::Path::new("renamed.txt")).unwrap();
        index.write().unwrap();
        let tree_id = index.write_tree().unwrap();
        let tree = repo.find_tree(tree_id).unwrap();
        let sig = crate::git::test_support::sig();
        let head = repo.head().unwrap().peel_to_commit().unwrap();
        let oid = repo
            .commit(Some("HEAD"), &sig, &sig, "rename it", &tree, &[&head])
            .unwrap();

        let diffs = get_commit_files(&repo, &oid.to_string()).unwrap();
        // Rename detection collapses add+delete into a single Renamed entry.
        let renamed = diffs
            .iter()
            .find(|d| d.status == crate::git::dto::FileStatus::Renamed);
        assert!(renamed.is_some(), "rename should be detected: {diffs:?}");
        let r = renamed.unwrap();
        assert_eq!(r.path, "renamed.txt");
        assert_eq!(r.old_path.as_deref(), Some("original.txt"));
    }

    #[test]
    fn commit_diff_of_root_lists_added_files() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let oid = commit_file(&repo, "a.txt", "hello\nworld\n", "root");
        let files = get_commit_files(&repo, &oid).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].path, "a.txt");
        assert_eq!((files[0].additions, files[0].deletions), (2, 0));
        let diff = get_commit_file_diff(&repo, &oid, "a.txt").unwrap();
        assert_eq!(diff.hunks[0].lines.len(), 2);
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

    #[test]
    fn search_commits_matches_message_author_and_oid() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a", "1", "add login feature");
        let oid = commit_file(&repo, "b", "2", "fix bug");
        commit_file(&repo, "c", "3", "docs update");

        // By message.
        let by_msg = search_commits(&repo, "login", 50).unwrap();
        assert_eq!(by_msg.len(), 1);
        assert_eq!(by_msg[0].summary, "add login feature");

        // By author (the test signature name is "Tester").
        assert!(!search_commits(&repo, "tester", 50).unwrap().is_empty());

        // By oid prefix.
        let by_oid = search_commits(&repo, &oid[..6], 50).unwrap();
        assert!(by_oid.iter().any(|c| c.oid == oid));

        // Fuzzy: letters in order with gaps; the closest match first.
        let fuzzy = search_commits(&repo, "lgnfeat", 50).unwrap();
        assert_eq!(fuzzy[0].summary, "add login feature");

        // Empty query returns nothing.
        assert!(search_commits(&repo, "  ", 50).unwrap().is_empty());
    }

    #[test]
    fn list_tree_files_returns_tracked_paths() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "src/main.rs", "x", "c1");
        commit_file(&repo, "README.md", "y", "c2");
        let files = list_tree_files(&repo, 100).unwrap();
        assert!(files.contains(&"src/main.rs".to_string()));
        assert!(files.contains(&"README.md".to_string()));
    }

    #[test]
    fn compare_branches_reports_ahead_behind() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "base.txt", "0", "base");
        let base_branch = current_branch(&repo).unwrap().0.unwrap();

        create_branch(&repo, "feature", None).unwrap();
        checkout_branch(&repo, "feature").unwrap();
        commit_file(&repo, "f1.txt", "1", "feature 1");
        commit_file(&repo, "f2.txt", "2", "feature 2");

        let cmp = compare_branches(&repo, &base_branch, "feature", true).unwrap();
        assert_eq!(cmp.ahead, 2);
        assert_eq!(cmp.behind, 0);
        assert_eq!(cmp.ahead_commits.len(), 2);
        // Newest first.
        assert_eq!(cmp.ahead_commits[0].summary, "feature 2");
    }

    /// main gains m.txt after feature splits off; feature edits base.txt and
    /// adds f.txt.
    fn split_branches() -> (tempfile::TempDir, Repository, String) {
        let (tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "base.txt", "one\n", "base");
        let main = current_branch(&repo).unwrap().0.unwrap();
        create_branch(&repo, "feature", None).unwrap();
        checkout_branch(&repo, "feature").unwrap();
        commit_file(&repo, "base.txt", "one\ntwo\n", "edit base");
        commit_file(&repo, "f.txt", "f\n", "add f");
        checkout_branch(&repo, &main).unwrap();
        commit_file(&repo, "m.txt", "m\n", "add m on main");
        (tmp, repo, main)
    }

    #[test]
    fn a_comparison_lists_what_the_branch_changed_since_it_split() {
        let (_tmp, repo, main) = split_branches();
        let cmp = compare_branches(&repo, &main, "feature", true).unwrap();
        assert_eq!((cmp.ahead, cmp.behind), (2, 1));
        assert_eq!(cmp.behind_commits[0].summary, "add m on main");
        assert!(cmp.merge_base.is_some());
        let files: Vec<_> = cmp
            .files
            .iter()
            .map(|f| (f.path.as_str(), f.status))
            .collect();
        assert_eq!(
            files,
            vec![
                ("base.txt", FileStatus::Modified),
                ("f.txt", FileStatus::New)
            ]
        );
        let base = cmp.files.iter().find(|f| f.path == "base.txt").unwrap();
        assert_eq!((base.additions, base.deletions), (1, 0));
    }

    #[test]
    fn tip_to_tip_also_shows_what_the_base_gained() {
        let (_tmp, repo, main) = split_branches();
        let cmp = compare_branches(&repo, &main, "feature", false).unwrap();
        let files: Vec<_> = cmp
            .files
            .iter()
            .map(|f| (f.path.as_str(), f.status))
            .collect();
        assert!(files.contains(&("m.txt", FileStatus::Deleted)));
        assert_eq!(files.len(), 3);
    }

    #[test]
    fn a_comparison_serves_each_file_diff() {
        let (_tmp, repo, main) = split_branches();
        let d = compare_file_diff(&repo, &main, "feature", true, "base.txt").unwrap();
        let added: Vec<_> = d.hunks[0]
            .lines
            .iter()
            .filter(|l| l.kind == DiffLineKind::Addition)
            .map(|l| l.content.trim_end().to_string())
            .collect();
        assert_eq!(added, vec!["two"]);
        assert!(compare_file_diff(&repo, &main, "feature", true, "m.txt").is_err());
    }
}
