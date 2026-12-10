//! Which branch each line of the History graph belongs to, for hover labels.
//!
//! Every commit is on exactly one "chain": a run of first parents. Named
//! branches claim theirs first, starting from their tips — the base branch
//! (main) first so feature branches only own the commits that are theirs,
//! then the checked-out branch, other local branches, remote branches with no
//! local copy, and tags. Whatever is left (branches merged and then deleted)
//! forms chains of its own, named from the merge commit that brought them in.

import type { CommitGraph, GraphCommit } from '$lib/types';

function tipsInOrder(commits: GraphCommit[], base: string | null): [string, string][] {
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
      } else if (r.kind === 'tag') {
        ranked.push({ rank: 4, row, name: r.name, oid: c.oid });
      }
    }
  });
  ranked.sort((a, b) => a.rank - b.rank || a.row - b.row);
  return ranked.map((t) => [t.name, t.oid]);
}

/** The branch a merge commit's message says it merged, if it says. */
export function mergedBranchName(summary: string): string | null {
  const patterns = [
    /^Merge pull request #\d+ from [^/\s]+\/(\S+)/, // GitHub
    /^Merge remote-tracking branch '(?:[^/']+\/)?([^']+)'/,
    /^Merge branch '([^']+)'/, // git, GitLab
    /^Merge branch "([^"]+)"/,
    /^Merged in (\S+)/, // Bitbucket
  ];
  for (const re of patterns) {
    const m = summary.match(re);
    if (m) return m[1];
  }
  return null;
}

export interface GraphChains {
  /** Commit oid → its chain. */
  commitChain: Map<string, number>;
  /** One chain per graph edge (same order as `graph.edges`): a first-parent
   *  line is its child's chain (the line it forks off from included); a merge
   *  line is the merged-in chain. */
  edgeChain: number[];
  /** Each chain's name, for its hover label. */
  labels: string[];
}

export function graphChains(graph: CommitGraph, base: string | null): GraphChains {
  const { commits } = graph;
  const byOid = new Map(commits.map((c) => [c.oid, c]));
  const commitChain = new Map<string, number>();
  const labels: string[] = [];
  const tips: string[] = [];

  function claim(tip: string): number | null {
    if (commitChain.has(tip) || !byOid.has(tip)) return null;
    const id = labels.length;
    labels.push('');
    tips.push(tip);
    let c = byOid.get(tip);
    while (c && !commitChain.has(c.oid)) {
      commitChain.set(c.oid, id);
      c = c.parents[0] ? byOid.get(c.parents[0]) : undefined;
    }
    return id;
  }

  for (const [name, tip] of tipsInOrder(commits, base)) {
    const id = claim(tip);
    if (id !== null) labels[id] = name;
  }
  // The rest, newest first: branches that were merged and are gone.
  for (const c of commits) claim(c.oid);

  // Name an unnamed chain after the merge that brought it in.
  const mergedBy = new Map<string, GraphCommit>();
  for (const c of commits) for (const p of c.parents.slice(1)) mergedBy.set(p, c);
  tips.forEach((tip, id) => {
    if (labels[id]) return;
    const merge = mergedBy.get(tip);
    const name = merge && mergedBranchName(merge.summary);
    if (name) labels[id] = `${name} (merged)`;
    else if (merge) {
      const into = labels[commitChain.get(merge.oid) ?? -1];
      labels[id] = into ? `Branch merged into ${into}` : 'Merged branch';
    } else labels[id] = 'Unnamed branch';
  });

  const edgeChain = graph.edges.map((e) => {
    const child = commits[e.fromRow];
    const parent = commits[e.toRow];
    const firstParent = !parent || child.parents[0] === parent.oid;
    return commitChain.get(firstParent ? child.oid : parent.oid) ?? -1;
  });
  return { commitChain, edgeChain, labels };
}

/** Whether an edge follows its child's first parent (else it's a merge line). */
export function isFirstParentEdge(graph: CommitGraph, i: number): boolean {
  const e = graph.edges[i];
  const parent = graph.commits[e.toRow];
  return !parent || graph.commits[e.fromRow]?.parents[0] === parent.oid;
}
