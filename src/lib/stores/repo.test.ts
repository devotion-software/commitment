import { describe, it, expect, vi, beforeEach } from 'vitest';
import type { BranchInfo, FileDiff, RemoteInfo, RepoStatus } from '$lib/types';

// Mock the git command layer so no real IPC happens.
vi.mock('$lib/commands/git', () => ({
  getStatus: vi.fn(),
  listBranches: vi.fn(),
  listRemotes: vi.fn(),
  getFileDiff: vi.fn(),
  stageFile: vi.fn(),
  unstageFile: vi.fn(),
  discardChanges: vi.fn(),
  stageHunk: vi.fn(),
  unstageHunk: vi.fn(),
  discardHunk: vi.fn(),
  stageLines: vi.fn(),
  unstageLines: vi.fn(),
  discardLines: vi.fn(),
  createCommit: vi.fn(),
  amendCommit: vi.fn(),
  checkoutBranch: vi.fn(),
  createBranch: vi.fn(),
  fetch: vi.fn(),
  pull: vi.fn(),
  push: vi.fn(),
}));

import * as git from '$lib/commands/git';
import { RepoStore, useRepo, __resetRepoStores } from './repo.svelte';

const mocked = vi.mocked(git);

function status(overrides: Partial<RepoStatus> = {}): RepoStatus {
  return {
    branch: 'main',
    upstream: null,
    ahead: 0,
    behind: 0,
    detached: false,
    staged: [],
    unstaged: [],
    ...overrides,
  };
}

function branch(name: string, isHead = false): BranchInfo {
  return {
    name,
    shorthand: name,
    isHead,
    isRemote: false,
    upstream: null,
    targetOid: 'abc',
  };
}

function diff(): FileDiff {
  return { path: 'a.txt', oldPath: null, status: 'modified', binary: false, hunks: [] };
}

const noRemotes: RemoteInfo[] = [];

describe('RepoStore', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    __resetRepoStores();
    mocked.getStatus.mockResolvedValue(status());
    mocked.listBranches.mockResolvedValue([branch('main', true)]);
    mocked.listRemotes.mockResolvedValue(noRemotes);
    mocked.getFileDiff.mockResolvedValue(diff());
  });

  it('refresh loads status, branches and remotes', async () => {
    const store = new RepoStore('/repo');
    await store.refresh();
    expect(store.status?.branch).toBe('main');
    expect(store.branches).toHaveLength(1);
    expect(store.currentBranch).toBe('main');
    expect(store.loading).toBe(false);
    expect(store.error).toBeNull();
  });

  it('refresh records an error message on failure', async () => {
    mocked.getStatus.mockRejectedValue({ code: 'GIT_ERROR', message: 'boom', detail: null });
    const store = new RepoStore('/repo');
    await store.refresh();
    expect(store.error).toBe('boom');
    expect(store.loading).toBe(false);
  });

  it('select loads a diff for the file', async () => {
    const store = new RepoStore('/repo');
    await store.select('a.txt', false);
    expect(mocked.getFileDiff).toHaveBeenCalledWith('/repo', 'a.txt', false);
    expect(store.diff?.path).toBe('a.txt');
    expect(store.selection).toEqual({ file: 'a.txt', staged: false });
  });

  it('stage calls the backend then refreshes', async () => {
    const store = new RepoStore('/repo');
    await store.stage('a.txt');
    expect(mocked.stageFile).toHaveBeenCalledWith('/repo', 'a.txt');
    // refresh is triggered after the mutation.
    expect(mocked.getStatus).toHaveBeenCalled();
    expect(store.busy).toBe(false);
  });

  it('stageHunk calls the backend then refreshes', async () => {
    const store = new RepoStore('/repo');
    await store.stageHunk('a.txt', 1);
    expect(mocked.stageHunk).toHaveBeenCalledWith('/repo', 'a.txt', 1);
    expect(mocked.getStatus).toHaveBeenCalled();
  });

  it('stageLines forwards the selected line indices', async () => {
    const store = new RepoStore('/repo');
    await store.stageLines('a.txt', 0, [2, 3]);
    expect(mocked.stageLines).toHaveBeenCalledWith('/repo', 'a.txt', 0, [2, 3]);
  });

  it('discardHunk forwards to the backend', async () => {
    const store = new RepoStore('/repo');
    await store.discardHunk('a.txt', 0);
    expect(mocked.discardHunk).toHaveBeenCalledWith('/repo', 'a.txt', 0);
  });

  it('commit calls createCommit and refreshes', async () => {
    const store = new RepoStore('/repo');
    await store.commit('a message');
    expect(mocked.createCommit).toHaveBeenCalledWith('/repo', 'a message');
    expect(mocked.getStatus).toHaveBeenCalled();
  });

  it('checkout switches branch and clears selection', async () => {
    const store = new RepoStore('/repo');
    await store.select('a.txt', false);
    expect(store.selection).not.toBeNull();
    await store.checkout('feature');
    expect(mocked.checkoutBranch).toHaveBeenCalledWith('/repo', 'feature');
    expect(store.selection).toBeNull();
  });

  it('pull returns the outcome', async () => {
    mocked.pull.mockResolvedValue('fastForwarded');
    const store = new RepoStore('/repo');
    const outcome = await store.pull('origin');
    expect(outcome).toBe('fastForwarded');
  });

  it('mutation failure surfaces error and rethrows', async () => {
    mocked.stageFile.mockRejectedValue({ code: 'X', message: 'nope', detail: null });
    const store = new RepoStore('/repo');
    await expect(store.stage('a.txt')).rejects.toBeTruthy();
    expect(store.error).toBe('nope');
    expect(store.busy).toBe(false);
  });

  it('useRepo returns a stable per-path instance', () => {
    const a = useRepo('/repo-a');
    const b = useRepo('/repo-b');
    expect(useRepo('/repo-a')).toBe(a);
    expect(a).not.toBe(b);
  });
});
