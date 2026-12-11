/**
 * End-to-end smoke test for the core M1 path:
 *   open repo → status → stage → commit → create branch → checkout
 *
 * All Tauri invoke() calls are mocked via the git command layer — no real
 * backend required.
 */

import { describe, it, expect, vi, beforeEach } from 'vitest';
import type { RepoStatus, StatusEntry } from '$lib/types';

vi.mock('$lib/commands/git', () => ({
  getStatus: vi.fn(),
  listBranches: vi.fn(),
  listRemotes: vi.fn(),
  getFileDiff: vi.fn(),
  getFileDiffFull: vi.fn(),
  setStagedLines: vi.fn(),
  stageFile: vi.fn(),
  unstageFile: vi.fn(),
  discardChanges: vi.fn(),
  createCommit: vi.fn(),
  amendCommit: vi.fn(),
  checkoutBranch: vi.fn(),
  createBranch: vi.fn(),
  fetch: vi.fn(),
  pull: vi.fn(),
  push: vi.fn(),
}));

// The repo store loads advanced state (worktrees/submodules/LFS/signing/bisect)
// during refresh; stub it so the core-path smoke test stays backend-free.
vi.mock('$lib/commands/advanced', () => ({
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
  getSignatureStatus: vi.fn().mockResolvedValue({ signed: false, kind: null }),
  operationState: vi.fn().mockResolvedValue({ kind: 'clean', conflicted: [] }),
}));

vi.mock('$lib/commands/secrets', () => ({
  scanStagedSecrets: vi.fn().mockResolvedValue([]),
  listSecretRules: vi.fn().mockResolvedValue([]),
  getDisabledSecretRules: vi.fn().mockResolvedValue([]),
  setDisabledSecretRules: vi.fn(),
}));

vi.mock('$lib/commands/forge', () => ({
  hasForge: vi.fn().mockResolvedValue(false),
  listPullRequests: vi.fn().mockResolvedValue([]),
  getPrDiff: vi.fn().mockResolvedValue([]),
  getCiStatus: vi.fn(),
  getPrComments: vi.fn(),
  postPrComment: vi.fn(),
  mergePr: vi.fn(),
  createPr: vi.fn(),
}));

vi.mock('$lib/commands/notifications', () => ({
  getNotificationOptin: vi.fn().mockResolvedValue(false),
  setNotificationOptin: vi.fn(),
  pollNow: vi.fn(),
}));

import * as git from '$lib/commands/git';
import { RepoStore } from '$lib/stores/repo.svelte';

const mocked = vi.mocked(git);

function entry(path: string, staged: boolean): StatusEntry {
  return {
    path,
    origPath: null,
    status: 'modified',
    staged,
    unstaged: !staged,
    additions: 1,
    deletions: 0,
  };
}

function status(overrides: Partial<RepoStatus> = {}): RepoStatus {
  return {
    branch: 'main',
    upstream: 'origin/main',
    ahead: 0,
    behind: 0,
    detached: false,
    staged: [],
    unstaged: [],
    ...overrides,
  };
}

describe('Smoke: open → stage → commit → branch → checkout', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mocked.listBranches.mockResolvedValue([
      {
        name: 'main',
        shorthand: 'main',
        isHead: true,
        isRemote: false,
        upstream: null,
        targetOid: 'a',
      },
    ]);
    mocked.listRemotes.mockResolvedValue([{ name: 'origin', url: 'git@host:me/x.git' }]);
    mocked.getFileDiffFull.mockResolvedValue({
      path: 'a.txt',
      oldPath: null,
      status: 'modified',
      binary: false,
      hunks: [],
    });
  });

  it('walks the full core loop without errors', async () => {
    const repo = new RepoStore('/repo');

    // 1. Initial status: one unstaged change.
    mocked.getStatus.mockResolvedValue(status({ unstaged: [entry('a.txt', false)] }));
    await repo.refresh();
    expect(repo.status?.unstaged).toHaveLength(1);
    expect(repo.remotes[0].name).toBe('origin');

    // 2. Select the file → diff loads.
    await repo.select('a.txt', false);
    expect(mocked.getFileDiffFull).toHaveBeenCalledWith('/repo', 'a.txt');
    expect(repo.diff?.path).toBe('a.txt');

    // 3. Stage it → now appears staged.
    mocked.getStatus.mockResolvedValue(status({ staged: [entry('a.txt', true)] }));
    await repo.stage('a.txt');
    expect(mocked.stageFile).toHaveBeenCalledWith('/repo', 'a.txt');
    expect(repo.status?.staged).toHaveLength(1);

    // 4. Commit → tree clean afterwards.
    mocked.createCommit.mockResolvedValue({
      oid: 'deadbeef',
      shortOid: 'deadbee',
      summary: 'do the thing',
      body: '',
      author: 'Me',
      authorEmail: 'me@x',
      timestamp: 0,
      parents: [],
    });
    mocked.getStatus.mockResolvedValue(status());
    await repo.commit('do the thing');
    expect(mocked.createCommit).toHaveBeenCalledWith('/repo', 'do the thing', null, true);
    expect(repo.status?.staged).toHaveLength(0);

    // 5. Create + checkout a branch.
    await repo.createBranch('feature');
    expect(mocked.createBranch).toHaveBeenCalledWith('/repo', 'feature', undefined);
    expect(mocked.checkoutBranch).toHaveBeenCalledWith('/repo', 'feature');

    // 6. A branch at an older commit, not switched to.
    mocked.checkoutBranch.mockClear();
    await repo.createBranch('older', false, 'abc1234');
    expect(mocked.createBranch).toHaveBeenLastCalledWith('/repo', 'older', 'abc1234');
    expect(mocked.checkoutBranch).not.toHaveBeenCalled();
    expect(repo.error).toBeNull();
  });

  it('surfaces a backend error into the store', async () => {
    mocked.getStatus.mockRejectedValue({
      code: 'GIT_ERROR',
      message: 'index locked',
      detail: null,
    });
    const repo = new RepoStore('/repo');
    await repo.refresh();
    expect(repo.error).toBe('index locked');
  });
});
