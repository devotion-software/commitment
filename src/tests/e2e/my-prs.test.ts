/**
 * My pull requests: every saved repository's pull requests of yours (with
 * checks) and ones waiting for your review, from the my_pull_requests command.
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, within } from '@testing-library/svelte';
import { invoke } from '@tauri-apps/api/core';
import type { MyPullRequest, MyPullRequests, PullRequest } from '$lib/types';
import MyPullRequestsPage from '$lib/components/MyPullRequestsPage.svelte';
import { __resetMyPrs } from '$lib/stores/myPrs.svelte';

const mockInvoke = vi.mocked(invoke);

function pr(number: number, title: string, extra: Partial<PullRequest> = {}): PullRequest {
  return {
    number,
    title,
    state: 'open',
    author: 'me',
    sourceBranch: `feature/${number}`,
    targetBranch: 'main',
    webUrl: `https://gitlab.example.com/g/r/-/merge_requests/${number}`,
    draft: false,
    body: '',
    createdAt: '2026-12-01T10:00:00Z',
    updatedAt: '2026-12-02T10:00:00Z',
    labels: [],
    requestedReviewers: [],
    commentCount: null,
    hasConflicts: null,
    ...extra,
  };
}

const data: MyPullRequests = {
  items: [
    {
      repoPath: '/r/ifas',
      repoName: 'ifas',
      role: 'author',
      pr: pr(115, 'Squad lists improvements'),
      ci: {
        state: 'failure',
        checks: [
          { name: 'unit', status: 'success', url: null, summary: null, durationSecs: null },
          { name: 'e2e', status: 'failure', url: null, summary: null, durationSecs: null },
        ],
      },
    },
    {
      repoPath: '/r/fas',
      repoName: 'fas-platform',
      role: 'reviewer',
      pr: pr(42, 'Breadcrumb fix', { author: 'sam' }),
      ci: null,
    },
  ],
  problems: [
    { repoPath: '/r/old', repoName: 'old-repo', message: 'No account linked for bitbucket.org.' },
  ],
};

describe('My pull requests page', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    __resetMyPrs();
    mockInvoke.mockImplementation(async (cmd: string) =>
      cmd === 'my_pull_requests' ? data : null,
    );
  });

  it('groups yours (with checks) and ones waiting for your review, and says what it could not check', async () => {
    render(MyPullRequestsPage, { props: { onOpen: vi.fn() } });
    const mine = await screen.findByRole('option', { name: /Squad lists improvements/ });
    expect(mine).toHaveTextContent('ifas');
    expect(mine).toHaveTextContent('✕ 1 of 2 checks passed');
    const review = screen.getByRole('option', { name: /Breadcrumb fix/ });
    expect(review).toHaveTextContent('by sam');
    expect(screen.getByText('Yours · 1')).toBeInTheDocument();
    expect(screen.getByText('Waiting for your review · 1')).toBeInTheDocument();
    expect(screen.getByText(/No account linked for bitbucket.org/)).toBeInTheDocument();
    expect(mockInvoke).toHaveBeenCalledWith('my_pull_requests', undefined);
  });

  it('arrows move through them and Enter opens one in its repository', async () => {
    const onOpen = vi.fn();
    render(MyPullRequestsPage, { props: { onOpen } });
    const list = await screen.findByRole('listbox', { name: 'My pull requests' });
    await fireEvent.keyDown(list, { key: 'ArrowDown' });
    await fireEvent.keyDown(list, { key: 'Enter' });
    expect(onOpen).toHaveBeenCalledTimes(1);
    const opened = onOpen.mock.calls[0][0] as MyPullRequest;
    expect(opened.repoPath).toBe('/r/fas');
    expect(opened.pr.number).toBe(42);
    // The details panel's Open does the same for the selected one.
    await fireEvent.click(screen.getByRole('option', { name: /Squad lists/ }));
    const details = screen.getByRole('complementary', { name: 'Pull request details' });
    await fireEvent.click(within(details).getByRole('button', { name: /Open in ifas/ }));
    expect((onOpen.mock.calls[1][0] as MyPullRequest).pr.number).toBe(115);
  });

  it('the details panel shows the selected one’s checks and reviews', async () => {
    mockInvoke.mockImplementation(async (cmd: string) => {
      if (cmd === 'my_pull_requests') return data;
      if (cmd === 'get_pr_reviews')
        return [
          { author: 'sam', state: 'approved', body: '', submittedAt: '2026-12-02T10:00:00Z' },
        ];
      return null;
    });
    render(MyPullRequestsPage, { props: { onOpen: vi.fn() } });
    const details = await screen.findByRole('complementary', { name: 'Pull request details' });
    expect(within(details).getByText('Squad lists improvements')).toBeInTheDocument();
    expect(within(details).getByText('e2e')).toBeInTheDocument();
    expect(await within(details).findByText('sam approved')).toBeInTheDocument();
    expect(within(details).getByRole('button', { name: 'Open on GitLab' })).toBeInTheDocument();
  });

  it('looks again while checks are running, until they finish', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      const check = (status: string) => ({
        name: 'e2e',
        status,
        url: null,
        summary: null,
        durationSecs: null,
      });
      const withCi = (status: string): MyPullRequests => ({
        items: [{ ...data.items[0], ci: { state: status, checks: [check(status)] } }],
        problems: [],
      });
      let answer = withCi('pending');
      mockInvoke.mockImplementation(async (cmd: string) =>
        cmd === 'my_pull_requests' ? answer : null,
      );
      render(MyPullRequestsPage, { props: { onOpen: vi.fn() } });
      const row = await screen.findByRole('option', { name: /Squad lists/ });
      expect(row).toHaveTextContent('1 running');
      answer = withCi('success');
      await vi.advanceTimersByTimeAsync(20_000);
      await vi.waitFor(() => expect(row).toHaveTextContent('✓ 1 check passed'));
      // Nothing running any more: no more looking.
      const calls = mockInvoke.mock.calls.filter(([c]) => c === 'my_pull_requests').length;
      await vi.advanceTimersByTimeAsync(60_000);
      expect(mockInvoke.mock.calls.filter(([c]) => c === 'my_pull_requests')).toHaveLength(calls);
      // A background look doesn't put up the "checking" note.
      expect(screen.queryByText('Checking your repositories…')).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });

  it('says so when there are none', async () => {
    mockInvoke.mockImplementation(async (cmd: string) =>
      cmd === 'my_pull_requests' ? { items: [], problems: [] } : null,
    );
    render(MyPullRequestsPage, { props: { onOpen: vi.fn() } });
    expect(await screen.findByText(/No open pull requests of yours/)).toBeInTheDocument();
  });
});
