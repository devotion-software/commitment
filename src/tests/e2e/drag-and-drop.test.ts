/**
 * Drag and drop: files between Changed and Staged, a branch onto the current
 * one (merge or rebase), and commits in the interactive rebase.
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, within, waitFor } from '@testing-library/svelte';
import type { BranchStats, CommitInfo, RepoStatus, StatusEntry } from '$lib/types';

vi.mock('$lib/commands/credentials', () => ({
  listAccounts: vi.fn().mockResolvedValue([]),
}));
vi.mock('$lib/commands/advanced', async (orig) => ({
  ...(await orig<typeof import('$lib/commands/advanced')>()),
  rebaseTodo: vi.fn(),
  runRebase: vi.fn().mockResolvedValue({ newTip: 't', rewritten: 3 }),
}));

import * as adv from '$lib/commands/advanced';
import ChangesView from '$lib/components/ChangesView.svelte';
import BranchesView from '$lib/components/BranchesView.svelte';
import RebaseDialog from '$lib/components/RebaseDialog.svelte';
import { RepoStore } from '$lib/stores/repo.svelte';
import { __resetPanelsStore } from '$lib/stores/panels.svelte';
import { __resetPreferencesStore } from '$lib/stores/preferences.svelte';

/** A stand-in for the browser's DataTransfer, carried from drag to drop. */
class FakeDataTransfer {
  #data = new Map<string, string>();
  effectAllowed = 'all';
  dropEffect = 'none';
  get types() {
    return [...this.#data.keys()];
  }
  setData(type: string, value: string) {
    this.#data.set(type, value);
  }
  getData(type: string) {
    return this.#data.get(type) ?? '';
  }
}

async function drag(from: Element, to: Element, at: { clientX?: number; clientY?: number } = {}) {
  const dataTransfer = new FakeDataTransfer();
  await fireEvent.dragStart(from, { dataTransfer });
  await fireEvent.dragOver(to, { dataTransfer, ...at });
  await fireEvent.drop(to, { dataTransfer, ...at });
  await fireEvent.dragEnd(from, { dataTransfer });
}

const entry = (path: string, staged: boolean): StatusEntry =>
  ({
    path,
    origPath: null,
    status: 'modified',
    staged,
    unstaged: !staged,
    additions: 1,
    deletions: 0,
  }) as StatusEntry;

describe('Drag and drop', () => {
  beforeEach(() => {
    localStorage.clear();
    __resetPanelsStore();
    __resetPreferencesStore();
    vi.clearAllMocks();
  });

  it('a changed file dropped on Staged is staged; a staged one dropped back is unstaged', async () => {
    const repo = new RepoStore('/repo');
    repo.status = {
      branch: 'main',
      upstream: null,
      ahead: 0,
      behind: 0,
      detached: false,
      unstaged: [entry('a.ts', false)],
      staged: [entry('b.ts', true)],
    } as unknown as RepoStatus;
    repo.remotes = [];
    const stage = vi.spyOn(repo, 'stageAll').mockResolvedValue();
    const unstage = vi.spyOn(repo, 'unstageAll').mockResolvedValue();
    render(ChangesView, { props: { repo } });

    const changed = screen.getByRole('listbox', { name: 'Changed files' });
    const staged = screen.getByRole('listbox', { name: 'Staged files' });
    const a = within(changed).getByRole('option', { name: /a\.ts/ });
    const b = within(staged).getByRole('option', { name: /b\.ts/ });
    await drag(a, staged);
    expect(stage).toHaveBeenCalledWith(['a.ts']);
    await drag(b, changed);
    expect(unstage).toHaveBeenCalledWith(['b.ts']);
    // Dropped back on its own list: nothing happens.
    await drag(a, changed);
    expect(stage).toHaveBeenCalledTimes(1);
  });

  it('a branch dropped on the current one offers to merge it in or rebase onto it', async () => {
    const repo = new RepoStore('/repo');
    repo.status = {
      branch: 'feature/x',
      upstream: null,
      ahead: 0,
      behind: 0,
      detached: false,
      staged: [],
      unstaged: [],
    } as RepoStatus;
    repo.remotes = [];
    const stat = (name: string, isHead = false) =>
      ({
        name,
        isHead,
        remoteOnly: false,
        upstream: null,
        upstreamGone: false,
        ahead: 0,
        behind: 0,
        base: 'main',
        baseAhead: isHead ? 2 : 0,
        baseBehind: isHead ? 3 : 0,
        mergeState: null,
        lastCommitTime: 0,
        lastCommitSummary: '',
        lastCommitAuthor: '',
        authors: [],
        stashes: 0,
        pinned: false,
      }) as unknown as BranchStats;
    repo.branchStats = [stat('feature/x', true), stat('main'), stat('other')];
    vi.mocked(adv.rebaseTodo).mockResolvedValue([
      { oid: 'aaa1111', shortOid: 'aaa1111', summary: 'mine', body: '', parents: [] },
    ] as unknown as CommitInfo[]);
    render(BranchesView, { props: { repo } });
    const row = (name: string) =>
      screen.getAllByRole('option').find((o) => o.querySelector('.name')?.textContent === name)!;

    await drag(row('main'), row('feature/x'));
    const menu = await screen.findByRole('menu');
    expect(within(menu).getByRole('menuitem', { name: /Merge main into feature\/x/ })).toBeTruthy();
    await fireEvent.click(
      within(menu).getByRole('menuitem', { name: /Rebase feature\/x onto main/ }),
    );
    expect(
      await screen.findByRole('dialog', { name: 'Rebase feature/x onto main' }),
    ).toBeInTheDocument();
  });

  it('two branches that are not current: no drop', async () => {
    const repo = new RepoStore('/repo');
    repo.status = {
      branch: 'feature/x',
      upstream: null,
      ahead: 0,
      behind: 0,
      detached: false,
      staged: [],
      unstaged: [],
    } as RepoStatus;
    repo.remotes = [];
    const base = { remoteOnly: false, upstream: null, authors: [], mergeState: null } as const;
    repo.branchStats = [
      { ...base, name: 'feature/x', isHead: true },
      { ...base, name: 'main', isHead: false },
      { ...base, name: 'other', isHead: false },
    ] as unknown as BranchStats[];
    render(BranchesView, { props: { repo } });
    const row = (name: string) =>
      screen.getAllByRole('option').find((o) => o.querySelector('.name')?.textContent === name)!;
    await drag(row('main'), row('other'));
    expect(screen.queryByRole('menu')).toBeNull();
  });

  it('a commit dragged in the rebase list moves there', async () => {
    const commit = (oid: string, summary: string) =>
      ({ oid, shortOid: oid.slice(0, 7), summary, body: '', parents: [] }) as unknown as CommitInfo;
    vi.mocked(adv.rebaseTodo).mockResolvedValue([
      commit('aaa1111', 'first'),
      commit('bbb2222', 'second'),
      commit('ccc3333', 'third'),
    ]);
    const repo = new RepoStore('/repo');
    render(RebaseDialog, { props: { repo, base: 'base000' } });
    const list = await screen.findByRole('listbox', { name: /Commits to replay/ });
    await waitFor(() => expect(within(list).getAllByRole('option')).toHaveLength(3));
    const opts = () => within(list).getAllByRole('option');
    // "third" onto the top half of "first": before it.
    await drag(opts()[2], opts()[0], { clientY: -1 });
    expect(opts().map((o) => o.getAttribute('aria-label')?.split(' ')[1])).toEqual([
      'third:',
      'first:',
      'second:',
    ]);
  });
});
