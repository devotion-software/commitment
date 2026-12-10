import { describe, it, expect } from 'vitest';
import type { CommitGraph, GraphCommit, RefLabel } from '$lib/types';
import { graphChains, mergedBranchName } from './graphBranches';

const commit = (
  oid: string,
  parents: string[],
  refs: RefLabel[] = [],
  column = 0,
  summary = oid,
): GraphCommit => ({
  oid,
  shortOid: oid,
  summary,
  author: 'a',
  authorEmail: 'a@x',
  timestamp: 0,
  parents,
  column,
  refs,
});

/** Each commit's chain label, and each edge's. */
function named(graph: CommitGraph, base: string | null = 'main') {
  const { commitChain, edgeChain, labels } = graphChains(graph, base);
  return {
    commits: Object.fromEntries([...commitChain].map(([oid, id]) => [oid, labels[id]])),
    edges: edgeChain.map((id) => labels[id]),
  };
}

// m3 merges f2 into main; f2–f1 were on feature; m1 is the shared base.
const commits = [
  commit('m3', ['m2', 'f2'], [{ name: 'main', kind: 'localBranch' }]),
  commit('f2', ['f1'], [{ name: 'feature', kind: 'localBranch' }], 1),
  commit('m2', ['m1']),
  commit('f1', ['m1'], [], 1),
  commit('m1', []),
];
const graph: CommitGraph = {
  commits,
  columns: 2,
  edges: [
    { fromRow: 0, fromColumn: 0, toRow: 2, toColumn: 0 }, // m3 → m2
    { fromRow: 0, fromColumn: 0, toRow: 1, toColumn: 1 }, // m3 → f2 (merge)
    { fromRow: 1, fromColumn: 1, toRow: 3, toColumn: 1 }, // f2 → f1
    { fromRow: 2, fromColumn: 0, toRow: 4, toColumn: 0 }, // m2 → m1
    { fromRow: 3, fromColumn: 1, toRow: 4, toColumn: 0 }, // f1 → m1 (fork)
  ],
};

describe('graphChains', () => {
  it('gives main its first-parent line and the feature branch only its own commits', () => {
    expect(named(graph).commits).toEqual({
      m3: 'main',
      m2: 'main',
      m1: 'main',
      f2: 'feature',
      f1: 'feature',
    });
  });

  it("labels the merge line and the fork line with the feature branch, main's with main", () => {
    expect(named(graph).edges).toEqual(['main', 'feature', 'feature', 'main', 'feature']);
  });

  it('skips a remote branch that has a local copy', () => {
    const g: CommitGraph = {
      commits: [
        commit(
          'a',
          [],
          [
            { name: 'origin/main', kind: 'remoteBranch' },
            { name: 'main', kind: 'localBranch' },
          ],
        ),
      ],
      edges: [],
      columns: 1,
    };
    expect(named(g).commits).toEqual({ a: 'main' });
  });

  it('gives a merged, deleted branch its own line, named from the merge', () => {
    // m2 merged x2–x1 (no branch left), from GitHub.
    const g: CommitGraph = {
      commits: [
        commit(
          'm2',
          ['m1', 'x2'],
          [{ name: 'main', kind: 'localBranch' }],
          0,
          'Merge pull request #7 from me/fix/limits',
        ),
        commit('x2', ['x1'], [], 1),
        commit('x1', ['m1'], [], 1),
        commit('m1', []),
      ],
      edges: [
        { fromRow: 0, fromColumn: 0, toRow: 3, toColumn: 0 },
        { fromRow: 0, fromColumn: 0, toRow: 1, toColumn: 1 },
        { fromRow: 1, fromColumn: 1, toRow: 2, toColumn: 1 },
        { fromRow: 2, fromColumn: 1, toRow: 3, toColumn: 0 },
      ],
      columns: 2,
    };
    const n = named(g);
    expect(n.commits).toEqual({
      m2: 'main',
      m1: 'main',
      x2: 'fix/limits (merged)',
      x1: 'fix/limits (merged)',
    });
    // Every line can be hovered, and none of the merged branch's is main's.
    expect(n.edges).toEqual([
      'main',
      'fix/limits (merged)',
      'fix/limits (merged)',
      'fix/limits (merged)',
    ]);
  });

  it("falls back to the branch it was merged into when the message doesn't say", () => {
    const g: CommitGraph = {
      commits: [
        commit('m2', ['m1', 'x1'], [{ name: 'main', kind: 'localBranch' }], 0, 'Squash things'),
        commit('x1', ['m1'], [], 1),
        commit('m1', []),
      ],
      edges: [],
      columns: 2,
    };
    expect(named(g).commits.x1).toBe('Branch merged into main');
  });
});

describe('mergedBranchName', () => {
  it('reads GitHub, git, GitLab and Bitbucket merge messages', () => {
    expect(mergedBranchName('Merge pull request #12 from acme/feature/login')).toBe(
      'feature/login',
    );
    expect(mergedBranchName("Merge branch 'feature/x'")).toBe('feature/x');
    expect(mergedBranchName("Merge branch 'feature/x' into 'main'")).toBe('feature/x');
    expect(mergedBranchName("Merge remote-tracking branch 'origin/fix'")).toBe('fix');
    expect(mergedBranchName('Merged in bugfix/y (pull request #3)')).toBe('bugfix/y');
    expect(mergedBranchName('Fix the thing')).toBeNull();
  });
});
