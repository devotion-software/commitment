//! Per-branch statistics for the full-size branch view: last commit, who
//! commits there, remote tracking state, divergence from the main branch,
//! uncommitted changes in whichever worktree has it checked out, stashes made
//! on it, and (from the local reflog) roughly when it was created.

use std::collections::HashMap;

use git2::{BranchType, Oid, Repository, Sort, StatusOptions};
use serde::Serialize;

use super::memo::Memo;
use crate::error::CommitmentError;

// Results by commit id (fixed content), reused across refreshes.
static AHEAD_BEHIND: Memo<(Oid, Oid), Option<(usize, usize)>> = Memo::new(20_000);
static CONTENT_MERGED: Memo<(Oid, Oid), bool> = Memo::new(20_000);
static PATCH_IDS: Memo<Oid, Option<Oid>> = Memo::new(100_000);
static AUTHORS: Memo<(Oid, Option<Oid>), Vec<AuthorCount>> = Memo::new(5_000);
static MERGED_FROM: Memo<(Oid, Oid), Option<Oid>> = Memo::new(5_000);

/// `graph_ahead_behind`, memoised.
pub(crate) fn ahead_behind(repo: &Repository, a: Oid, b: Oid) -> Option<(usize, usize)> {
    AHEAD_BEHIND.get_or((a, b), || repo.graph_ahead_behind(a, b).ok())
}

/// Commits walked per branch when counting authors — keeps big histories fast.
const AUTHOR_WALK_LIMIT: usize = 500;
/// First-parent commits of the base searched for the merge that brought a
/// merged branch in.
const MERGE_SEARCH_LIMIT: usize = 5000;
/// Commits compared by patch id when looking for a squash / rebase merge.
const PATCH_WALK_LIMIT: usize = 1000;

/// Whether everything on a branch is already in the base branch.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum MergeState {
    /// The branch tip is part of the base's history (a normal merge or
    /// fast-forward).
    Merged,
    /// Different commits, same changes: squash-merged or rebased onto the base.
    Squashed,
    /// The branch has changes the base doesn't.
    NotMerged,
    /// Nothing was ever committed on it: just created, still where it started
    /// (which, being part of the base's history, would otherwise read as
    /// merged).
    New,
    /// Not known yet (internal: the content check is still to do).
    #[serde(skip)]
    Checking,
}
/// Authors reported per branch.
const TOP_AUTHORS: usize = 5;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AuthorCount {
    pub name: String,
    pub commits: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BranchStats {
    /// Local branch short name.
    pub name: String,
    pub is_head: bool,
    /// Tip commit: unix seconds, author, summary.
    pub last_commit_time: Option<i64>,
    pub last_commit_author: Option<String>,
    pub last_commit_summary: Option<String>,
    /// Who made the commits that are on this branch but not on `base` (or the
    /// recent history, for the base branch itself), most commits first.
    pub authors: Vec<AuthorCount>,
    /// The branch the others are compared with (main / master / …).
    pub base: Option<String>,
    pub base_ahead: Option<usize>,
    pub base_behind: Option<usize>,
    /// Whether all of the branch's changes are in the base (None for the base
    /// itself, or when there's no base).
    pub merge_state: Option<MergeState>,
    /// The ref it was found merged into (`main` or `origin/main`).
    pub merged_into: Option<String>,
    /// Whether it's squash- or rebase-merged is still being worked out (a
    /// quick call; `merge_state` is null until then).
    pub merge_checking: bool,
    /// Tracking branch (e.g. `origin/feature`), when it exists.
    pub upstream: Option<String>,
    /// An upstream is configured but the remote branch no longer exists.
    pub upstream_gone: bool,
    pub ahead: Option<usize>,
    pub behind: Option<usize>,
    /// Path of the worktree it's checked out in (this repo's own included).
    pub checked_out_at: Option<String>,
    /// Uncommitted changes in that worktree; None when not checked out.
    pub dirty: Option<bool>,
    /// Stashes whose message says they were made on this branch.
    pub stashes: usize,
    /// Oldest reflog entry for the branch: about when it was created here.
    /// None for branches without a local reflog (e.g. never touched locally).
    pub created_time: Option<i64>,
    /// A remote branch with no local copy (its `name` is e.g. `origin/x`):
    /// the Branches view's "Only on <forge>" group.
    pub remote_only: bool,
}

/// Stats for every local branch.
pub fn branch_stats(repo: &Repository) -> Result<Vec<BranchStats>, CommitmentError> {
    stats(repo, &mut None)
}

/// The stats, and the (branch tip, target) content checks still to do.
pub type QuickStats = (Vec<BranchStats>, Vec<(Oid, Oid)>);

/// [`branch_stats`] without the slow content checks (squash / rebase merges):
/// a branch whose check hasn't been done yet comes back with `merge_checking`
/// set and the pairs to check in `pending` — see [`check_merges`].
pub fn branch_stats_quick(repo: &Repository) -> Result<QuickStats, CommitmentError> {
    let mut pending = Some(Vec::new());
    let out = stats(repo, &mut pending)?;
    Ok((out, pending.unwrap_or_default()))
}

/// Do the content checks [`branch_stats_quick`] left, a few at a time on
/// their own threads (each with its own handle on the repository at `path`);
/// the results are remembered, so the next quick call has them.
pub fn check_merges(path: &str, pending: Vec<(Oid, Oid)>) {
    let threads = std::thread::available_parallelism()
        .map(|n| (n.get() / 2).clamp(1, 4))
        .unwrap_or(2);
    let queue = std::sync::Mutex::new(pending);
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                let Ok(repo) = Repository::open(path) else {
                    return;
                };
                while let Some((tip, target)) = queue.lock().ok().and_then(|mut q| q.pop()) {
                    CONTENT_MERGED.get_or((tip, target), || {
                        content_merged(&repo, tip, target).unwrap_or(false)
                    });
                }
            });
        }
    });
}

