import { describe, it, expect, vi, beforeEach } from 'vitest';

vi.mock('$lib/commands/git', () => ({
  projectInfo: vi.fn(),
  projectLineCounts: vi.fn(),
}));

import * as git from '$lib/commands/git';
import { ProjectInfoStore } from './projectInfo.svelte';
import type { LineCounts, ProjectInfo } from '$lib/types';

const mocked = vi.mocked(git);

const lines: LineCounts = { totalLines: 10, files: 1, languages: [], capped: false };

beforeEach(() => {
  vi.clearAllMocks();
});

describe('ProjectInfoStore', () => {
  it('stores the loaded overview', async () => {
    mocked.projectInfo.mockResolvedValue({ branch: 'main' } as ProjectInfo);
    const store = new ProjectInfoStore();
    await store.loadInfo('/a');
    expect(store.info['/a']).toEqual({ value: { branch: 'main' }, error: null, loading: false });
  });

  it('records the error message when loading fails', async () => {
    mocked.projectInfo.mockRejectedValue({ code: 'invalid_path', message: 'Path not found' });
    const store = new ProjectInfoStore();
    await store.loadInfo('/gone');
    expect(store.info['/gone'].error).toBe('Path not found');
    expect(store.info['/gone'].value).toBeNull();
  });

  it('counts lines once unless forced', async () => {
    mocked.projectLineCounts.mockResolvedValue(lines);
    const store = new ProjectInfoStore();
    await store.loadLines('/a');
    await store.loadLines('/a');
    expect(mocked.projectLineCounts).toHaveBeenCalledTimes(1);
    await store.loadLines('/a', true);
    expect(mocked.projectLineCounts).toHaveBeenCalledTimes(2);
  });

  it('does not start a second load while one is running', async () => {
    let resolve!: (_v: ProjectInfo) => void;
    mocked.projectInfo.mockReturnValue(new Promise((r) => (resolve = r)));
    const store = new ProjectInfoStore();
    const first = store.loadInfo('/a');
    void store.loadInfo('/a');
    expect(mocked.projectInfo).toHaveBeenCalledTimes(1);
    resolve({ branch: 'x' } as ProjectInfo);
    await first;
  });
});
