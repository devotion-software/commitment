/**
 * Changes › Committed › Move…: pick unpushed commits and move them to a new
 * or existing branch; a refusal shows in the dialog, which stays open.
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, within, waitFor } from '@testing-library/svelte';
import type { RepoStatus, UnpushedCommit } from '$lib/types';

vi.mock('$lib/commands/credentials', () => ({
  listAccounts: vi.fn().mockResolvedValue([]),
}));
vi.mock('$lib/commands/advanced', async (orig) => ({
  ...(await orig<typeof import('$lib/commands/advanced')>()),
  moveCommits: vi.fn(),
}));

import ChangesView from '$lib/components/ChangesView.svelte';
import { RepoStore } from '$lib/stores/repo.svelte';
import { __resetPanelsStore } from '$lib/stores/panels.svelte';
import * as adv from '$lib/commands/advanced';
import { useToast } from '$lib/stores/toast.svelte';

const commit = (oid: string, summary: string): UnpushedCommit => ({
  oid,
  shortOid: oid.slice(0, 7),
  summary,
  body: '',
  author: 'Mei',
  authorEmail: 'm@x',
  timestamp: Math.floor(Date.now() / 1000) - 60,
  parents: [],
  additions: 1,
  deletions: 0,
});

function setup() {
  const repo = new RepoStore('/repo');
  repo.status = {
    branch: 'main',
    upstream: 'origin/main',
    ahead: 3,
    behind: 0,
    detached: false,
    staged: [],
    unstaged: [],
  } as RepoStatus;
  repo.remotes = [{ name: 'origin', url: 'git@github.com:acme/web.git' }];
  repo.unpushed = [
    commit('c'.repeat(40), 'Third'),
    commit('b'.repeat(40), 'Second'),
    commit('a'.repeat(40), 'First'),
  ];
  repo.branches = [
    {
      name: 'main',
      shorthand: 'main',
      isHead: true,
      isRemote: false,
      upstream: null,
      targetOid: null,
    },
    {
      name: 'feature/x',
      shorthand: 'feature/x',
      isHead: false,
      isRemote: false,
      upstream: null,
      targetOid: null,
    },
  ] as never;
  vi.spyOn(repo, 'refresh').mockResolvedValue();
  render(ChangesView, { props: { repo } });
  return repo;
}

async function openDialog() {
  await fireEvent.click(await screen.findByRole('button', { name: /^Move…/ }));
  return screen.getByRole('dialog', { name: 'Move commits to another branch' });
}

describe('Move commits', () => {
  beforeEach(() => {
    localStorage.clear();
    __resetPanelsStore();
    vi.mocked(adv.moveCommits).mockReset();
  });

  it('moves the ticked commits to a new branch, starting with the latest ticked', async () => {
    setup();
    vi.mocked(adv.moveCommits).mockResolvedValue({ moved: 2, branch: 'fix/oops', created: true });
    const dialog = await openDialog();
    expect(within(dialog).getByRole('checkbox', { name: 'Move Third' })).toBeChecked();
    expect(within(dialog).getByRole('checkbox', { name: 'Move Second' })).not.toBeChecked();
    await fireEvent.click(within(dialog).getByRole('checkbox', { name: 'Move Second' }));
    await fireEvent.input(within(dialog).getByRole('textbox', { name: 'New branch name' }), {
      target: { value: 'fix/oops' },
    });
    await fireEvent.click(within(dialog).getByRole('button', { name: 'Move 2 commits' }));
    expect(vi.mocked(adv.moveCommits)).toHaveBeenCalledWith(
      '/repo',
      ['c'.repeat(40), 'b'.repeat(40)],
      'fix/oops',
      true,
    );
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(useToast().toasts.at(-1)?.message).toBe('Moved 2 commits to a new branch, fix/oops.');
  });

  it("can't move without a branch, and a refusal shows in the dialog", async () => {
    const repo = setup();
    vi.mocked(adv.moveCommits).mockRejectedValue({
      code: 'REFUSED',
      message: 'Moving them onto feature/x would conflict.',
    });
    const dialog = await openDialog();
    const confirm = within(dialog).getByRole('button', { name: 'Move 1 commit' });
    expect(confirm).toBeDisabled();
    await fireEvent.input(within(dialog).getByRole('textbox', { name: 'New branch name' }), {
      target: { value: 'feature/x2' },
    });
    await fireEvent.click(confirm);
    expect(await within(dialog).findByRole('alert')).toHaveTextContent('would conflict');
    expect(screen.getByRole('dialog')).toBeTruthy();
    expect(repo.error).toBeNull();
  });
});