/// The stats; with `pending`, content checks not yet done are skipped and
/// collected there instead.
fn stats(
    repo: &Repository,
    pending: &mut Option<Vec<(Oid, Oid)>>,
) -> Result<Vec<BranchStats>, CommitmentError> {
    let base = base_branch(repo);
    let base_oid = base
        .as_deref()
        .and_then(|b| repo.find_branch(b, BranchType::Local).ok())
        .and_then(|b| b.get().target());
    let merge_targets = merge_targets(repo, base.as_deref());
    let stashes = stash_branches(repo);
    let checkouts = checkouts(repo);

    let mut out = Vec::new();
    for branch in super::branch::branches(repo, BranchType::Local)? {
        let Some(name) = branch.name()?.map(str::to_string) else {
            continue;
        };
        let tip = branch.get().target();
        let tip_commit = tip.and_then(|oid| repo.find_commit(oid).ok());

        let (upstream, upstream_gone, ahead, behind) = match branch.upstream() {
            Ok(up) => {
                let up_name = up.name().ok().flatten().map(str::to_string);
                let div = match (tip, up.get().target()) {
                    (Some(a), Some(b)) => ahead_behind(repo, a, b),
                    _ => None,
                };
                (up_name, false, div.map(|d| d.0), div.map(|d| d.1))
            }
            Err(_) => {
                let configured = repo
                    .config()
                    .and_then(|c| c.get_string(&format!("branch.{name}.merge")))
                    .is_ok();
                (None, configured, None, None)
            }
        };

        let is_base = base.as_deref() == Some(name.as_str());
        let (base_ahead, base_behind) = match (tip, base_oid) {
            (Some(a), Some(b)) if !is_base => match ahead_behind(repo, a, b) {
                Some((x, y)) => (Some(x), Some(y)),
                None => (None, None),
            },
            _ => (None, None),
        };
        let authors = tip
            .map(|t| match base_oid {
                _ if is_base => top_authors(repo, t, None),
                Some(b) if base_ahead == Some(0) => {
                    merged_authors(repo, Some(&name), t, b).unwrap_or_default()
                }
                b => top_authors(repo, t, b),
            })
            .unwrap_or_default();

        let (merge_state, merged_into) = match tip {
            Some(t) if !is_base && !merge_targets.is_empty() => {
                match merge_state(repo, t, &merge_targets, pending) {
                    Some((MergeState::Merged, _)) if never_committed(repo, &name, t, &upstream) => {
                        (Some(MergeState::New), None)
                    }
                    Some((MergeState::Checking, _)) => (None, None),
                    Some((state, into)) => (Some(state), Some(into)),
                    None => (Some(MergeState::NotMerged), None),
                }
            }
            _ => (None, None),
        };
        let merge_checking =
            merge_state.is_none() && tip.is_some() && !is_base && !merge_targets.is_empty();

        let checkout = checkouts.get(&name);
        out.push(BranchStats {
            is_head: branch.is_head(),
            last_commit_time: tip_commit.as_ref().map(|c| c.time().seconds()),
            last_commit_author: tip_commit
                .as_ref()
                .and_then(|c| c.author().name().map(str::to_string)),
            last_commit_summary: tip_commit
                .as_ref()
                .and_then(|c| c.summary().map(str::to_string)),
            authors,
            base: base.clone(),
            base_ahead,
            base_behind,
            merge_state,
            merged_into,
            merge_checking,
            upstream,
            upstream_gone,
            ahead,
            behind,
            checked_out_at: checkout.map(|c| c.0.clone()),
            dirty: checkout.map(|c| c.1),
            stashes: stashes.get(&name).copied().unwrap_or(0),
            created_time: created_time(repo, &name),
            remote_only: false,
            name,
        });
    }

    // Remote branches nobody has a local copy of (by tracking or by name).
    let tracked: std::collections::HashSet<String> =
        out.iter().filter_map(|s| s.upstream.clone()).collect();
    let local_names: std::collections::HashSet<String> =
        out.iter().map(|s| s.name.clone()).collect();
    for branch in super::branch::branches(repo, BranchType::Remote)? {
        let Some(name) = branch.name()?.map(str::to_string) else {
            continue;
        };
        let short = name.split_once('/').map(|(_, b)| b).unwrap_or(&name);
        if short == "HEAD" || tracked.contains(&name) || local_names.contains(short) {
            continue;
        }
        let tip = branch.get().target();
        let tip_commit = tip.and_then(|oid| repo.find_commit(oid).ok());
        let (base_ahead, base_behind) = match (tip, base_oid) {
            (Some(a), Some(b)) => match ahead_behind(repo, a, b) {
                Some((x, y)) => (Some(x), Some(y)),
                None => (None, None),
            },
            _ => (None, None),
        };
        let (merge_state, merged_into) = match tip {
            Some(t) if !merge_targets.is_empty() => {
                match merge_state(repo, t, &merge_targets, pending) {
                    Some((MergeState::Checking, _)) => (None, None),
                    Some((state, into)) => (Some(state), Some(into)),
                    None => (Some(MergeState::NotMerged), None),
                }
            }
            _ => (None, None),
        };
        let merge_checking = merge_state.is_none() && tip.is_some() && !merge_targets.is_empty();
        out.push(BranchStats {
            is_head: false,
            last_commit_time: tip_commit.as_ref().map(|c| c.time().seconds()),
            last_commit_author: tip_commit
                .as_ref()
                .and_then(|c| c.author().name().map(str::to_string)),
            last_commit_summary: tip_commit
                .as_ref()
                .and_then(|c| c.summary().map(str::to_string)),
            authors: tip
                .map(|t| match base_oid {
                    Some(b) if base_ahead == Some(0) => {
                        merged_authors(repo, None, t, b).unwrap_or_default()
                    }
                    b => top_authors(repo, t, b),
                })
                .unwrap_or_default(),
            base: base.clone(),
            base_ahead,
            base_behind,
            merge_state,
            merged_into,
            merge_checking,
            upstream: Some(name.clone()),
            upstream_gone: false,
            ahead: None,
            behind: None,
            checked_out_at: None,
            dirty: None,
            stashes: 0,
            created_time: None,
            remote_only: true,
            name,
        });
    }
    // Most recently committed first.
    out.sort_by_key(|s| std::cmp::Reverse(s.last_commit_time));
    Ok(out)
}

