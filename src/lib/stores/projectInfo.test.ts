import { describe, it, expect, vi, beforeEach } from 'vitest';

vi.mock('$lib/commands/git', () => ({
  projectInfo: vi.fn(),
  projectLineCounts: vi.fn(),
  fetch: vi.fn(),
  pull: vi.fn(),
  push: vi.fn(),
  pushBranch: vi.fn(),
}));

import * as git from '$lib/commands/git';
import { ProjectInfoStore, upstreamRemote } from './projectInfo.svelte';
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

  it('recounts lines when HEAD or the uncommitted files change', async () => {
    mocked.projectLineCounts.mockResolvedValue(lines);
    const info = (head: string, modified = 0) =>
      ({ headOid: head, staged: 0, modified, untracked: 0 }) as ProjectInfo;
    const store = new ProjectInfoStore();
    mocked.projectInfo.mockResolvedValue(info('a1'));
    await store.loadLines('/a');
    await store.loadInfo('/a');
    await store.loadInfo('/a');
    expect(mocked.projectLineCounts).toHaveBeenCalledTimes(1);
    mocked.projectInfo.mockResolvedValue(info('b2'));
    await store.loadInfo('/a');
    expect(mocked.projectLineCounts).toHaveBeenCalledTimes(2);
    mocked.projectInfo.mockResolvedValue(info('b2', 3));
    await store.loadInfo('/a');
    expect(mocked.projectLineCounts).toHaveBeenCalledTimes(3);
  });

  it('fetches every remote of a repository, then refreshes its overview', async () => {
    const info = {
      branch: 'main',
      remotes: [{ name: 'origin' }, { name: 'upstream' }],
    } as unknown as ProjectInfo;
    mocked.projectInfo.mockResolvedValue(info);
    mocked.fetch.mockResolvedValue();
    const store = new ProjectInfoStore();
    expect(await store.fetchRepo('/a')).toBeNull();
    expect(mocked.fetch.mock.calls).toEqual([
      ['/a', 'origin'],
      ['/a', 'upstream'],
    ]);
    expect(mocked.projectInfo).toHaveBeenCalledTimes(2);
    expect(store.fetching['/a']).toBe(false);
  });

  it('fetching several reports the ones that failed', async () => {
    mocked.projectInfo.mockResolvedValue({
      remotes: [{ name: 'origin' }],
    } as unknown as ProjectInfo);
    mocked.fetch.mockImplementation(async (path) => {
      if (path === '/b') throw { message: 'auth failed' };
    });
    const store = new ProjectInfoStore();
    expect(await store.fetchRepos(['/a', '/b', '/c'])).toEqual([
      { path: '/b', message: 'origin: auth failed' },
    ]);
  });

  it('pulls a repository from the remote its branch tracks, then reloads it', async () => {
    mocked.projectInfo.mockResolvedValue({
      branch: 'main',
      upstream: 'team/x/main',
      remotes: [
        { name: 'origin', url: 'u' },
        { name: 'team/x', url: 'v' },
      ],
    } as ProjectInfo);
    mocked.pull.mockResolvedValue('fastForwarded');
    const store = new ProjectInfoStore();
    expect(await store.pullRepo('/a')).toBe('fastForwarded');
    expect(mocked.pull).toHaveBeenCalledWith('/a', 'team/x');
    expect(store.pulling['/a']).toBe(false);
    expect(mocked.projectInfo).toHaveBeenCalledTimes(2);
  });

  it('pushes a repository to the remote its branch tracks, then reloads it', async () => {
    mocked.projectInfo.mockResolvedValue({
      branch: 'main',
      upstream: 'team/x/main',
      remotes: [
        { name: 'origin', url: 'u' },
        { name: 'team/x', url: 'v' },
      ],
    } as ProjectInfo);
    mocked.push.mockResolvedValue();
    const store = new ProjectInfoStore();
    expect(await store.pushRepo('/a')).toEqual({ remote: 'team/x', published: false });
    expect(mocked.push).toHaveBeenCalledWith('/a', 'team/x');
    expect(store.pushing['/a']).toBe(false);
    expect(mocked.projectInfo).toHaveBeenCalledTimes(2);
  });

  it('publishes a branch that tracks nothing to origin; refuses with no remote', async () => {
    mocked.projectInfo.mockResolvedValue({
      branch: 'wip',
      upstream: null,
      remotes: [
        { name: 'fork', url: 'u' },
        { name: 'origin', url: 'v' },
      ],
    } as never);
    mocked.pushBranch.mockResolvedValue();
    const store = new ProjectInfoStore();
    expect(await store.pushRepo('/a')).toEqual({ remote: 'origin', published: true });
    expect(mocked.pushBranch).toHaveBeenCalledWith('/a', 'origin', 'wip');

    mocked.projectInfo.mockResolvedValue({ branch: 'wip', upstream: null, remotes: [] } as never);
    const lonely = new ProjectInfoStore();
    await expect(lonely.pushRepo('/b')).rejects.toThrow('no remote');
    expect(lonely.pushing['/b']).toBe(false);
  });

  it("won't pull a branch that tracks nothing", async () => {
    mocked.projectInfo.mockResolvedValue({ branch: 'wip', upstream: null, remotes: [] } as never);
    const store = new ProjectInfoStore();
    await expect(store.pullRepo('/a')).rejects.toThrow(/wip isn't tracking/);
    expect(mocked.pull).not.toHaveBeenCalled();
  });

  it('upstreamRemote picks the longest remote name the upstream starts with', () => {
    expect(upstreamRemote('origin/main', ['origin'])).toBe('origin');
    expect(upstreamRemote('a/b/main', ['a', 'a/b'])).toBe('a/b');
    expect(upstreamRemote('gone/main', [])).toBe('gone');
  });
});
