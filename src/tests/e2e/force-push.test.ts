/**
 * Force push: offered where a plain push would be refused (the branch and
 * its remote copy have gone their own ways, usually after a rebase), and
 * suggested when a rebase finishes on a branch that was already pushed.
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, within } from '@testing-library/svelte';
import type { RepoStatus, UnpushedCommit } from '$lib/types';

vi.mock('$lib/commands/credentials', () => ({
  listAccounts: vi.fn().mockResolvedValue([]),
}));

import ChangesView from '$lib/components/ChangesView.svelte';
import ConflictView from '$lib/components/ConflictView.svelte';
import { RepoStore } from '$lib/stores/repo.svelte';
import { __resetPanelsStore } from '$lib/stores/panels.svelte';
import { useToast } from '$lib/stores/toast.svelte';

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

const status = (ahead: number, behind: number, upstreamRewritten = true) =>
  ({
    branch: 'feature/x',
    upstream: 'origin/feature/x',
    ahead,
    behind,
    detached: false,
    staged: [],
    unstaged: [],
    upstreamGone: false,
    upstreamRewritten,
  }) as unknown as RepoStatus;

function repoWith(ahead: number, behind: number, rewritten = true) {
  const repo = new RepoStore('/repo');
  repo.status = status(ahead, behind, rewritten);
  repo.remotes = [{ name: 'origin', url: 'git@github.com:acme/web.git' }];
  repo.unpushed = [commit('bbb2222', 'Second'), commit('aaa1111', 'First')];
  return repo;
}

const committedCard = () =>
  screen.getByRole('button', { name: /^Show or hide Committed/ }).closest('section') as HTMLElement;

describe('Force push', () => {
  beforeEach(() => {
    localStorage.clear();
    __resetPanelsStore();
  });

  it('is offered in place of Push once the branch and its remote copy have diverged', async () => {
    const repo = repoWith(2, 3);
    const push = vi.spyOn(repo, 'push').mockResolvedValue();
    render(ChangesView, { props: { repo } });
    expect(repo.needsForcePush).toBe(true);
    const card = committedCard();
    expect(within(card).queryByRole('button', { name: /^↑ Push/ })).toBeNull();
    await fireEvent.click(within(card).getByRole('button', { name: /Force push 2/ }));
    // The page asks to confirm before anything is pushed.
    expect(repo.forcePushPending).toEqual({ branch: 'feature/x', remote: 'origin' });
    expect(push).not.toHaveBeenCalled();
  });

  it("isn't the main action when a teammate pushed: Pull is", async () => {
    const repo = repoWith(2, 3, false);
    const pull = vi.spyOn(repo, 'pull').mockResolvedValue({ kind: 'merged' } as never);
    render(ChangesView, { props: { repo } });
    expect(repo.needsForcePush).toBe(false);
    const card = committedCard();
    expect(within(card).queryByRole('button', { name: /Force push/ })).toBeNull();
    expect(within(card).queryByRole('button', { name: /^↑ Push/ })).toBeNull();
    await fireEvent.click(within(card).getByRole('button', { name: /Pull 3 first/ }));
    expect(pull).toHaveBeenCalledWith('origin');
  });

  it('is not offered when a plain push will do', () => {
    const repo = repoWith(2, 0);
    render(ChangesView, { props: { repo } });
    expect(repo.needsForcePush).toBe(false);
    expect(within(committedCard()).queryByRole('button', { name: /Force push/ })).toBeNull();
    expect(within(committedCard()).getByRole('button', { name: /Push 2/ })).toBeInTheDocument();
  });

  it('is suggested when a rebase of a pushed branch finishes', async () => {
    const repo = repoWith(0, 0);
    repo.operation = {
      kind: 'rebase',
      conflicted: [],
      rebase: {
        branch: 'feature/x',
        onto: 'main',
        step: 2,
        steps: 2,
        commit: 'abc1234',
        summary: 'Second',
      },
    };
    vi.spyOn(repo, 'continueOperation').mockImplementation(async () => {
      repo.operation = { kind: 'clean', conflicted: [], rebase: null };
      repo.status = status(2, 2);
    });
    render(ConflictView, { props: { repo } });
    await fireEvent.click(screen.getByRole('button', { name: 'Continue' }));
    const t = useToast().toasts.at(-1)!;
    expect(t.message).toMatch(
      /^Rebased feature\/x onto main\. origin\/feature\/x still has the old commits: force push/,
    );
    expect(t.action?.label).toBe('Force push');
    t.action!.onClick();
    expect(repo.forcePushPending).toEqual({ branch: 'feature/x', remote: 'origin' });
  });
});