/// The refs a branch counts as merged into: the base and, since merges
/// usually land on the remote first, its copy there too (`origin/main`).
fn merge_targets(repo: &Repository, base: Option<&str>) -> Vec<(String, Oid)> {
    base.and_then(|b| repo.find_branch(b, BranchType::Local).ok())
        .map(|b| {
            let mut targets = Vec::new();
            if let (Some(name), Some(oid)) = (b.name().ok().flatten(), b.get().target()) {
                targets.push((name.to_string(), oid));
            }
            if let Ok(up) = b.upstream() {
                if let (Some(name), Some(oid)) = (up.name().ok().flatten(), up.get().target()) {
                    if !targets.iter().any(|t| t.1 == oid) {
                        targets.push((name.to_string(), oid));
                    }
                }
            }
            targets
        })
        .unwrap_or_default()
}

/// The current branch once its remote branch is gone (an upstream is set,
/// but the remote no longer has it — usually deleted after its pull request
/// was merged).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GoneUpstream {
    /// The remote branch it tracked is gone.
    pub gone: bool,
    /// Where its changes were found, when they're all in the base already
    /// (`main` or `origin/main`), by a merge, squash or rebase.
    pub merged_into: Option<String>,
    /// The base branch (local), when `merged_into` is set.
    pub base: Option<String>,
}

/// Whether the current branch's remote branch is gone and, if it is, whether
/// its work is already in the base. The content check runs only then (and
/// is remembered), so ordinary status reads stay quick.
pub(crate) fn gone_upstream(repo: &Repository) -> GoneUpstream {
    let none = GoneUpstream::default();
    let Ok(head) = repo.head() else { return none };
    if !head.is_branch() {
        return none;
    }
    let (Some(name), Some(tip)) = (head.shorthand().map(str::to_string), head.target()) else {
        return none;
    };
    let Ok(branch) = repo.find_branch(&name, BranchType::Local) else {
        return none;
    };
    if branch.upstream().is_ok() {
        return none;
    }
    let configured = repo
        .config()
        .and_then(|c| c.get_string(&format!("branch.{name}.merge")))
        .is_ok();
    if !configured {
        return none;
    }
    let base = base_branch(repo).filter(|b| *b != name);
    let targets = merge_targets(repo, base.as_deref());
    let merged_into = match merge_state(repo, tip, &targets, &mut None) {
        Some((MergeState::Merged | MergeState::Squashed, into)) => Some(into),
        _ => None,
    };
    GoneUpstream {
        gone: true,
        base: merged_into.as_ref().and(base),
        merged_into,
    }
}

