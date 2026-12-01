/**
 * The full-size branch view (single panel mode): each local branch shows its
 * stats — last commit, authors, remote state, divergence from the base
 * branch, uncommitted changes, stashes and creation time.
 */
import { describe, it, expect, vi } from 'vitest';
import { render, screen, within } from '@testing-library/svelte';
import type { BranchInfo, BranchStats } from '$lib/types';
import Sidebar from '$lib/components/Sidebar.svelte';
import { RepoStore } from '$lib/stores/repo.svelte';
import { relTime } from '$lib/util/time';

const NOW = Math.floor(Date.now() / 1000);

function branch(shorthand: string, isHead = false): BranchInfo {
  return { name: shorthand, shorthand, isHead, isRemote: false, upstream: null, targetOid: 'x' };
}

function stats(over: Partial<BranchStats> & { name: string }): BranchStats {
  return {
    isHead: false,
    lastCommitTime: NOW - 3600,
    lastCommitAuthor: 'Ada',
    lastCommitSummary: 'Do a thing',
    authors: [],
    base: 'main',
    baseAhead: null,
    baseBehind: null,
    mergeState: null,
    mergedInto: null,
    upstream: null,
    upstreamGone: false,
    ahead: null,
    behind: null,
    checkedOutAt: null,
    dirty: null,
    stashes: 0,
    createdTime: null,
    ...over,
  };
}

function setup(detailed: boolean) {
  const repo = new RepoStore('/repo');
  repo.branches = [branch('main'), branch('feature', true)];
  repo.branchStats = [
    stats({ name: 'main', upstream: 'origin/main', ahead: 0, behind: 0 }),
    stats({
      name: 'feature',
      isHead: true,
      lastCommitSummary: 'Add the widget',
      authors: [
        { name: 'Ada', commits: 4 },
        { name: 'Grace', commits: 1 },
      ],
      baseAhead: 5,
      baseBehind: 2,
      upstream: 'origin/feature',
      ahead: 1,
      behind: 0,
      checkedOutAt: '/repo',
      dirty: true,
      stashes: 2,
      createdTime: NOW - 86400 * 3,
    }),
  ];
  const load = vi.spyOn(repo, 'loadBranchStats').mockResolvedValue();
  render(Sidebar, { props: { repo, detailed } });
  return { repo, load };
}

describe('detailed branch view', () => {
  it('shows each branch’s stats in columns', () => {
    setup(true);
    const list = screen.getByRole('listbox', { name: 'Local branches' });
    const row = within(list).getByRole('option', { name: /feature/ });
    expect(row).toHaveTextContent('Add the widget');
    expect(row).toHaveTextContent('Ada (4), Grace (1)');
    expect(row).toHaveTextContent('↑1'); // vs its remote
    expect(row).toHaveTextContent('↑5 ↓2'); // vs main
    expect(row).toHaveTextContent('Uncommitted');
    expect(row).toHaveTextContent('3d ago');

    const main = within(list).getByRole('option', { name: /^main/ });
    expect(main).toHaveTextContent('In sync');
    expect(main).toHaveTextContent('Base');
    expect(screen.getByText('vs main')).toBeInTheDocument();
  });

  it('stays compact in the side panel', () => {
    setup(false);
    expect(screen.queryByText('Add the widget')).not.toBeInTheDocument();
    expect(screen.queryByText('vs main')).not.toBeInTheDocument();
  });
});

describe('merge state', () => {
  function row(st: Partial<BranchStats>) {
    const repo = new RepoStore('/repo');
    repo.branches = [branch('main'), branch('old')];
    repo.branchStats = [stats({ name: 'main' }), stats({ name: 'old', ...st })];
    vi.spyOn(repo, 'loadBranchStats').mockResolvedValue();
    render(Sidebar, { props: { repo, detailed: true } });
    return within(screen.getByRole('listbox', { name: 'Local branches' })).getByRole('option', {
      name: /^old/,
    });
  }

  it('says a deleted remote branch was squash-merged', () => {
    const r = row({
      upstreamGone: true,
      mergeState: 'squashed',
      mergedInto: 'origin/main',
      baseAhead: 3,
      baseBehind: 9,
    });
    expect(r).toHaveTextContent('Gone · merged');
    expect(r).toHaveTextContent('Squash-merged');
  });

  it('warns when a deleted remote branch still has unmerged work', () => {
    const r = row({ upstreamGone: true, mergeState: 'notMerged', baseAhead: 2, baseBehind: 0 });
    expect(r).toHaveTextContent('Gone · not merged');
    expect(r).toHaveTextContent('↑2');
  });
});

describe('relTime', () => {
  it('formats seconds-ago compactly', () => {
    const now = 1_000_000 * 1000;
    expect(relTime(1_000_000 - 30, now)).toBe('just now');
    expect(relTime(1_000_000 - 120, now)).toBe('2m ago');
    expect(relTime(1_000_000 - 86400 * 2, now)).toBe('2d ago');
  });
});
