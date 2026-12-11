/**
 * The Changes view on a branch whose pull request was merged (squashed, say)
 * and whose remote branch was then deleted: not "local only" with commits to
 * publish, but merged, with a way back to the base that deletes the branch.
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, within } from '@testing-library/svelte';
import type { RepoStatus, StatusEntry, UnpushedCommit } from '$lib/types';

vi.mock('$lib/commands/credentials', () => ({
  listAccounts: vi.fn().mockResolvedValue([]),
}));

import ChangesView from '$lib/components/ChangesView.svelte';
import { RepoStore } from '$lib/stores/repo.svelte';
import { __resetPanelsStore } from '$lib/stores/panels.svelte';

const commit = (oid: string, summary: string) =>
  ({
    oid,
    shortOid: oid,
    summary,
    body: '',
    author: 'Jo',
    authorEmail: 'jo@acme.com',
    timestamp: Math.floor(Date.now() / 1000) - 3600,
    parents: [],
    additions: 3,
    deletions: 1,
  }) as unknown as UnpushedCommit;

function setup(merged: boolean, unstaged: StatusEntry[] = []) {
  const repo = new RepoStore('/repo');
  repo.status = {
    branch: 'feature/widgets',
    upstream: null,
    ahead: 0,
    behind: 0,
    detached: false,
    staged: [],
    unstaged,
    upstreamGone: true,
    mergedInto: merged ? 'origin/main' : null,
    baseBranch: merged ? 'main' : null,
  } as RepoStatus;
  repo.remotes = [{ name: 'origin', url: 'git@gitlab.com:acme/web.git' }];
  repo.unpushed = [commit('bbb2222', 'Second'), commit('aaa1111', 'First')];
  const leave = vi
    .spyOn(repo, 'leaveMergedBranch')
    .mockResolvedValue({ branch: 'feature/widgets', base: 'main', pulled: 2 });
  const push = vi.spyOn(repo, 'push').mockResolvedValue();
  render(ChangesView, { props: { repo } });
  return { repo, leave, push };
}

const edited = {
  path: 'a.ts',
  origPath: null,
  status: 'modified',
  staged: false,
  unstaged: true,
  additions: 1,
  deletions: 0,
} as StatusEntry;

describe('A merged branch deleted on the remote', () => {
  beforeEach(() => {
    localStorage.clear();
    __resetPanelsStore();
  });

  it('says it is merged, not local only, and offers to switch to main and delete it', async () => {
    const { leave, push } = setup(true);
    const msg = screen.getByRole('status');
    expect(msg).toHaveTextContent('Merged into main');
    expect(msg).toHaveTextContent('Everything on feature/widgets is in origin/main');
    expect(msg).toHaveTextContent('GitLab deleted the branch');
    expect(screen.queryByText(/local only/)).toBeNull();
    expect(screen.queryByRole('button', { name: /Publish/ })).toBeNull();
    await fireEvent.click(
      within(msg).getByRole('button', { name: 'Switch to main and delete branch' }),
    );
    expect(leave).toHaveBeenCalled();
    expect(push).not.toHaveBeenCalled();
  });

  it('with uncommitted changes, keeps the cards: nothing to push, and the way back on the remote card', async () => {
    const { leave } = setup(true, [edited]);
    expect(screen.queryByText('Merged into main')).toBeNull();
    const committed = screen
      .getByRole('button', { name: /^Show or hide Committed/ })
      .closest('section') as HTMLElement;
    expect(committed).toHaveTextContent('already in origin/main');
    expect(committed).not.toHaveTextContent('not on GitLab');
    expect(within(committed).queryByRole('button', { name: /Push|Publish/ })).toBeNull();
    const remote = screen
      .getByRole('button', { name: 'Show or hide On GitLab' })
      .closest('section') as HTMLElement;
    expect(remote).toHaveTextContent('merged into main, branch deleted');
    expect(remote).toHaveTextContent('Deleted after it was merged');
    await fireEvent.click(
      within(remote).getByRole('button', { name: 'Switch to main and delete branch' }),
    );
    expect(leave).toHaveBeenCalled();
  });

  it('deleted before it was merged: its commits are listed, to push again', async () => {
    const { push } = setup(false);
    expect(screen.queryByText(/Merged into/)).toBeNull();
    expect(screen.queryByText(/local only/)).toBeNull();
    const committed = screen
      .getByRole('button', { name: /^Show or hide Committed/ })
      .closest('section') as HTMLElement;
    expect(committed).toHaveTextContent('First');
    const remote = screen
      .getByRole('button', { name: 'Show or hide On GitLab' })
      .closest('section') as HTMLElement;
    expect(remote).toHaveTextContent('branch deleted there');
    await fireEvent.click(within(committed).getByRole('button', { name: /Push again 2/ }));
    expect(push).toHaveBeenCalledWith('origin');
  });
});