/// The branch others are measured against: the remote's default branch when
/// known (`origin/HEAD`), else a local `main` / `master` / `develop` / `trunk`.
pub(crate) fn base_branch(repo: &Repository) -> Option<String> {
    let exists = |n: &str| repo.find_branch(n, BranchType::Local).is_ok();
    if let Ok(r) = repo.find_reference("refs/remotes/origin/HEAD") {
        if let Some(target) = r.symbolic_target() {
            if let Some(short) = target.strip_prefix("refs/remotes/origin/") {
                if exists(short) {
                    return Some(short.to_string());
                }
            }
        }
    }
    ["main", "master", "develop", "trunk"]
        .into_iter()
        .find(|n| exists(n))
        .map(str::to_string)
}

/// Authors of the commits reachable from `tip` but not from `hide`, by count.
fn top_authors(repo: &Repository, tip: Oid, hide: Option<Oid>) -> Vec<AuthorCount> {
    AUTHORS.get_or((tip, hide), || count_authors(repo, tip, hide))
}

/// Authors of a branch whose tip is already in the base (`tip` reachable
/// from `base`), so it has no commits of its own any more: those it had
/// before it was merged. A merge commit on the base's first-parent line
/// marks exactly where they start (what its first parent didn't have); for a
/// fast-forward, the local branch's reflog says where it was created.
/// None when neither can tell (a remote branch fast-forwarded, a branch never
/// committed to).
fn merged_authors(
    repo: &Repository,
    local: Option<&str>,
    tip: Oid,
    base: Oid,
) -> Option<Vec<AuthorCount>> {
    let from = MERGED_FROM
        .get_or((tip, base), || merged_from(repo, tip, base))
        .or_else(|| local.and_then(|name| created_from(repo, name, tip)))?;
    let authors = top_authors(repo, tip, Some(from));
    (!authors.is_empty()).then_some(authors)
}

/// The first parent of the merge commit on `base`'s first-parent line that
/// brought `tip` in. None if `tip` is on that line itself (fast-forward or
/// committed straight to the base) or the merge is too far back.
fn merged_from(repo: &Repository, tip: Oid, base: Oid) -> Option<Oid> {
    let mut line = Vec::new();
    let mut at = repo.find_commit(base).ok();
    while let Some(c) = at {
        line.push(c.id());
        if line.len() >= MERGE_SEARCH_LIMIT {
            break;
        }
        at = c.parent(0).ok();
    }
    let contains = |oid: Oid| oid == tip || repo.graph_descendant_of(oid, tip).unwrap_or(false);
    // Newest first, and once a commit has `tip` every newer one does: find
    // the oldest that has it.
    if !contains(line[0]) || contains(*line.last()?) {
        return None;
    }
    let (mut has, mut lacks) = (0, line.len() - 1);
    while lacks - has > 1 {
        let mid = (has + lacks) / 2;
        if contains(line[mid]) {
            has = mid;
        } else {
            lacks = mid;
        }
    }
    (line[has] != tip).then_some(line[lacks])
}

/// Where the local branch `name` was created, from the oldest entry of its
/// reflog, if that's behind `tip`.
fn created_from(repo: &Repository, name: &str, tip: Oid) -> Option<Oid> {
    let reflog = repo.reflog(&format!("refs/heads/{name}")).ok()?;
    let start = reflog.get(reflog.len().checked_sub(1)?)?.id_new();
    (start != tip && repo.graph_descendant_of(tip, start).unwrap_or(false)).then_some(start)
}

fn count_authors(repo: &Repository, tip: Oid, hide: Option<Oid>) -> Vec<AuthorCount> {
    // Order doesn't matter for counting, and an unsorted walk is lazy (a
    // sorted one reads the whole history first — the base branch has no
    // `hide`).
    let Ok(mut walk) = repo.revwalk() else {
        return Vec::new();
    };
    if walk.push(tip).is_err() {
        return Vec::new();
    }
    if let Some(h) = hide {
        let _ = walk.hide(h);
    }
    let mut counts: HashMap<String, usize> = HashMap::new();
    for oid in walk.take(AUTHOR_WALK_LIMIT).flatten() {
        if let Ok(c) = repo.find_commit(oid) {
            let name = c.author().name().unwrap_or("Unknown").to_string();
            *counts.entry(name).or_default() += 1;
        }
    }
    let mut authors: Vec<AuthorCount> = counts
        .into_iter()
        .map(|(name, commits)| AuthorCount { name, commits })
        .collect();
    authors.sort_by(|a, b| b.commits.cmp(&a.commits).then_with(|| a.name.cmp(&b.name)));
    authors.truncate(TOP_AUTHORS);
    authors
}

