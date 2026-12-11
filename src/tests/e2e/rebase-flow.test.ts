/**
 * End-to-end UI test for the interactive-rebase flow, driving the real
 * RebaseDialog component with mocked IPC.
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor, within } from '@testing-library/svelte';
import type { CommitInfo } from '$lib/types';

vi.mock('$lib/commands/advanced', () => ({
  rebaseTodo: vi.fn(),
  runRebase: vi.fn().mockResolvedValue({ newTip: 't', rewritten: 2 }),
  stashList: vi.fn().mockResolvedValue([]),
  listWorktrees: vi.fn().mockResolvedValue([]),
  listSubmodules: vi.fn().mockResolvedValue([]),
  lfsStatus: vi.fn().mockResolvedValue({ patterns: [] }),
  getSigningConfig: vi
    .fn()
    .mockResolvedValue({ signCommits: false, signingKey: null, format: null }),
  bisectState: vi.fn().mockResolvedValue({
    inProgress: false,
    current: null,
    remaining: 0,
    firstBad: null,
    possiblyFirstBad: [],
  }),
  operationState: vi.fn().mockResolvedValue({ kind: 'clean', conflicted: [] }),
  getSignatureStatus: vi.fn().mockResolvedValue({ signed: false, kind: null }),
}));

vi.mock('$lib/commands/git', async () => {
  const actual = await vi.importActual<typeof import('$lib/commands/git')>('$lib/commands/git');
  return {
    ...actual,
    getStatus: vi.fn().mockResolvedValue({
      branch: 'main',
      upstream: null,
      ahead: 0,
      behind: 0,
      detached: false,
      staged: [],
      unstaged: [],
    }),
    listBranches: vi.fn().mockResolvedValue([]),
    listRemotes: vi.fn().mockResolvedValue([]),
  };
});

vi.mock('$lib/commands/forge', () => ({
  hasForge: vi.fn().mockResolvedValue(false),
  listPullRequests: vi.fn().mockResolvedValue([]),
}));
vi.mock('$lib/commands/notifications', () => ({
  getNotificationOptin: vi.fn().mockResolvedValue(false),
}));

import * as adv from '$lib/commands/advanced';
import RebaseDialog from '$lib/components/RebaseDialog.svelte';
import { RepoStore } from '$lib/stores/repo.svelte';

const mocked = vi.mocked(adv);

function commit(oid: string, summary: string): CommitInfo {
  return {
    oid,
    shortOid: oid.slice(0, 7),
    summary,
    body: '',
    author: 'Me',
    authorEmail: 'me@x',
    timestamp: 0,
    parents: [],
  };
}

describe('E2E: interactive rebase via the dialog', () => {
  beforeEach(() => vi.clearAllMocks());

  it('loads the todo, changes an action, and runs the rebase', async () => {
    mocked.rebaseTodo.mockResolvedValue([commit('aaa1111', 'first'), commit('bbb2222', 'second')]);
    const repo = new RepoStore('/repo');

    render(RebaseDialog, { props: { repo, base: 'base000' } });

    // Todo list renders both commits.
    await waitFor(() => expect(screen.getByText('first')).toBeInTheDocument());
    expect(screen.getByText('second')).toBeInTheDocument();

    // Change the second commit's action to "squash" via its custom Select
    // (a click-driven dropdown: open the trigger, then pick the option).
    const selects = screen.getAllByRole('combobox');
    await fireEvent.click(selects[1]);
    const squashOption = await screen.findByRole('option', { name: /^Merge into previous \(s\)/ });
    await fireEvent.mouseDown(squashOption);

    // Start the rebase.
    await fireEvent.click(screen.getByRole('button', { name: 'Start rebase' }));

    await waitFor(() => expect(mocked.runRebase).toHaveBeenCalled());
    const [path, base, todos] = mocked.runRebase.mock.calls[0];
    expect(path).toBe('/repo');
    expect(base).toBe('base000');
    expect(todos[0]).toMatchObject({ oid: 'aaa1111', action: 'pick' });
    expect(todos[1]).toMatchObject({ oid: 'bbb2222', action: 'squash' });
  });

  it('is keyboard-first: ↓ picks a commit, ⌥↑ moves it, letters set actions, ⌘↩ starts', async () => {
    mocked.rebaseTodo.mockResolvedValue([
      commit('aaa1111', 'first'),
      commit('bbb2222', 'second'),
      commit('ccc3333', 'third'),
    ]);
    const repo = new RepoStore('/repo');
    render(RebaseDialog, { props: { repo, base: 'base000' } });
    expect(await screen.findByRole('dialog', { name: 'Interactive rebase' })).toBeInTheDocument();
    const list = await screen.findByRole('listbox', { name: /Commits to replay/ });
    const opts = () => within(list).getAllByRole('option');
    await waitFor(() => expect(opts()[0]).toHaveFocus());
    await fireEvent.keyDown(opts()[0], { key: 'ArrowDown' });
    await waitFor(() => expect(opts()[1]).toHaveFocus());
    await fireEvent.keyDown(opts()[1], { key: 'e' });
    await fireEvent.keyDown(opts()[1], { key: 'ArrowUp', altKey: true });
    await waitFor(() => expect(opts()[0]).toHaveFocus());
    expect(opts()[0]).toHaveAccessibleName(/second: Stop to edit/);
    await fireEvent.keyDown(opts()[0], { key: 'ArrowDown' });
    await fireEvent.keyDown(opts()[1], { key: 'ArrowDown' });
    await fireEvent.keyDown(opts()[2], { key: 'd' });
    await fireEvent.keyDown(window, { key: 'Enter', metaKey: true });
    await waitFor(() => expect(mocked.runRebase).toHaveBeenCalled());
    expect(mocked.runRebase.mock.calls[0][2]).toMatchObject([
      { oid: 'bbb2222', action: 'edit' },
      { oid: 'aaa1111', action: 'pick' },
      { oid: 'ccc3333', action: 'drop' },
    ]);
  });

  it('reorders commits before running', async () => {
    mocked.rebaseTodo.mockResolvedValue([commit('aaa1111', 'first'), commit('bbb2222', 'second')]);
    const repo = new RepoStore('/repo');
    render(RebaseDialog, { props: { repo, base: 'base000' } });

    await waitFor(() => expect(screen.getByText('first')).toBeInTheDocument());

    // Move the first row down.
    await fireEvent.click(screen.getAllByRole('button', { name: 'Move down' })[0]);
    await fireEvent.click(screen.getByRole('button', { name: 'Start rebase' }));

    await waitFor(() => expect(mocked.runRebase).toHaveBeenCalled());
    const todos = mocked.runRebase.mock.calls[0][2];
    expect(todos[0].oid).toBe('bbb2222');
    expect(todos[1].oid).toBe('aaa1111');
  });
});
