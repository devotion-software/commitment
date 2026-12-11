/**
 * Undo on the notices after destructive actions: a deleted stash or branch
 * comes back, a merge or Undo commit can be taken back, and Undo is only
 * offered when going back can't lose uncommitted changes.
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { useToast } from '$lib/stores/toast.svelte';
import { RepoStore } from '$lib/stores/repo.svelte';
import { undoLastCommitWithNotice } from '$lib/util/undoNotice';
import * as git from '$lib/commands/git';
import * as adv from '$lib/commands/advanced';
import type { RepoStatus } from '$lib/types';

vi.mock('$lib/commands/git', async (orig) => ({
  ...(await orig<typeof import('$lib/commands/git')>()),
  getCommit: vi.fn(async (_p: string, rev: string) => ({ oid: `tip-of-${rev}` })),
  deleteBranch: vi.fn(async () => {}),
  createBranch: vi.fn(async () => {}),
  restoreRef: vi.fn(async () => {}),
}));
vi.mock('$lib/commands/advanced', async (orig) => ({
  ...(await orig<typeof import('$lib/commands/advanced')>()),
  stashRestore: vi.fn(async () => {}),
  resetToCommit: vi.fn(async () => {}),
  undoLastCommit: vi.fn(async () => 'Latest\n'),
}));

function store(dirty = false) {
  const repo = new RepoStore('/repo');
  vi.spyOn(repo, 'refresh').mockResolvedValue();
  repo.status = {
    branch: 'main',
    detached: false,
    staged: [],
    unstaged: dirty ? [{ path: 'a.txt' }] : [],
    ahead: 1,
    behind: 0,
  } as unknown as RepoStatus;
  return repo;
}

const lastAction = () => {
  const t = useToast().toasts.at(-1);
  return t?.action ?? null;
};

describe('Undo notices', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    for (const t of [...useToast().toasts]) useToast().dismiss(t.id);
  });

  it('deleted branches are made again where they pointed', async () => {
    const repo = store();
    await repo.deleteBranches([{ local: 'spike' }, { local: 'old' }]);
    expect(repo.deletedTips).toEqual({
      spike: 'tip-of-refs/heads/spike',
      old: 'tip-of-refs/heads/old',
    });
    await repo.restoreBranches(repo.deletedTips);
    expect(git.createBranch).toHaveBeenCalledWith('/repo', 'spike', 'tip-of-refs/heads/spike');
    expect(git.createBranch).toHaveBeenCalledWith('/repo', 'old', 'tip-of-refs/heads/old');
  });

  it('a dropped stash goes back with its message', async () => {
    const repo = store();
    await repo.stashRestore({ oid: 's1', summary: 'wip', branch: 'main' } as never);
    expect(adv.stashRestore).toHaveBeenCalledWith('/repo', 's1', 'On main: wip');
  });

  it('a merge or rebase can be undone only with nothing uncommitted', async () => {
    expect(await store().undoPoint()).toBe('tip-of-HEAD');
    expect(await store(true).undoPoint()).toBeNull();
    await store().undoTo('tip-of-HEAD');
    // Through the guarded restore, which refuses to overwrite untracked files.
    expect(git.restoreRef).toHaveBeenCalledWith('/repo', 'HEAD', 'tip-of-HEAD', false);
  });

  it('Undo commit’s notice makes the commit again', async () => {
    const repo = store();
    repo.unpushed = [{ oid: 'c1', summary: 'Latest' } as never];
    await undoLastCommitWithNotice(useToast(), repo, 'Latest');
    const action = lastAction();
    expect(action?.label).toBe('Undo');
    action!.onClick();
    await vi.waitFor(() => expect(adv.resetToCommit).toHaveBeenCalledWith('/repo', 'c1', 'soft'));
  });
});