/// Whether the local branch `name` has never had a commit of its own: its
/// reflog holds only its creation, it still points where it was created, and
/// it doesn't track a remote branch (one created from `origin/feature` got
/// its commits there). Without a reflog, it can't tell: no.
fn never_committed(repo: &Repository, name: &str, tip: Oid, upstream: &Option<String>) -> bool {
    if upstream.is_some() {
        return false;
    }
    let tracks = repo
        .config()
        .and_then(|c| c.get_string(&format!("branch.{name}.merge")))
        .is_ok();
    if tracks {
        return false;
    }
    let Ok(reflog) = repo.reflog(&format!("refs/heads/{name}")) else {
        return false;
    };
    reflog.len() == 1 && reflog.get(0).map(|e| e.id_new()) == Some(tip)
}

/// Whether everything on `tip` is already in one of `targets`, and which.
/// Tries, per target: ancestry (normal merge), then two content checks that
/// also catch squash and rebase merges — merging the branch in would change
/// nothing, or its changes match commits on the target by patch id.
/// With `pending`, content checks not yet done aren't done here: they're
/// added to it and the answer is `Checking`.
fn merge_state(
    repo: &Repository,
    tip: Oid,
    targets: &[(String, Oid)],
    pending: &mut Option<Vec<(Oid, Oid)>>,
) -> Option<(MergeState, String)> {
    for (name, target) in targets {
        if tip == *target || repo.graph_descendant_of(*target, tip).unwrap_or(false) {
            return Some((MergeState::Merged, name.clone()));
        }
    }
    let mut unknown = false;
    for (name, target) in targets {
        let merged = match pending {
            Some(list) => match CONTENT_MERGED.get(&(tip, *target)) {
                Some(m) => m,
                None => {
                    list.push((tip, *target));
                    unknown = true;
                    continue;
                }
            },
            None => CONTENT_MERGED.get_or((tip, *target), || {
                content_merged(repo, tip, *target).unwrap_or(false)
            }),
        };
        if merged {
            return Some((MergeState::Squashed, name.clone()));
        }
    }
    unknown.then(|| (MergeState::Checking, String::new()))
}

fn content_merged(repo: &Repository, tip: Oid, target: Oid) -> Result<bool, git2::Error> {
    let fork = repo.merge_base(tip, target)?;
    let fork_tree = repo.find_commit(fork)?.tree()?;
    let tip_tree = repo.find_commit(tip)?.tree()?;
    let target_tree = repo.find_commit(target)?.tree()?;

    // 1. Merging the branch into the target would change nothing.
    let mut index = repo.merge_trees(&fork_tree, &target_tree, &tip_tree, None)?;
    if !index.has_conflicts() && index.write_tree_to(repo)? == target_tree.id() {
        return Ok(true);
    }

    // 2. Patch ids: the branch's whole change (a squash) or each of its
    //    commits (a rebase) appears on the target since the fork point. This
    //    catches merges the target has edited further since.
    let mut on_target = std::collections::HashSet::new();
    for oid in walk(repo, target, fork)? {
        if let Some(id) = patch_id(repo, oid) {
            on_target.insert(id);
        }
    }
    if on_target.is_empty() {
        return Ok(false);
    }
    let squash = repo.diff_tree_to_tree(Some(&fork_tree), Some(&tip_tree), None)?;
    if on_target.contains(&squash.patchid(None)?) {
        return Ok(true);
    }
    let mut any = false;
    for oid in walk(repo, tip, fork)? {
        match patch_id(repo, oid) {
            Some(id) if on_target.contains(&id) => any = true,
            // Merge commits carry no patch of their own; skip them.
            None => {}
            Some(_) => return Ok(false),
        }
    }
    Ok(any)
}

/// Commits reachable from `from` but not `hide`, newest first, capped.
fn walk(repo: &Repository, from: Oid, hide: Oid) -> Result<Vec<Oid>, git2::Error> {
    let mut w = repo.revwalk()?;
    w.set_sorting(Sort::TIME)?;
    w.push(from)?;
    w.hide(hide)?;
    Ok(w.take(PATCH_WALK_LIMIT).flatten().collect())
}

/// A single-parent commit's patch id (memoised across runs).
fn patch_id(repo: &Repository, oid: Oid) -> Option<Oid> {
    PATCH_IDS.get_or(oid, || {
        let commit = repo.find_commit(oid).ok()?;
        if commit.parent_count() != 1 {
            return None;
        }
        let parent = commit.parent(0).ok()?.tree().ok()?;
        let tree = commit.tree().ok()?;
        let diff = repo
            .diff_tree_to_tree(Some(&parent), Some(&tree), None)
            .ok()?;
        diff.patchid(None).ok()
    })
}

