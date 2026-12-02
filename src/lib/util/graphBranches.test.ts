import { describe, it, expect } from 'vitest';
import type { CommitGraph, GraphCommit, RefLabel } from '$lib/types';
import { commitBranches, edgeBranches } from './graphBranches';

const commit = (
  oid: string,
  parents: string[],
  refs: RefLabel[] = [],
  column = 0,
): GraphCommit => ({
  oid,
  shortOid: oid,
  summary: oid,
  author: 'a',
  authorEmail: 'a@x',
  timestamp: 0,
  parents,
  column,
  refs,
});

// m3 merges f2 into main; f2–f1 were on feature; m1 is the shared base.
//   m3 (main)  ← merge of m2 + f2
//   f2 (feature)
//   m2
//   f1
//   m1
const commits = [
  commit('m3', ['m2', 'f2'], [{ name: 'main', kind: 'localBranch' }]),
  commit('f2', ['f1'], [{ name: 'feature', kind: 'localBranch' }], 1),
  commit('m2', ['m1']),
  commit('f1', ['m1'], [], 1),
  commit('m1', []),
];

describe('commitBranches', () => {
  it('gives main its first-parent line and the feature branch only its own commits', () => {
    const owner = commitBranches(commits, 'main');
    expect(Object.fromEntries(owner)).toEqual({
      m3: 'main',
      m2: 'main',
      m1: 'main',
      f2: 'feature',
      f1: 'feature',
    });
  });

  it('skips a remote branch that has a local copy', () => {
    const c = [
      commit(
        'a',
        [],
        [
          { name: 'origin/main', kind: 'remoteBranch' },
          { name: 'main', kind: 'localBranch' },
        ],
      ),
    ];
    expect(commitBranches(c, 'main').get('a')).toBe('main');
  });
});

describe('edgeBranches', () => {
  it('labels a merge line with the merged-in branch', () => {
    const graph: CommitGraph = {
      commits,
      columns: 2,
      edges: [
        { fromRow: 0, fromColumn: 0, toRow: 2, toColumn: 0 }, // m3 → m2
        { fromRow: 0, fromColumn: 0, toRow: 1, toColumn: 1 }, // m3 → f2 (merge)
        { fromRow: 1, fromColumn: 1, toRow: 3, toColumn: 1 }, // f2 → f1
        { fromRow: 3, fromColumn: 1, toRow: 4, toColumn: 0 }, // f1 → m1
      ],
    };
    expect(edgeBranches(graph, 'main')).toEqual(['main', 'feature', 'feature', 'feature']);
  });
});
