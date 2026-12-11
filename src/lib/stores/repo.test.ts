import { describe, it, expect, vi, beforeEach } from 'vitest';
import type {
  BranchInfo,
  BranchStats,
  FileDiff,
  PullRequest,
  RemoteInfo,
  RemoteOverview,
  RepoStatus,
} from '$lib/types';

// Mock the git command layer so no real IPC happens.
vi.mock('$lib/commands/git', () => ({
  getStatus: vi.fn(),
  getCommitGraph: vi.fn(),
  getCommit: vi.fn(),
  getCommitFiles: vi.fn(),
  listBranches: vi.fn(),
  listRemotes: vi.fn(),
  getFileDiff: vi.fn(),
  getFileDiffFull: vi.fn(),
  setStagedLines: vi.fn(),
  stageFile: vi.fn(),
  unstageFile: vi.fn(),
  stageFiles: vi.fn(),
  unstageFiles: vi.fn(),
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
  compareBranches: vi.fn(),
  compareFileDiff: vi.fn(),
  fetch: vi.fn(),
  pull: vi.fn(),
  push: vi.fn(),
  deleteBranch: vi.fn(),
  deleteRemoteBranch: vi.fn(),
  branchStatsQuick: vi.fn(),
  checkBranchMerges: vi.fn(),
}));

vi.mock('$lib/commands/advanced', () => ({
  stashList: vi.fn(),
  undoLastCommit: vi.fn(),
  checkoutCommit: vi.fn(),
  stashSave: vi.fn(),
  stashApply: vi.fn(),
  stashPop: vi.fn(),
  stashDrop: vi.fn(),
  cherryPick: vi.fn(),
  runRebase: vi.fn(),
  listWorktrees: vi.fn(),
  listSubmodules: vi.fn(),
  lfsStatus: vi.fn(),
  getSigningConfig: vi.fn(),
  bisectState: vi.fn(),
  getSignatureStatus: vi.fn(),
  operationState: vi.fn(),
  getConflict: vi.fn(),
  resolveConflict: vi.fn(),
  markResolved: vi.fn(),
  continueOperation: vi.fn(),
  abortOperation: vi.fn(),
  openInExternalEditor: vi.fn(),
}));

vi.mock('$lib/commands/secrets', () => ({
  scanStagedSecrets: vi.fn(),
  listSecretRules: vi.fn(),
  getDisabledSecretRules: vi.fn(),
  setDisabledSecretRules: vi.fn(),
}));

vi.mock('$lib/commands/forge', () => ({
  hasForge: vi.fn(),
  listPullRequests: vi.fn(),
  listPullRequestPage: vi.fn(),
  getPrDiff: vi.fn(),
  getCiStatus: vi.fn(),
  getPrComments: vi.fn(),
  postPrComment: vi.fn(),
  mergePr: vi.fn(),
  createPr: vi.fn(),
}));

vi.mock('$lib/commands/notifications', () => ({
  getNotificationOptin: vi.fn(),
  setNotificationOptin: vi.fn(),
  pollNow: vi.fn(),
}));

import * as git from '$lib/commands/git';
import * as adv from '$lib/commands/advanced';
import * as secrets from '$lib/commands/secrets';
import * as forge from '$lib/commands/forge';
import * as notify from '$lib/commands/notifications';
import { usePreferences } from '$lib/stores/preferences.svelte';
import { getCommitDraft, setCommitDraft } from '$lib/stores/commitDrafts';
import { RepoStore, useRepo, __resetRepoStores } from './repo.svelte';

const mocked = vi.mocked(git);
const mockedAdv = vi.mocked(adv);
const mockedSecrets = vi.mocked(secrets);
const mockedForge = vi.mocked(forge);
const mockedNotify = vi.mocked(notify);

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

describe('diff layout', () => {
  it('is the app-wide setting, shared by every repository', () => {
    const a = new RepoStore('/a');
    const b = new RepoStore('/b');
    a.diffView = 'split';
    expect(usePreferences().current.defaultDiffView).toBe('split');
    expect(b.diffView).toBe('split');
    b.diffView = 'unified';
  });
});