/// Stash counts per branch, parsed from the stash messages git writes:
/// `WIP on <branch>: …` and `On <branch>: …`.
fn stash_branches(repo: &Repository) -> HashMap<String, usize> {
    let mut counts = HashMap::new();
    let Ok(reflog) = repo.reflog("refs/stash") else {
        return counts;
    };
    for entry in reflog.iter() {
        if let Some(branch) = entry.message().and_then(stash_branch) {
            *counts.entry(branch.to_string()).or_default() += 1;
        }
    }
    counts
}

pub(crate) fn stash_branch(message: &str) -> Option<&str> {
    let rest = message
        .strip_prefix("WIP on ")
        .or_else(|| message.strip_prefix("On "))?;
    let branch = rest.split(':').next()?;
    (!branch.is_empty() && branch != "(no branch)").then_some(branch)
}

/// Where each branch is checked out — this repo's working tree and any linked
/// worktrees — and whether that checkout has uncommitted changes.
pub(crate) fn checkouts(repo: &Repository) -> HashMap<String, (String, bool)> {
    checkouts_with(repo, is_dirty)
}

/// Where each branch is checked out, without the (costly) dirty check.
pub(crate) fn checkout_paths(repo: &Repository) -> HashMap<String, String> {
    checkouts_with(repo, |_| false)
        .into_iter()
        .map(|(name, (path, _))| (name, path))
        .collect()
}

fn checkouts_with(
    repo: &Repository,
    dirty: impl Fn(&Repository) -> bool,
) -> HashMap<String, (String, bool)> {
    let mut out = HashMap::new();
    let mut add = |r: &Repository| {
        let Ok(head) = r.head() else { return };
        if !head.is_branch() {
            return;
        }
        let (Some(name), Some(dir)) = (head.shorthand(), r.workdir()) else {
            return;
        };
        out.insert(
            name.to_string(),
            (dir.to_string_lossy().into_owned(), dirty(r)),
        );
    };
    add(repo);
    if let Ok(names) = repo.worktrees() {
        for name in names.iter().flatten() {
            if let Ok(wt) = repo.find_worktree(name) {
                if let Ok(r) = Repository::open_from_worktree(&wt) {
                    add(&r);
                }
            }
        }
    }
    out
}

fn is_dirty(repo: &Repository) -> bool {
    let mut opts = StatusOptions::new();
    opts.include_untracked(true).include_ignored(false);
    repo.statuses(Some(&mut opts))
        .map(|s| !s.is_empty())
        .unwrap_or(false)
}

