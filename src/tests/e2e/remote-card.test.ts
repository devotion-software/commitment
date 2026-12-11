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
    baseRef: 'origin/main',
    onBase: false,
    baseBehind: 8,
    baseAhead: 2,
    lastFetched: Math.floor(Date.now() / 1000) - 120,
  };
  const fetch = vi.spyOn(repo, 'fetch').mockResolvedValue();
  const pull = vi.spyOn(repo, 'pull').mockResolvedValue('fastForwarded');
  render(ChangesView, { props: { repo } });
  // Absent when everything is up to date (the sections give way to a message).
  const card = screen
    .queryByRole('button', { name: 'Show or hide On GitHub' })
    ?.closest('section') as HTMLElement;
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

  it('with nothing changed, staged, committed or to pull, the sections give way to a message with Fetch', async () => {
    const { fetch } = setup(0);
    const msg = screen.getByRole('status');
    expect(msg).toHaveTextContent('All up to date');
    expect(msg).toHaveTextContent('with origin/feature/checkout');
    expect(msg).toHaveTextContent('nothing new on GitHub. Last checked 2m ago.');
    expect(document.querySelectorAll('section')).toHaveLength(0);
    await fireEvent.click(within(msg).getByRole('button', { name: /Fetch/ }));
    expect(fetch).toHaveBeenCalledWith('origin');
  });

  it('keeps the sections, and has no "All up to date", with commits to pull', () => {
    setup(2);
    expect(screen.queryByText('All up to date')).toBeNull();
    expect(document.querySelectorAll('section').length).toBeGreaterThan(0);
  });

  it('Compare… opens the comparison of the branch with main (its remote copy)', async () => {
    const { repo, card } = setup(3);
    const open = vi.spyOn(repo.compare, 'openComparison').mockResolvedValue();
    await fireEvent.click(within(card).getByRole('button', { name: /^Compare…/ }));
    expect(open).toHaveBeenCalledWith('origin/main', 'feature/checkout');
  });

  it('Compare… shows its shortcut', () => {
    const { card } = setup(3);
    const button = within(card).getByRole('button', { name: /^Compare…/ });
    expect(button.querySelector('.kbd')).toHaveAttribute('aria-label', expect.stringMatching(/C$/));
  });

  it('on main with unpushed commits, Committed has Compare…: main against origin/main', async () => {
    const { repo } = setup(0);
    repo.status = {
      branch: 'main',
      upstream: 'origin/main',
      ahead: 2,
      behind: 0,
      detached: false,
      staged: [],
      unstaged: [],
    } as RepoStatus;
    repo.remoteOverview = { ...repo.remoteOverview!, onBase: true, baseAhead: 0, baseBehind: 0 };
    const open = vi.spyOn(repo.compare, 'openComparison').mockResolvedValue();
    // In the Committed card, beside Push.
    const card = (await screen.findByRole('button', { name: /^Show or hide Committed/ })).closest(
      'section',
    ) as HTMLElement;
    const buttons = await within(card).findAllByRole('button', { name: /^Compare…/ });
    expect(buttons).toHaveLength(1);
    await fireEvent.click(buttons[0]);
    expect(open).toHaveBeenCalledWith('origin/main', 'main');
  });

  it('on main and level with origin/main, there is nothing to compare', async () => {
    const { repo } = setup(0);
    repo.status = { ...repo.status!, branch: 'main', upstream: 'origin/main', ahead: 0 };
    repo.remoteOverview = { ...repo.remoteOverview!, onBase: true };
    expect(repo.compare.currentComparison).toBeNull();
  });
});