describe('RepoStore', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    __resetRepoStores();
    mocked.getStatus.mockResolvedValue(status());
    mocked.listBranches.mockResolvedValue([branch('main', true)]);
    mocked.listRemotes.mockResolvedValue(noRemotes);
    mocked.getFileDiff.mockResolvedValue(diff());
    mocked.getFileDiffFull.mockResolvedValue(diff());
    mockedAdv.stashList.mockResolvedValue([]);
    mockedAdv.listWorktrees.mockResolvedValue([]);
    mockedAdv.listSubmodules.mockResolvedValue([]);
    mockedAdv.lfsStatus.mockResolvedValue({ patterns: [] });
    mockedAdv.getSigningConfig.mockResolvedValue({
      signCommits: false,
      signingKey: null,
      format: null,
    });
    mockedAdv.bisectState.mockResolvedValue({
      inProgress: false,
      current: null,
      remaining: 0,
      firstBad: null,
      possiblyFirstBad: [],
    });
    mockedAdv.getSignatureStatus.mockResolvedValue({ signed: false, kind: null });
    mockedAdv.operationState.mockResolvedValue({ kind: 'clean', conflicted: [] });
    mockedSecrets.scanStagedSecrets.mockResolvedValue([]);
    mockedForge.hasForge.mockResolvedValue(false);
    mockedNotify.getNotificationOptin.mockResolvedValue(false);
  });

  it('deleteBranches deletes the remote copy first, and keeps a branch whose remote copy was refused', async () => {
    mocked.deleteRemoteBranch.mockImplementation(async (_p: string, _r: string, b: string) => {
      if (b === 'locked') throw new Error('protected branch');
    });
    mocked.deleteBranch.mockImplementation(async (_p: string, b: string) => {
      if (b === 'busy') throw new Error('checked out elsewhere');
    });
    const store = new RepoStore('/repo');
    const failed = await store.deleteBranches([
      { local: 'done', remote: 'origin/feature/done' },
      { local: 'locked', remote: 'origin/locked' },
      { local: 'busy' },
      { remote: 'upstream/theirs' },
    ]);
    expect(mocked.deleteRemoteBranch.mock.calls).toEqual([
      ['/repo', 'origin', 'feature/done'],
      ['/repo', 'origin', 'locked'],
      ['/repo', 'upstream', 'theirs'],
    ]);
    expect(mocked.deleteBranch.mock.calls).toEqual([
      ['/repo', 'done'],
      ['/repo', 'busy'],
    ]);
    expect(failed.map((f) => f.name)).toEqual(['origin/locked', 'busy']);
    expect(mocked.getStatus).toHaveBeenCalledTimes(1);
  });

  it('mergePr deletes the branch only when asked, it is ours, and nothing would be lost', async () => {
    const pr = (over: Partial<PullRequest>) =>
      ({
        number: 7,
        title: 't',
        sourceBranch: 'feature',
        targetBranch: 'main',
        fromFork: false,
        ...over,
      }) as PullRequest;
    const branch = (shorthand: string, isRemote: boolean, targetOid: string) =>
      ({
        name: shorthand,
        shorthand,
        isRemote,
        isHead: false,
        upstream: null,
        targetOid,
      }) as BranchInfo;
    mocked.deleteRemoteBranch.mockReset().mockResolvedValue(undefined);
    mocked.deleteBranch.mockReset().mockResolvedValue(undefined);
    const store = new RepoStore('/repo');
    store.remotes = [{ name: 'origin', url: 'x' }];

    // Asked, ours, local copy matches the remote one: both go.
    store.branches = [branch('feature', false, 'a1'), branch('origin/feature', true, 'a1')];
    store.prs.selectedPr = pr({});
    let out = await store.prs.mergePr('squash', true);
    expect(vi.mocked(forge.mergePr)).toHaveBeenCalledWith('/repo', 7, 'squash');
    expect(out.deleted).toEqual(['origin/feature', 'feature']);

    // The local copy has commits the remote one didn't: it stays.
    mocked.deleteBranch.mockClear();
    store.branches = [branch('feature', false, 'b2'), branch('origin/feature', true, 'a1')];
    store.prs.selectedPr = pr({});
    out = await store.prs.mergePr('squash', true);
    expect(mocked.deleteBranch).not.toHaveBeenCalled();
    expect(out.kept[0]).toMatch(/^feature \(has commits/);

    // A fork's branch, or not asked: nothing is deleted.
    mocked.deleteRemoteBranch.mockClear();
    store.prs.selectedPr = pr({ fromFork: true });
    await store.prs.mergePr('merge', true);
    store.prs.selectedPr = pr({});
    await store.prs.mergePr('merge', false);
    expect(mocked.deleteRemoteBranch).not.toHaveBeenCalled();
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

  it('the status shows as soon as it is read, without waiting for the branches', async () => {
    let branchesDone: (b: BranchInfo[]) => void = () => {};
    mocked.listBranches.mockReturnValueOnce(new Promise((r) => (branchesDone = r)));
    const store = new RepoStore('/repo');
    const done = store.refresh();
    // The branches are still being listed; the menu bar's ↑↓ needs the status.
    await vi.waitFor(() => expect(store.status?.branch).toBe('main'));
    expect(store.branches).toHaveLength(0);
    branchesDone([]);
    await done;
  });

  it('a refresh leaves a hidden History graph out of date until History shows again', async () => {
    mocked.getCommitGraph.mockResolvedValue({ commits: [], edges: [], columns: 0 });
    const store = new RepoStore('/repo');
    store.history.graph = { commits: [], edges: [], columns: 0 };
    store.view = 'changes';
    await store.refresh();
    expect(mocked.getCommitGraph).not.toHaveBeenCalled();
    await store.setView('history');
    expect(mocked.getCommitGraph).toHaveBeenCalledTimes(1);
  });

  it('a failed graph load is remembered until a load succeeds', async () => {
    mocked.getCommitGraph.mockRejectedValueOnce({ code: 'GIT_ERROR', message: 'broken pack' });
    const store = new RepoStore('/repo');
    await store.history.loadGraph();
    expect(store.history.graph).toBeNull();
    expect(store.history.graphLoading).toBe(false);
    expect(store.history.graphError).toContain('broken pack');
    mocked.getCommitGraph.mockResolvedValueOnce({ commits: [], edges: [], columns: 0 });
    await store.history.loadGraph();
    expect(store.history.graphError).toBeNull();
    expect(store.history.graph).not.toBeNull();
  });

  it('History loads 500 commits, and Load more asks for the next 500', async () => {
    const page = (n: number) => ({
      commits: Array.from({ length: n }, (_, i) => ({ oid: `c${i}` })),
      edges: [],
      columns: 1,
    });
    mocked.getCommitGraph.mockResolvedValueOnce(page(500) as never);
    const store = new RepoStore('/repo');
    await store.history.loadGraph();
    expect(mocked.getCommitGraph).toHaveBeenLastCalledWith('/repo', 500, 'branch');
    expect(store.history.hasMoreHistory).toBe(true);
    mocked.getCommitGraph.mockResolvedValueOnce(page(730) as never);
    await store.history.loadMoreHistory();
    expect(mocked.getCommitGraph).toHaveBeenLastCalledWith('/repo', 1000, 'branch');
    // Fewer than asked for: that's everything.
    expect(store.history.hasMoreHistory).toBe(false);
  });

  it('revealing an old commit loads older pages, then other branches, until it is listed', async () => {
    const page = (n: number, from = 0) => ({
      commits: Array.from({ length: n }, (_, i) => ({ oid: `c${from + i}` })),
      edges: [],
      columns: 1,
    });
    // On this branch: 500, then all 900. Over all branches: 1200 (it's there).
    mocked.getCommitGraph
      .mockResolvedValueOnce(page(500) as never)
      .mockResolvedValueOnce(page(900) as never)
      .mockResolvedValueOnce(page(1200) as never);
    mocked.getCommit.mockResolvedValue({ oid: 'c1100' } as never);
    mocked.getCommitFiles.mockResolvedValue([]);
    const store = new RepoStore('/repo');
    store.view = 'changes';
    const reveal = store.history.revealCommit('c1100');
    expect(store.history.revealing).toBe('c1100');
    await reveal;
    expect(store.view).toBe('history');
    expect(store.history.historyFilter).toBe('all');
    expect(mocked.getCommitGraph).toHaveBeenLastCalledWith('/repo', 1000, 'all');
    expect(store.history.selectedCommit).toBe('c1100');
    expect(store.history.revealing).toBeNull();
    expect(store.history.revealed).toBe(1);
  });

  it('a files-only refresh reloads just status and the operation state', async () => {
    const store = new RepoStore('/repo');
    await store.refresh('files');
    expect(mocked.getStatus).toHaveBeenCalledTimes(1);
    expect(mockedAdv.operationState).toHaveBeenCalledTimes(1);
    expect(mocked.listBranches).not.toHaveBeenCalled();
    expect(mockedAdv.listWorktrees).not.toHaveBeenCalled();
  });

  it('a background change during a refresh is refreshed afterwards, not dropped', async () => {
    const store = new RepoStore('/repo');
    const first = store.refresh();
    store.requestRefresh('files');
    expect(mocked.getStatus).toHaveBeenCalledTimes(1);
    await first;
    await vi.waitFor(() => expect(mocked.getStatus).toHaveBeenCalledTimes(2));
  });

  it('coming back to the window re-reads the files, and everything after a while', async () => {
    const store = new RepoStore('/repo');
    const request = vi.spyOn(store, 'requestRefresh').mockImplementation(() => {});
    store.refreshOnReturn();
    expect(request).not.toHaveBeenCalled(); // not loaded yet
    store.loadedOnce = true;
    store.refreshOnReturn();
    expect(request).toHaveBeenLastCalledWith('all'); // never fully loaded
    request.mockRestore();
    await store.refresh();
    const again = vi.spyOn(store, 'requestRefresh').mockImplementation(() => {});
    store.refreshOnReturn();
    expect(again).toHaveBeenLastCalledWith('files');
    store.refreshOnReturn(Date.now() + 61_000);
    expect(again).toHaveBeenLastCalledWith('all');
  });

  it('a refs change right after an action still refreshes everything', async () => {
    const store = new RepoStore('/repo');
    await store.stage('a.ts').catch(() => {});
    mocked.listBranches.mockClear();
    store.requestRefresh('all');
    await vi.waitFor(() => expect(mocked.listBranches).toHaveBeenCalledTimes(1));
  });

  it('pull requests with no linked account: a state to offer linking, not an error', async () => {
    mockedForge.listPullRequests.mockRejectedValue({
      code: 'NO_ACCOUNT',
      message: 'no linked account for this forge',
      detail: null,
    });
    const store = new RepoStore('/repo');
    store.hasForge = true;
    await store.prs.loadPullRequests();
    expect(store.prs.prNeedsAccount).toBe(true);
    expect(store.error).toBeNull();
  });

  it('a background pull-request load stays quiet when it fails off the Pull requests view', async () => {
    mockedForge.listPullRequests.mockRejectedValue({ code: 'NETWORK', message: 'offline' });
    const store = new RepoStore('/repo');
    store.hasForge = true;
    await store.prs.loadPullRequests();
    expect(store.error).toBeNull();
    store.view = 'prs';
    await store.prs.loadPullRequests();
    expect(store.error).toBe('offline');
  });

  it('an older pull-request load finishing last doesn’t overwrite a newer one', async () => {
    const pr = (n: number) => ({ number: n }) as PullRequest;
    let finishOld!: (v: PullRequest[]) => void;
    mockedForge.listPullRequests
      .mockReturnValueOnce(new Promise((r) => (finishOld = r)))
      .mockResolvedValueOnce([pr(2)]);
    const store = new RepoStore('/repo');
    store.hasForge = true;
    const old = store.prs.loadPullRequests();
    await store.prs.loadPullRequests();
    finishOld([pr(1)]);
    await old;
    expect(store.prs.pullRequests.map((p) => p.number)).toEqual([2]);
    expect(store.prs.prLoading).toBe(false);
  });

  it('a pull-request sync doesn’t strand a merged search under way, and refetches it next time', async () => {
    const pr = (n: number) => ({ number: n }) as PullRequest;
    let finishMerged!: (v: { items: PullRequest[]; next: null }) => void;
    mockedForge.listPullRequestPage.mockReturnValueOnce(
      new Promise((r) => (finishMerged = r)) as never,
    );
    mockedForge.listPullRequests.mockResolvedValue([]);
    const store = new RepoStore('/repo');
    store.hasForge = true;
    const search = store.prs.loadPrState('merged');
    await store.prs.loadPullRequests();
    finishMerged({ items: [pr(7)], next: null });
    await search;
    expect(store.prs.prOther.merged?.map((p) => p.number)).toEqual([7]);
    // Stale after the sync: asked again, it fetches, keeping the list meanwhile.
    mockedForge.listPullRequestPage.mockResolvedValueOnce({ items: [pr(8)], next: null } as never);
    const again = store.prs.loadPrState('merged');
    expect(store.prs.prOther.merged?.map((p) => p.number)).toEqual([7]);
    await again;
    expect(store.prs.prOther.merged?.map((p) => p.number)).toEqual([8]);
    await store.prs.loadPrState('merged');
    expect(mockedForge.listPullRequestPage).toHaveBeenCalledTimes(2);
  });

  it('refresh records an error message on failure', async () => {
    mocked.getStatus.mockRejectedValue({ code: 'GIT_ERROR', message: 'boom', detail: null });
    const store = new RepoStore('/repo');
    await store.refresh();
    expect(store.error).toBe('boom');
    expect(store.loading).toBe(false);
  });

  it('an error survives a background refresh until dismissed or the next action', async () => {
    const store = new RepoStore('/repo');
    store.error = 'hunk did not apply';
    // e.g. the file watcher refreshing right after the failed operation
    await store.refresh();
    expect(store.error).toBe('hunk did not apply');
  });

  it('select loads a diff for the file', async () => {
    const store = new RepoStore('/repo');
    await store.select('a.txt', false);
    expect(mocked.getFileDiffFull).toHaveBeenCalledWith('/repo', 'a.txt');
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

  it('a refresh keeps the History graph when no branch moved, and reloads after our own action', async () => {
    const store = new RepoStore('/repo');
    store.view = 'history';
    mocked.getCommitGraph.mockResolvedValue({ commits: [], edges: [], columns: 0 });
    await store.refresh();
    await store.history.loadGraph();
    expect(mocked.getCommitGraph).toHaveBeenCalledTimes(1);
    await store.refresh();
    expect(mocked.getCommitGraph).toHaveBeenCalledTimes(1);
    await store.stage('a.txt');
    expect(mocked.getCommitGraph).toHaveBeenCalledTimes(2);
  });

  it('commit scans for secrets then creates the commit when clean', async () => {
    const store = new RepoStore('/repo');
    const committed = await store.commit('a message');
    expect(committed).toBe(true);
    expect(mockedSecrets.scanStagedSecrets).toHaveBeenCalledWith('/repo');
    expect(mocked.createCommit).toHaveBeenCalledWith('/repo', 'a message', null, true);
  });

  it('commit is held when secrets are found', async () => {
    mockedSecrets.scanStagedSecrets.mockResolvedValue([
      { ruleId: 'aws', ruleName: 'AWS', confidence: 'high', file: 'a', line: 1, snippet: '••' },
    ]);
    const store = new RepoStore('/repo');
    const committed = await store.commit('msg');
    expect(committed).toBe(false);
    expect(store.secretFindings).toHaveLength(1);
    expect(mocked.createCommit).not.toHaveBeenCalled();
  });

  it('commit with force bypasses the secret scan', async () => {
    mockedSecrets.scanStagedSecrets.mockResolvedValue([
      { ruleId: 'aws', ruleName: 'AWS', confidence: 'high', file: 'a', line: 1, snippet: '••' },
    ]);
    const store = new RepoStore('/repo');
    const committed = await store.commit('msg', true);
    expect(committed).toBe(true);
    expect(mockedSecrets.scanStagedSecrets).not.toHaveBeenCalled();
    expect(mocked.createCommit).toHaveBeenCalledWith('/repo', 'msg', null, true);
  });

  it('commit forwards a chosen author identity', async () => {
    const store = new RepoStore('/repo');
    const author = { name: 'Work Me', email: 'work@example.com' };
    await store.commit('as work', false, author);
    expect(mocked.createCommit).toHaveBeenCalledWith('/repo', 'as work', author, true);
  });

  it('a hook that stops the commit is kept for the commit box, not shown as an error', async () => {
    mocked.createCommit.mockRejectedValueOnce({
      code: 'HOOK_FAILED',
      message: 'The pre-commit hook stopped it.',
      detail: 'eslint: 1 error',
    });
    const store = new RepoStore('/repo');
    const committed = await store.commit('msg');
    expect(committed).toBe(false);
    expect(store.error).toBeNull();
    expect(store.hookFailure).toEqual({
      hook: 'pre-commit',
      message: 'The pre-commit hook stopped it.',
      output: 'eslint: 1 error',
    });
    await store.commit('msg', true, null, false);
    expect(mocked.createCommit).toHaveBeenLastCalledWith('/repo', 'msg', null, false);
    expect(store.hookFailure).toBeNull();
  });

  it('a scan failure does not block the commit', async () => {
    mockedSecrets.scanStagedSecrets.mockRejectedValue({ message: 'scan boom' });
    const store = new RepoStore('/repo');
    const committed = await store.commit('msg');
    expect(committed).toBe(true);
    expect(mocked.createCommit).toHaveBeenCalled();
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

  it('refresh loads stashes', async () => {
    mockedAdv.stashList.mockResolvedValue([{ index: 0, message: 'wip', oid: 'abc' }]);
    const store = new RepoStore('/repo');
    await store.refresh();
    expect(store.stashes).toHaveLength(1);
    expect(store.stashes[0].message).toBe('wip');
  });

  it('stashSave calls backend then refreshes', async () => {
    const store = new RepoStore('/repo');
    await store.stashSave('my wip', true);
    expect(mockedAdv.stashSave).toHaveBeenCalledWith('/repo', 'my wip', true);
    expect(mocked.getStatus).toHaveBeenCalled();
  });

  it('cherryPick returns the new oid', async () => {
    mockedAdv.cherryPick.mockResolvedValue('newoid');
    const store = new RepoStore('/repo');
    const result = await store.cherryPick('src');
    expect(mockedAdv.cherryPick).toHaveBeenCalledWith('/repo', 'src');
    expect(result).toBe('newoid');
  });

  it('cherryPick returns null on conflict', async () => {
    mockedAdv.cherryPick.mockResolvedValue(null);
    const store = new RepoStore('/repo');
    expect(await store.cherryPick('src')).toBeNull();
  });

  it('runRebase forwards base and todos and clears selection', async () => {
    mockedAdv.runRebase.mockResolvedValue({ newTip: 't', rewritten: 2 });
    const store = new RepoStore('/repo');
    await store.select('a.txt', false);
    const todos = [{ oid: 'x', action: 'pick' as const, message: null }];
    await store.runRebase('base', todos);
    expect(mockedAdv.runRebase).toHaveBeenCalledWith('/repo', 'base', todos);
    expect(store.selection).toBeNull();
  });

  it('refresh enters conflict mode when the operation reports conflicts', async () => {
    mockedAdv.operationState.mockResolvedValue({ kind: 'merge', conflicted: ['a.txt'] });
    const store = new RepoStore('/repo');
    await store.refresh();
    expect(store.inConflict).toBe(true);
    expect(store.operation.kind).toBe('merge');
  });

  it('resolveConflict writes and refreshes', async () => {
    const store = new RepoStore('/repo');
    await store.resolveConflict('a.txt', 'resolved\n');
    expect(mockedAdv.resolveConflict).toHaveBeenCalledWith('/repo', 'a.txt', 'resolved\n');
    expect(mocked.getStatus).toHaveBeenCalled();
  });

  it('continueOperation calls backend and clears the active conflict', async () => {
    mockedAdv.continueOperation.mockResolvedValue('newmerge');
    const store = new RepoStore('/repo');
    await store.continueOperation();
    expect(mockedAdv.continueOperation).toHaveBeenCalledWith('/repo');
    expect(store.activeConflict).toBeNull();
  });

  it('abortOperation calls backend', async () => {
    const store = new RepoStore('/repo');
    await store.abortOperation();
    expect(mockedAdv.abortOperation).toHaveBeenCalledWith('/repo');
  });

  it('detects a forge on refresh', async () => {
    mockedForge.hasForge.mockResolvedValue(true);
    const store = new RepoStore('/repo');
    await store.refresh();
    expect(store.hasForge).toBe(true);
  });

  it('loadPullRequests populates PRs when a forge is present', async () => {
    mockedForge.hasForge.mockResolvedValue(true);
    mockedForge.listPullRequests.mockResolvedValue([
      {
        number: 1,
        title: 'PR',
        state: 'open',
        author: 'me',
        sourceBranch: 'feat',
        targetBranch: 'main',
        webUrl: 'u',
        draft: false,
        body: '',
        createdAt: '',
        updatedAt: '',
        labels: [],
        requestedReviewers: [],
        commentCount: null,
        hasConflicts: null,
      },
    ]);
    const store = new RepoStore('/repo');
    await store.refresh();
    await store.prs.loadPullRequests();
    expect(store.prs.pullRequests).toHaveLength(1);
  });

  it('loadPullRequests sets prLoaded even with zero PRs (no re-fetch loop)', async () => {
    mockedForge.hasForge.mockResolvedValue(true);
    mockedForge.listPullRequests.mockResolvedValue([]);
    const store = new RepoStore('/repo');
    await store.refresh(); // sets hasForge = true
    await store.prs.loadPullRequests();
    expect(store.prs.pullRequests).toHaveLength(0);
    // The one-shot flag is set so the panel's auto-load effect won't loop.
    expect(store.prs.prLoaded).toBe(true);
  });

  it('refresh sets loadedOnce even on failure (no retry loop)', async () => {
    mocked.getStatus.mockRejectedValue({ code: 'X', message: 'boom', detail: null });
    const store = new RepoStore('/repo');
    await store.refresh();
    expect(store.loadedOnce).toBe(true);
    expect(store.status).toBeNull();
  });

  it('selectPr loads comments, CI and file diffs', async () => {
    mockedForge.getPrComments.mockResolvedValue([
      { id: '1', author: 'a', body: 'hi', path: null, line: null, createdAt: '' },
    ]);
    mockedForge.getCiStatus.mockResolvedValue({ state: 'success', checks: [] });
    mockedForge.getPrDiff.mockResolvedValue([
      { path: 'a.txt', oldPath: null, status: 'modified', binary: false, hunks: [] },
    ]);
    const store = new RepoStore('/repo');
    const pr = {
      number: 2,
      title: 'T',
      state: 'open',
      author: 'me',
      sourceBranch: 'feat',
      targetBranch: 'main',
      webUrl: 'u',
      draft: false,
      body: '',
      createdAt: '',
      updatedAt: '',
      labels: [],
      requestedReviewers: [],
      commentCount: null,
      hasConflicts: null,
    };
    await store.prs.selectPr(pr);
    expect(store.prs.selectedPr?.number).toBe(2);
    expect(store.prs.prComments).toHaveLength(1);
    expect(store.prs.prCiStatus?.state).toBe('success');
    expect(store.prs.prDiffs).toHaveLength(1);
    // First file auto-selected.
    expect(store.prs.prSelectedFile).toBe('a.txt');
    expect(store.prs.prCurrentDiff?.path).toBe('a.txt');
  });

  it('Refresh fetches the list and the selected pull request again, keeping it shown meanwhile', async () => {
    const pr = {
      number: 3,
      title: 'T',
      state: 'open',
      author: 'me',
      sourceBranch: 'b3',
      targetBranch: 'main',
      webUrl: 'u',
      draft: false,
      body: '',
      createdAt: '',
      updatedAt: '',
      labels: [],
      requestedReviewers: [],
      commentCount: null,
      hasConflicts: null,
    } as PullRequest;
    mockedForge.getPrComments.mockResolvedValue([]);
    mockedForge.getPrDiff.mockResolvedValue([]);
    mockedForge.getCiStatus.mockResolvedValue({ state: 'pending', checks: [] });
    mockedForge.listPullRequests.mockResolvedValue([pr]);
    const store = new RepoStore('/repo');
    store.hasForge = true;
    await store.prs.selectPr(pr);
    mockedForge.getCiStatus.mockResolvedValue({ state: 'success', checks: [] });
    const done = store.prs.refreshPullRequests();
    // Still showing what it had while the fresh copy loads.
    expect(store.prs.prCiStatus?.state).toBe('pending');
    await done;
    expect(mockedForge.listPullRequests).toHaveBeenCalled();
    expect(store.prs.prCiStatus?.state).toBe('success');
  });

  it('checking out a commit remembers the branch to go back to, until you do', async () => {
    const store = new RepoStore('/repo');
    vi.spyOn(store, 'refresh').mockResolvedValue();
    store.status = {
      branch: 'feature',
      upstream: null,
      ahead: 0,
      behind: 0,
      detached: false,
      staged: [],
      unstaged: [],
    } as RepoStatus;
    mockedAdv.checkoutCommit.mockResolvedValue(undefined as never);
    await store.checkoutCommit('abc');
    expect(store.detachedFrom).toBe('feature');
    // A second checkout from the detached commit still goes back to feature.
    store.status = { ...store.status!, branch: null, detached: true };
    await store.checkoutCommit('def');
    expect(store.detachedFrom).toBe('feature');
    mocked.checkoutBranch.mockResolvedValue(undefined as never);
    await store.checkout('feature');
    expect(store.detachedFrom).toBeNull();
  });

  it('Undo last commit puts its message back in an empty commit box, and refuses with nothing to undo', async () => {
    const store = new RepoStore('/undo-repo');
    vi.spyOn(store, 'refresh').mockResolvedValue();
    store.status = {
      branch: 'main',
      upstream: null,
      ahead: 1,
      behind: 0,
      detached: false,
      staged: [],
      unstaged: [],
    } as RepoStatus;
    // Nothing unpushed: refused, with a reason.
    expect(await store.undoLastCommit()).toBeNull();
    expect(store.error).toMatch(/pushed/);
    store.unpushed = [{ oid: 'abc', shortOid: 'abc', summary: 'Fix it' } as never];
    mockedAdv.undoLastCommit.mockResolvedValue('Fix it\n\nBecause');
    const before = store.draftVersion;
    expect(await store.undoLastCommit()).toMatchObject({ oid: expect.any(String) });
    expect(mockedAdv.undoLastCommit).toHaveBeenCalledWith('/undo-repo', 'abc');
    expect(getCommitDraft('/undo-repo')).toBe('Fix it\n\nBecause');
    expect(store.draftVersion).toBe(before + 1);
    // A message being written is kept.
    setCommitDraft('/undo-repo', 'Mine');
    await store.undoLastCommit();
    expect(getCommitDraft('/undo-repo')).toBe('Mine');
  });

  it('fetches checks again only for pull requests whose checks are still running', async () => {
    const pr = (number: number) =>
      ({ number, sourceBranch: `b${number}`, state: 'open' }) as unknown as PullRequest;
    const check = (status: string) => ({
      name: 'build',
      status,
      url: null,
      summary: null,
      durationSecs: null,
    });
    const store = new RepoStore('/repo');
    store.prs.prRowInfo = {
      1: { ci: { state: 'pending', checks: [check('pending')] }, details: null },
      2: { ci: { state: 'success', checks: [check('success')] }, details: null },
    };
    mockedForge.getCiStatus.mockClear();
    mockedForge.getCiStatus.mockResolvedValue({ state: 'success', checks: [check('success')] });
    await store.prs.refreshRunningChecks([pr(1), pr(2)]);
    expect(mockedForge.getCiStatus).toHaveBeenCalledTimes(1);
    expect(mockedForge.getCiStatus).toHaveBeenCalledWith('/repo', 'b1');
    expect(store.prs.prRowInfo[1].ci?.checks[0].status).toBe('success');
  });

  it('going back to a pull request shows it from the cache, refreshing it once it has aged', async () => {
    mockedForge.getPrComments.mockResolvedValue([]);
    mockedForge.getCiStatus.mockResolvedValue({ state: 'pending', checks: [] });
    mockedForge.getPrDiff.mockResolvedValue([]);
    const store = new RepoStore('/repo');
    const pr = (number: number) => ({
      number,
      title: 'T',
      state: 'open',
      author: 'me',
      sourceBranch: `b${number}`,
      targetBranch: 'main',
      webUrl: 'u',
      draft: false,
      body: '',
      createdAt: '',
      updatedAt: '',
      labels: [],
      requestedReviewers: [],
      commentCount: null,
      hasConflicts: null,
    });
    await store.prs.selectPr(pr(1));
    await store.prs.selectPr(pr(2));
    mockedForge.getCiStatus.mockClear();
    // Straight back: shown from the cache, nothing fetched.
    await store.prs.selectPr(pr(1));
    expect(store.prs.prCiStatus?.state).toBe('pending');
    expect(store.prs.prDiffLoading).toBe(false);
    expect(mockedForge.getCiStatus).not.toHaveBeenCalled();
    // Later: shown at once, then refreshed in the background.
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(Date.now() + 60_000);
    mockedForge.getCiStatus.mockResolvedValue({ state: 'success', checks: [] });
    const done = store.prs.selectPr(pr(2));
    expect(store.prs.prCiStatus?.state).toBe('pending');
    expect(store.prs.prDiffLoading).toBe(false);
    await done;
    expect(store.prs.prCiStatus?.state).toBe('success');
    vi.useRealTimers();
  });

  it('setNotifications persists the opt-in', async () => {
    const store = new RepoStore('/repo');
    await store.setNotifications(true);
    expect(store.notificationsEnabled).toBe(true);
    expect(mockedNotify.setNotificationOptin).toHaveBeenCalledWith('/repo', true);
  });

  it('compareWith stores the comparison against HEAD', async () => {
    mocked.compareBranches.mockResolvedValue({
      base: 'HEAD',
      compare: 'feature',
      ahead: 2,
      behind: 1,
      aheadCommits: [],
      behindCommits: [],
      mergeBase: null,
      sinceSplit: true,
      files: [],
    });
    const store = new RepoStore('/repo');
    await store.compare.compareWith('feature');
    expect(mocked.compareBranches).toHaveBeenCalledWith('/repo', 'HEAD', 'feature', true);
    expect(store.compare.comparison?.ahead).toBe(2);
    store.compare.closeComparison();
    expect(store.compare.comparison).toBeNull();
    expect(store.compare.comparing).toBeNull();
  });

  it('a comparison loads each file diff once, and drops a stale result', async () => {
    mocked.compareFileDiff.mockResolvedValue({ path: 'a.ts' } as never);
    let resolveFirst!: (v: never) => void;
    mocked.compareBranches
      .mockReturnValueOnce(new Promise((r) => (resolveFirst = r)))
      .mockResolvedValueOnce({ base: 'main', compare: 'b', files: [] } as never);
    const store = new RepoStore('/repo');
    const first = store.compare.openComparison('main', 'a');
    await store.compare.openComparison('main', 'b', false);
    resolveFirst({ base: 'main', compare: 'a', files: [] } as never);
    await first;
    expect(store.compare.comparison?.compare).toBe('b');
    await store.compare.loadComparisonDiff('a.ts');
    await store.compare.loadComparisonDiff('a.ts');
    expect(mocked.compareFileDiff).toHaveBeenCalledTimes(1);
    expect(mocked.compareFileDiff).toHaveBeenCalledWith('/repo', 'main', 'b', false, 'a.ts');
    expect(store.compare.comparisonDiffs['a.ts']).toEqual({ path: 'a.ts' });
  });

  it('useRepo returns a stable per-path instance', () => {
    const a = useRepo('/repo-a');
    const b = useRepo('/repo-b');
    expect(useRepo('/repo-a')).toBe(a);
    expect(a).not.toBe(b);
  });
});

describe('switch to main', () => {
  function local(shorthand: string) {
    return {
      name: `refs/heads/${shorthand}`,
      shorthand,
      isHead: false,
      isRemote: false,
      upstream: null,
      targetOid: null,
    };
  }

  it('finds the base branch, else main or master', () => {
    const repo = new RepoStore('/r');
    expect(repo.mainBranch).toBeNull();
    repo.branches = [local('master'), local('dev')];
    expect(repo.mainBranch).toBe('master');
    repo.branches = [local('master'), local('trunk')];
    repo.remoteOverview = {
      latest: null,
      base: 'trunk',
      baseRef: 'trunk',
      onBase: false,
      baseBehind: 0,
      baseAhead: 0,
      lastFetched: null,
    };
    expect(repo.mainBranch).toBe('trunk');
  });

  it('checks it out unless already there', async () => {
    const repo = new RepoStore('/r');
    repo.branches = [local('main'), local('dev')];
    const checkout = vi.spyOn(repo, 'checkout').mockResolvedValue();
    repo.status = {
      branch: 'dev',
      upstream: null,
      ahead: 0,
      behind: 0,
      detached: false,
      staged: [],
      unstaged: [],
    };
    expect(await repo.switchToMain()).toBe('switched');
    expect(checkout).toHaveBeenCalledWith('main');
    repo.status = { ...repo.status, branch: 'main' };
    expect(await repo.switchToMain()).toBe('already');
    expect(checkout).toHaveBeenCalledTimes(1);
  });

  it('branch stats come quickly, then again once the merge checks are done', async () => {
    vi.clearAllMocks();
    const repo = new RepoStore('/code/web');
    const quick = { name: 'feature/x', mergeState: null, mergeChecking: true } as BranchStats;
    const done = { name: 'feature/x', mergeState: 'squashed', mergeChecking: false } as BranchStats;
    let finishChecks!: (n: number) => void;
    mocked.branchStatsQuick.mockResolvedValueOnce([quick]).mockResolvedValueOnce([done]);
    mocked.checkBranchMerges.mockReturnValue(new Promise((r) => (finishChecks = r)));
    const load = repo.loadBranchStats();
    await vi.waitFor(() => expect(repo.branchStats).toEqual([quick]));
    // A second call while it runs shares it rather than starting its own.
    const again = repo.loadBranchStats();
    finishChecks(1);
    mocked.branchStatsQuick.mockResolvedValue([done]);
    mocked.checkBranchMerges.mockResolvedValue(0);
    await Promise.all([load, again]);
    expect(repo.branchStats).toEqual([done]);
    // The first check, then one more pass for the call made meanwhile
    // (nothing left to check, so no second check).
    expect(mocked.checkBranchMerges).toHaveBeenCalledTimes(1);
  });

  it('skips the merge checks when none are pending', async () => {
    vi.clearAllMocks();
    const repo = new RepoStore('/code/web');
    mocked.branchStatsQuick.mockResolvedValue([
      { name: 'main', mergeState: null, mergeChecking: false } as BranchStats,
    ]);
    await repo.loadBranchStats();
    expect(mocked.checkBranchMerges).not.toHaveBeenCalled();
  });
});

describe('currentComparison', () => {
  const status = (over: Partial<RepoStatus>): RepoStatus =>
    ({
      branch: 'main',
      upstream: 'origin/main',
      ahead: 0,
      behind: 0,
      detached: false,
      staged: [],
      unstaged: [],
      ...over,
    }) as RepoStatus;
  const overview = (onBase: boolean) =>
    ({
      latest: null,
      base: 'main',
      baseRef: 'origin/main',
      onBase,
      baseBehind: 0,
      baseAhead: 0,
      lastFetched: null,
    }) as RemoteOverview;

  it('compares a feature branch with main', () => {
    const repo = new RepoStore('/r');
    repo.status = status({ branch: 'feature/x', upstream: 'origin/feature/x', ahead: 1 });
    repo.remoteOverview = overview(false);
    expect(repo.compare.currentComparison).toEqual({ base: 'origin/main', compare: 'feature/x' });
  });

  it('compares main with its remote copy when it has commits to push or pull', () => {
    const repo = new RepoStore('/r');
    repo.remoteOverview = overview(true);
    repo.status = status({ ahead: 3 });
    expect(repo.compare.currentComparison).toEqual({ base: 'origin/main', compare: 'main' });
    repo.status = status({ behind: 1 });
    expect(repo.compare.currentComparison).toEqual({ base: 'origin/main', compare: 'main' });
    repo.status = status({});
    expect(repo.compare.currentComparison).toBeNull();
    repo.status = status({ ahead: 3, detached: true });
    expect(repo.compare.currentComparison).toBeNull();
  });
});

describe('autoFetch', () => {
  it('fetches quietly from the sync remote, and is skipped without a remote or while busy', async () => {
    const repo = new RepoStore('/repo');
    const refresh = vi.spyOn(repo, 'requestRefresh').mockImplementation(() => {});
    vi.mocked(git.fetch)
      .mockReset()
      .mockResolvedValue(undefined as never);
    repo.remotes = [];
    expect(await repo.autoFetch()).toBe(false);
    repo.remotes = [{ name: 'upstream', url: 'x' }];
    repo.busy = true;
    expect(await repo.autoFetch()).toBe(false);
    repo.busy = false;
    expect(await repo.autoFetch()).toBe(true);
    expect(git.fetch).toHaveBeenCalledWith('/repo', 'upstream');
    expect(repo.busy).toBe(false);
    expect(refresh).toHaveBeenCalledWith('all');
    // A failure says nothing.
    vi.mocked(git.fetch).mockRejectedValueOnce(new Error('offline'));
    expect(await repo.autoFetch()).toBe(false);
    expect(repo.error).toBeNull();
    expect(repo.autoFetchTriedAt).toBeGreaterThan(0);
  });
});
