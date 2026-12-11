/**
 * The account chosen to commit as is shared with the backend, which uses it
 * for the repository's forge requests and HTTPS sign-in.
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';

vi.mock('$lib/commands/config', async (orig) => ({
  ...(await orig<typeof import('$lib/commands/config')>()),
  getSetting: vi.fn().mockResolvedValue(null),
  setSetting: vi.fn().mockResolvedValue(undefined),
}));

import { setSetting } from '$lib/commands/config';
import { RepoStore } from '$lib/stores/repo.svelte';

describe('per-repository account', () => {
  beforeEach(() => {
    localStorage.clear();
    vi.mocked(setSetting).mockClear();
  });

  it('is saved for the backend when chosen, and cleared when not remembered', () => {
    const repo = new RepoStore('/work/app');
    repo.setCommitAuthor('acct-work');
    expect(setSetting).toHaveBeenLastCalledWith('repo_account:/work/app', 'acct-work');
    repo.setRememberAuthor(false);
    expect(setSetting).toHaveBeenLastCalledWith('repo_account:/work/app', '');
    repo.setRememberAuthor(true);
    repo.setCommitAuthor(null);
    expect(setSetting).toHaveBeenLastCalledWith('repo_account:/work/app', '');
  });
});
