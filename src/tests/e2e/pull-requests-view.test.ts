/**
 * The Pull requests view (SPEC §7): groups by whose it is, status pills, and a
 * details panel whose verdict and checklist come from reviews, checks and
 * conflicts.
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, waitFor, within } from '@testing-library/svelte';
import type { PullRequest } from '$lib/types';

vi.mock('$lib/commands/forge', async (orig) => ({
  ...(await orig<typeof import('$lib/commands/forge')>()),
  listPullRequests: vi.fn().mockResolvedValue([]),
  getPrComments: vi.fn().mockResolvedValue([
    {
      id: '1',
      author: 'tom',
      body: 'Rename this',
      path: 'src/a.ts',
      line: 4,
      createdAt: '2026-01-01T00:00:00Z',
    },
  ]),
  getCiStatus: vi.fn().mockResolvedValue({
    state: 'failure',
    checks: [
      { name: 'E2E · Safari', status: 'failure', url: 'https://ci/1' },
      { name: 'build', status: 'success', url: null },
      { name: 'lint', status: 'success', url: null },
    ],
  }),
  getPrDiff: vi.fn().mockResolvedValue([]),
  getPrReviews: vi
    .fn()
    .mockResolvedValue([
      { author: 'tom', state: 'changes_requested', body: 'A few things', submittedAt: '' },
    ]),
}));
vi.mock('$lib/commands/credentials', () => ({
  listAccounts: vi.fn().mockResolvedValue([
    {
      id: 'a',
      provider: 'github',
      host: 'github.com',
      username: 'Mei',
      displayName: null,
      email: null,
      authType: 'oauth',
      createdAt: 0,
    },
  ]),
  listSshKeys: vi.fn().mockResolvedValue([]),
}));

import PullRequestsView from '$lib/components/PullRequestsView.svelte';
import { RepoStore } from '$lib/stores/repo.svelte';
import { __resetPanelsStore } from '$lib/stores/panels.svelte';

function pr(over: Partial<PullRequest> & { number: number }): PullRequest {
  return {
    title: 'Checkout flow',
    state: 'open',
    author: 'mei',
    sourceBranch: 'feature/checkout',
    targetBranch: 'main',
    webUrl: 'https://github.com/a/b/pull/1',
    draft: false,
    body: '',
    createdAt: '2026-01-01T00:00:00Z',
    updatedAt: '2026-01-02T00:00:00Z',
    labels: [],
    requestedReviewers: [],
    commentCount: null,
    hasConflicts: null,
    ...over,
  };
}

function setup() {
  const repo = new RepoStore('/repo');
  repo.hasForge = true;
  repo.prLoaded = true;
  repo.remotes = [{ name: 'origin', url: 'git@github.com:a/b.git' } as never];
  repo.pullRequests = [
    pr({ number: 482, title: 'Checkout flow', labels: ['ui'], commentCount: 3 }),
    pr({ number: 9, title: 'Spike', draft: true }),
    pr({ number: 7, title: 'Fix the footer', hasConflicts: true }),
  ];
  render(PullRequestsView, { repo });
  return repo;
}

describe('PullRequestsView', () => {
  beforeEach(() => {
    localStorage.clear();
    __resetPanelsStore();
  });

  it('groups open pull requests and shows status pills', async () => {
    setup();
    expect(screen.getByText('Open · 3')).toBeTruthy();
    await waitFor(() => expect(screen.getByText('Yours · 3')).toBeTruthy());
    const rows = within(screen.getByRole('listbox', { name: 'Pull requests' })).getAllByRole(
      'option',
    );
    expect(rows).toHaveLength(3);
    expect(rows[1].textContent).toContain('Draft');
    expect(rows[2].textContent).toContain('Has conflicts');
  });

  it('builds the verdict and checklist for the selected pull request', async () => {
    setup();
    await waitFor(() => expect(screen.getByText("Can't merge yet: 2 things to fix")).toBeTruthy());
    expect(screen.getByText('tom asked for changes')).toBeTruthy();
    expect(screen.getByText('E2E · Safari is failing')).toBeTruthy();
    expect(screen.getByText(/2 checks passed: build, lint/)).toBeTruthy();
    expect(screen.getByText('src/a.ts:4')).toBeTruthy();
    const merge = screen.getByRole('button', { name: 'Merge (blocked)' }) as HTMLButtonElement;
    expect(merge.disabled).toBe(true);
    expect(screen.getByRole('button', { name: 'Open on GitHub' })).toBeTruthy();
  });
});
