/**
 * Partial stash: a file's menu (or a range's) stashes just those files.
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
import { __resetPreferencesStore } from '$lib/stores/preferences.svelte';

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

describe('Partial stash', () => {
  beforeEach(() => {
    localStorage.clear();
    __resetPanelsStore();
    __resetPreferencesStore();
  });

  it("a file's menu stashes just that file", async () => {
    const repo = new RepoStore('/repo');
    repo.status = {
      branch: 'main',
      upstream: null,
      ahead: 0,
      behind: 0,
      detached: false,
      unstaged: [entry('a.ts', false), entry('b.ts', false)],
      staged: [],
    } as unknown as RepoStatus;
    repo.remotes = [];
    const save = vi.spyOn(repo, 'stashSaveWith').mockResolvedValue();
    render(ChangesView, { props: { repo } });

    const list = screen.getByRole('listbox', { name: 'Changed files' });
    await fireEvent.contextMenu(within(list).getAllByRole('option')[0]);
    await fireEvent.click(screen.getByRole('menuitem', { name: /Stash this file for later/ }));
    expect(save).toHaveBeenCalledWith(null, { paths: ['a.ts'], includeUntracked: true });
  });
});
