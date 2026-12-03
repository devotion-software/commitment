/**
 * The Changes view's "On <forge>" card (SPEC §3.7): Fetch when there's
 * nothing to pull, "↓ Pull N" when there is, and where the branch stands.
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, within } from '@testing-library/svelte';
import type { RepoStatus, StatusEntry } from '$lib/types';

vi.mock('$lib/commands/credentials', () => ({
  listAccounts: vi.fn().mockResolvedValue([]),
}));

import ChangesView from '$lib/components/ChangesView.svelte';
import { RepoStore } from '$lib/stores/repo.svelte';
import { __resetPanelsStore } from '$lib/stores/panels.svelte';

function setup(behind: number, unstaged: StatusEntry[] = []) {
  const repo = new RepoStore('/repo');
  repo.status = {
    branch: 'feature/checkout',
    upstream: 'origin/feature/checkout',
    ahead: 0,
    behind,
    detached: false,
    staged: [],
    unstaged,
  } as RepoStatus;
  repo.remotes = [{ name: 'origin', url: 'git@github.com:acme/web.git' }];
  repo.remoteOverview = {
    latest: {
      oid: 'abc1234',
      shortOid: 'abc1234',
      summary: 'Merge main into feature/checkout',
      body: '',
      author: 'Priya',
      authorEmail: 'p@acme.com',
      timestamp: Math.floor(Date.now() / 1000) - 3600,
      parents: [],
    },
    base: 'main',
    onBase: false,
    baseBehind: 8,
    baseAhead: 2,
    lastFetched: Math.floor(Date.now() / 1000) - 120,
  };
  const fetch = vi.spyOn(repo, 'fetch').mockResolvedValue();
  const pull = vi.spyOn(repo, 'pull').mockResolvedValue('fastForwarded');
  render(ChangesView, { props: { repo } });
  const card = screen.getByRole('button', { name: 'Show or hide On GitHub' }).closest('section')!;
  return { repo, card, fetch, pull };
}

describe('On GitHub card', () => {
  beforeEach(() => {
    localStorage.clear();
    __resetPanelsStore();
  });

  it('offers Fetch when there is nothing to pull, even though the card is faded', async () => {
    const edited = {
      path: 'a.ts',
      origPath: null,
      status: 'modified',
      staged: false,
      unstaged: true,
      additions: 1,
      deletions: 0,
    } as StatusEntry;
    const { card, fetch } = setup(0, [edited]);
    expect(card).toHaveClass('faded');
    expect(card).toHaveTextContent('nothing new to pull');
    await fireEvent.click(within(card).getByRole('button', { name: /Fetch/ }));
    expect(fetch).toHaveBeenCalledWith('origin');
  });

  it('becomes ↓ Pull N when there are commits to pull, and lists where the branch stands', async () => {
    const { card, pull } = setup(3);
    expect(card).not.toHaveClass('faded');
    expect(card).toHaveTextContent('↓ 3 to pull');
    expect(card).toHaveTextContent('Branch on GitHub');
    expect(card).toHaveTextContent('origin/feature/checkout');
    expect(card).toHaveTextContent('Merge main into feature/checkout');
    expect(card).toHaveTextContent('8 behind main');
    expect(card).toHaveTextContent('Last checked');
    expect(within(card).queryByRole('button', { name: /Fetch/ })).toBeNull();
    await fireEvent.click(within(card).getByRole('button', { name: /Pull 3/ }));
    expect(pull).toHaveBeenCalledWith('origin');
  });

  it('says "All up to date" only when nothing is changed, staged, committed or to pull', () => {
    setup(0);
    expect(screen.getByRole('status')).toHaveTextContent(
      'All up to date with origin/feature/checkout',
    );
  });

  it('fades no card when all four are empty', () => {
    setup(0);
    expect(document.querySelectorAll('section.faded')).toHaveLength(0);
  });

  it('has no "All up to date" badge with commits to pull', () => {
    setup(2);
    expect(screen.queryByText('All up to date')).toBeNull();
  });
});
