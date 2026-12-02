//! Which branch each line of the History graph belongs to, for hover labels.
//! Each branch claims its first-parent chain, starting from its tip; the
//! base branch (main) claims first so feature branches only own the commits
//! that are theirs, then the checked-out branch, other local branches, and
//! finally remote branches with no local copy.

import type { CommitGraph, GraphCommit } from '$lib/types';

function tipsInOrder(commits: GraphCommit[], base: string | null): string[][] {
  const local = new Set<string>();
  for (const c of commits) for (const r of c.refs) if (r.kind === 'localBranch') local.add(r.name);
  const ranked: { rank: number; row: number; name: string; oid: string }[] = [];
  commits.forEach((c, row) => {
    const isHead = c.refs.some((r) => r.kind === 'head');
    for (const r of c.refs) {
      if (r.kind === 'localBranch') {
        const rank = r.name === base ? 0 : isHead ? 1 : 2;
        ranked.push({ rank, row, name: r.name, oid: c.oid });
      } else if (r.kind === 'remoteBranch') {
        const slash = r.name.indexOf('/');
        const short = slash < 0 ? r.name : r.name.slice(slash + 1);
        if (short === 'HEAD' || local.has(short)) continue;
        ranked.push({ rank: short === base ? 0 : 3, row, name: r.name, oid: c.oid });
      }
    }
  });
  ranked.sort((a, b) => a.rank - b.rank || a.row - b.row);
  return ranked.map((t) => [t.name, t.oid]);
}

/** Commit oid → the branch whose first-parent line it's on. */
export function commitBranches(commits: GraphCommit[], base: string | null): Map<string, string> {
  const byOid = new Map(commits.map((c) => [c.oid, c]));
  const owner = new Map<string, string>();
  for (const [name, tip] of tipsInOrder(commits, base)) {
    let c = byOid.get(tip);
    while (c && !owner.has(c.oid)) {
      owner.set(c.oid, name);
      c = c.parents[0] ? byOid.get(c.parents[0]) : undefined;
    }
  }
  return owner;
}

/** One label per graph edge (same order as `graph.edges`): a first-parent
 *  line carries its child's branch; a merge line carries the merged-in
 *  branch. Null when the commit isn't on any known branch. */
export function edgeBranches(graph: CommitGraph, base: string | null): (string | null)[] {
  const owner = commitBranches(graph.commits, base);
  return graph.edges.map((e) => {
    const child = graph.commits[e.fromRow];
    const parent = graph.commits[e.toRow];
    if (!child) return null;
    const firstParent = !parent || child.parents[0] === parent.oid;
    const branch = firstParent ? owner.get(child.oid) : owner.get(parent.oid);
    return branch ?? owner.get(child.oid) ?? null;
  });
}