/// The oldest reflog entry's time (the reflog is newest first).
fn created_time(repo: &Repository, name: &str) -> Option<i64> {
    let reflog = repo.reflog(&format!("refs/heads/{name}")).ok()?;
    let len = reflog.len();
    if len == 0 {
        return None;
    }
    reflog.get(len - 1).map(|e| e.committer().when().seconds())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::branch::{checkout_branch, create_branch};
    use crate::git::test_support::{commit_file, init_repo, write_file};

    fn find<'a>(stats: &'a [BranchStats], name: &str) -> &'a BranchStats {
        stats.iter().find(|s| s.name == name).unwrap()
    }

    /// Commit `files` on top of `parent` without moving HEAD.
    fn commit_on(repo: &Repository, parent: Oid, files: &[(&str, &str)], msg: &str) -> Oid {
        let parent = repo.find_commit(parent).unwrap();
        let mut builder = repo.treebuilder(Some(&parent.tree().unwrap())).unwrap();
        for (path, contents) in files {
            let blob = repo.blob(contents.as_bytes()).unwrap();
            builder.insert(path, blob, 0o100644).unwrap();
        }
        let tree = repo.find_tree(builder.write().unwrap()).unwrap();
        let sig = crate::git::test_support::sig();
        repo.commit(None, &sig, &sig, msg, &tree, &[&parent])
            .unwrap()
    }

    /// A commit by `author` with `parents` (the first parent's tree plus `file`).
    fn commit_by(repo: &Repository, parents: &[Oid], author: &str, file: &str) -> Oid {
        let parents: Vec<_> = parents
            .iter()
            .map(|p| repo.find_commit(*p).unwrap())
            .collect();
        let mut builder = repo.treebuilder(Some(&parents[0].tree().unwrap())).unwrap();
        let blob = repo.blob(file.as_bytes()).unwrap();
        builder.insert(file, blob, 0o100644).unwrap();
        let tree = repo.find_tree(builder.write().unwrap()).unwrap();
        let sig = git2::Signature::now(author, "a@example.com").unwrap();
        let refs: Vec<_> = parents.iter().collect();
        repo.commit(None, &sig, &sig, file, &tree, &refs).unwrap()
    }

    fn names(authors: Option<Vec<AuthorCount>>) -> Vec<(String, usize)> {
        authors
            .unwrap_or_default()
            .into_iter()
            .map(|a| (a.name, a.commits))
            .collect()
    }

    #[test]
    fn a_branch_merged_with_a_merge_commit_keeps_its_authors() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let root: Oid = commit_file(&repo, "a", "1\n", "init").parse().unwrap();
        let f1 = commit_by(&repo, &[root], "Grace", "f1");
        let f2 = commit_by(&repo, &[f1], "Grace", "f2");
        let feature = commit_by(&repo, &[f2], "Linus", "f3");
        let m1 = commit_by(&repo, &[root], "Tom", "m1");
        let merge = commit_by(&repo, &[m1, feature], "Tom", "merge");
        let later = commit_by(&repo, &[merge], "Tom", "later");
        assert_eq!(
            names(merged_authors(&repo, None, feature, later)),
            vec![("Grace".to_string(), 2), ("Linus".to_string(), 1)]
        );
    }

    #[test]
    fn a_fast_forwarded_branch_finds_its_authors_from_the_reflog() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let root: Oid = commit_file(&repo, "a", "1\n", "init").parse().unwrap();
        create_branch(&repo, "feature", None).unwrap();
        create_branch(&repo, "fresh", None).unwrap();
        let tip = commit_by(&repo, &[root], "Grace", "f1");
        repo.reference("refs/heads/feature", tip, true, "commit")
            .unwrap();
        let later = commit_by(&repo, &[tip], "Tom", "later");
        assert_eq!(
            names(merged_authors(&repo, Some("feature"), tip, later)),
            vec![("Grace".to_string(), 1)]
        );
        // A remote branch has no reflog, and a new branch no commits: nobody.
        assert!(merged_authors(&repo, None, tip, later).is_none());
        assert!(merged_authors(&repo, Some("fresh"), root, later).is_none());
    }

    fn state_of(repo: &Repository, branch: Oid, base: Oid) -> MergeState {
        let targets = vec![("main".to_string(), base)];
        merge_state(repo, branch, &targets, &mut None)
            .map(|s| s.0)
            .unwrap_or(MergeState::NotMerged)
    }

    #[test]
    fn detects_normal_squash_and_unmerged_branches() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let root: Oid = commit_file(&repo, "a", "1\n", "init").parse().unwrap();

        // A feature branch with two commits.
        let f1 = commit_on(&repo, root, &[("b", "feature\n")], "f1");
        let feature = commit_on(&repo, f1, &[("c", "more\n")], "f2");

        // Normal merge: main fast-forwards to the branch.
        assert_eq!(state_of(&repo, feature, feature), MergeState::Merged);

        // Squash merge: one commit on main with the same changes, then main
        // moves on (even touching the same file afterwards).
        let other = commit_on(&repo, root, &[("z", "unrelated\n")], "other work");
        let squashed = commit_on(
            &repo,
            other,
            &[("b", "feature\n"), ("c", "more\n")],
            "squash",
        );
        assert_eq!(state_of(&repo, feature, squashed), MergeState::Squashed);
        let later = commit_on(&repo, squashed, &[("b", "feature, edited since\n")], "edit");
        assert_eq!(state_of(&repo, feature, later), MergeState::Squashed);

        // Not merged: main only has part of the work.
        let partial = commit_on(&repo, other, &[("b", "feature\n")], "half");
        assert_eq!(state_of(&repo, feature, partial), MergeState::NotMerged);
    }

    #[test]
    fn a_new_branch_with_no_commits_is_new_not_merged() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let root: Oid = commit_file(&repo, "a", "1\n", "init").parse().unwrap();
        let head = repo.find_commit(root).unwrap();
        repo.branch("fresh", &head, false).unwrap();
        assert!(never_committed(&repo, "fresh", root, &None));

        // One that had commits, merged by fast-forward: merged, not new.
        repo.branch("done", &head, false).unwrap();
        let work = commit_on(&repo, root, &[("b", "work\n")], "work");
        let mut done = repo.find_reference("refs/heads/done").unwrap();
        done = done.set_target(work, "commit: work").unwrap();
        assert!(!never_committed(&repo, "done", work, &None));
        drop(done);

        // One tracking a remote branch: its commits were made there.
        assert!(!never_committed(
            &repo,
            "fresh",
            root,
            &Some("origin/fresh".into())
        ));
        // Moved since it was created (e.g. reset): not new either.
        assert!(!never_committed(&repo, "fresh", work, &None));
        // No reflog (unknown branch): can't tell, so no.
        assert!(!never_committed(&repo, "nope", root, &None));
    }

    #[test]
    fn lists_remote_branches_without_a_local_copy() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let root: Oid = commit_file(&repo, "a", "1\n", "init").parse().unwrap();
        let theirs = commit_on(&repo, root, &[("g", "gift\n")], "gift cards");
        repo.remote("origin", "https://example.com/r.git").unwrap();
        repo.reference("refs/remotes/origin/gift-cards", theirs, true, "t")
            .unwrap();
        // A remote branch that has a local copy of the same name is not listed.
        create_branch(&repo, "release", None).unwrap();
        repo.reference("refs/remotes/origin/release", root, true, "t")
            .unwrap();

        let stats = branch_stats(&repo).unwrap();
        let gift = find(&stats, "origin/gift-cards");
        assert!(gift.remote_only);
        assert_eq!(gift.last_commit_summary.as_deref(), Some("gift cards"));
        assert!(!stats.iter().any(|s| s.name == "origin/release"));
        assert!(!find(&stats, "release").remote_only);
    }

    #[test]
    fn a_squash_merged_branch_deleted_on_the_remote_is_done_with() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let root: Oid = commit_file(&repo, "a", "1\n", "init").parse().unwrap();
        let base = repo.head().unwrap().shorthand().unwrap().to_string();
        let base_ref = format!("refs/heads/{base}");

        // A feature branch with two commits, pushed and tracking origin.
        create_branch(&repo, "feature", None).unwrap();
        checkout_branch(&repo, "feature").unwrap();
        commit_file(&repo, "b", "feature\n", "f1");
        let tip: Oid = commit_file(&repo, "c", "more\n", "f2").parse().unwrap();
        repo.remote("origin", "https://example.com/r.git").unwrap();
        repo.reference("refs/remotes/origin/feature", tip, true, "push")
            .unwrap();
        repo.find_branch("feature", BranchType::Local)
            .unwrap()
            .set_upstream(Some("origin/feature"))
            .unwrap();
        assert_eq!(gone_upstream(&repo), GoneUpstream::default());

        // The remote deletes it before its work is merged: gone, not merged.
        repo.find_reference("refs/remotes/origin/feature")
            .unwrap()
            .delete()
            .unwrap();
        assert_eq!(
            gone_upstream(&repo),
            GoneUpstream {
                gone: true,
                merged_into: None,
                base: None,
            }
        );

        // Squash-merged into the base (as one new commit), then the base
        // moves on: gone, and done with.
        let squashed = commit_on(
            &repo,
            root,
            &[("b", "feature\n"), ("c", "more\n")],
            "squash",
        );
        let later = commit_on(&repo, squashed, &[("z", "later\n")], "later");
        repo.reference(&base_ref, later, true, "merge").unwrap();
        assert_eq!(
            gone_upstream(&repo),
            GoneUpstream {
                gone: true,
                merged_into: Some(base.clone()),
                base: Some(base.clone()),
            }
        );

        // A branch that never tracked a remote is not "gone".
        checkout_branch(&repo, &base).unwrap();
        assert_eq!(gone_upstream(&repo), GoneUpstream::default());
    }

    #[test]
    fn parses_stash_messages() {
        assert_eq!(stash_branch("WIP on main: abc123 msg"), Some("main"));
        assert_eq!(stash_branch("On feature/x: my stash"), Some("feature/x"));
        assert_eq!(stash_branch("WIP on (no branch): abc"), None);
        assert_eq!(stash_branch("something else"), None);
    }

    #[test]
    fn reports_divergence_authors_and_checkout() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a", "1", "init");
        let base = repo.head().unwrap().shorthand().unwrap().to_string();
        // Make sure there's a recognised base branch name.
        if base != "main" && base != "master" {
            repo.branch(
                "main",
                &repo.head().unwrap().peel_to_commit().unwrap(),
                false,
            )
            .unwrap();
        }
        create_branch(&repo, "feature", None).unwrap();
        checkout_branch(&repo, "feature").unwrap();
        commit_file(&repo, "b", "2", "feature work");
        commit_file(&repo, "c", "3", "more work");
        write_file(repo.workdir().unwrap(), "d", "dirty");

        let stats = branch_stats(&repo).unwrap();
        let feature = find(&stats, "feature");
        assert!(feature.is_head);
        assert_eq!(feature.base_ahead, Some(2));
        assert_eq!(feature.base_behind, Some(0));
        assert_eq!(
            feature.authors,
            vec![AuthorCount {
                name: "Tester".into(),
                commits: 2
            }]
        );
        assert_eq!(feature.last_commit_summary.as_deref(), Some("more work"));
        assert_eq!(feature.dirty, Some(true));
        assert!(feature.upstream.is_none());
        assert!(!feature.upstream_gone);

        let other = stats.iter().find(|s| s.name != "feature").unwrap();
        assert_eq!(other.dirty, None);
        assert!(other.checked_out_at.is_none());
    }
}
