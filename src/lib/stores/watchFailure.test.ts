import { describe, it, expect, vi, beforeEach } from 'vitest';

vi.mock('$lib/commands/repo', () => ({
  watchFailure: vi.fn(),
}));

import { watchFailure } from '$lib/commands/repo';
import { RepoStore } from './repo.svelte';

const mocked = vi.mocked(watchFailure);

describe('RepoStore.loadWatchFailure', () => {
  beforeEach(() => {
    mocked.mockReset();
  });

  it('holds why the repo isn’t watched', async () => {
    mocked.mockResolvedValue('inotify watch limit reached');
    const repo = new RepoStore('/repo');
    await repo.loadWatchFailure();
    expect(mocked).toHaveBeenCalledWith('/repo');
    expect(repo.watchFailure).toBe('inotify watch limit reached');
  });

  it('is null when watched, or when the check itself fails', async () => {
    mocked.mockResolvedValue(null);
    const repo = new RepoStore('/repo');
    await repo.loadWatchFailure();
    expect(repo.watchFailure).toBeNull();
    mocked.mockImplementation(() => Promise.reject(new Error('no backend')));
    await repo.loadWatchFailure();
    expect(repo.watchFailure).toBeNull();
  });
});
