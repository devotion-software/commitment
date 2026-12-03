/**
 * The Pull requests view (SPEC §7): groups by whose it is, status pills, and a
 * details panel whose verdict and checklist come from reviews, checks and
 * conflicts.
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, waitFor, within, fireEvent } from '@testing-library/svelte';
import type { PullRequest } from '$lib/types';

vi.mock('$lib/commands/forge', async (orig) => ({
  ...(await orig<typeof import('$lib/commands/forge')>()),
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
      {
        name: 'E2E · Safari',
        status: 'failure',
        url: 'https://ci/1',
        summary: 'checkout.spec: 1 failed',
        durationSecs: 200,
      },
      { name: 'build', status: 'success', url: null, summary: null, durationSecs: null },
      { name: 'lint', status: 'success', url: null, summary: null, durationSecs: null },
    ],
  }),
  getPrDiff: vi.fn().mockResolvedValue([]),
  getPrDetails: vi.fn().mockResolvedValue({
    additions: 120,
    deletions: 30,
    changedFiles: 7,
    commits: 4,
    behindBy: 0,
    hasConflicts: null,
    requiredApprovals: 2,
    mergeMethods: ['squash', 'merge'],
    threadsSupported: true,
    threads: [
      {
        id: 'T1',
        resolved: false,
        path: 'src/a.ts',
        line: 4,
        comments: [
          { id: '9', author: 'tom', body: 'Rename this', path: 'src/a.ts', line: 4, createdAt: '' },
        ],
      },
      { id: 'T2', resolved: true, path: 'b.ts', line: 1, comments: [] },
    ],
    deployments: [{ environment: 'preview', url: 'https://preview.example' }],
  }),
  resolvePrThread: vi.fn().mockResolvedValue(undefined),
  listPullRequests: vi.fn().mockResolvedValue([]),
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
    expect(screen.getByText('1 conversation not resolved')).toBeTruthy();
    expect(screen.getByText('0 of 2 required approvals')).toBeTruthy();
    expect(screen.getByText('Up to date with main')).toBeTruthy();
    expect(screen.getByText(/\+ 2 more passed: build, lint/)).toBeTruthy();
    expect(screen.getByText('checkout.spec: 1 failed')).toBeTruthy();
    expect(screen.getByText('3m 20s')).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Re-run failed' })).toBeTruthy();
    expect(screen.getByText('Preview · preview')).toBeTruthy();
    expect(screen.getByText('src/a.ts:4')).toBeTruthy();
    expect(screen.getByText('1 unresolved · 1 resolved')).toBeTruthy();
    expect(screen.getByText('4 commits')).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Request review…' })).toBeTruthy();
    const method = screen.getByRole('combobox', { name: 'How to merge' });
    await fireEvent.click(method);
    expect(
      within(screen.getByRole('listbox', { name: 'How to merge' }))
        .getAllByRole('option')
        .map((o) => o.textContent?.trim()),
    ).toEqual(['Squash and merge', 'Merge']);
    await fireEvent.keyDown(method, { key: 'Escape' });
    const merge = screen.getByRole('button', { name: 'Merge (blocked)' }) as HTMLButtonElement;
    expect(merge.disabled).toBe(true);
    expect(screen.getByRole('button', { name: 'Open on GitHub' })).toBeTruthy();
  });

  it('resolves a conversation', async () => {
    setup();
    const forge = await import('$lib/commands/forge');
    await fireEvent.click(await screen.findByRole('button', { name: 'Resolve' }));
    expect(vi.mocked(forge.resolvePrThread)).toHaveBeenCalledWith('/repo', 482, 'T1', true);
  });

  it('shows merged pull requests under the Merged chip', async () => {
    const forge = await import('$lib/commands/forge');
    vi.mocked(forge.listPullRequests).mockResolvedValue([
      pr({ number: 300, title: 'Old work', state: 'merged' }),
    ]);
    setup();
    await fireEvent.click(screen.getByRole('radio', { name: /Merged/ }));
    expect((await screen.findAllByText('Old work')).length).toBeGreaterThan(0);
    expect(screen.getByRole('radio', { name: 'Merged · 1' })).toBeTruthy();
  });
});
