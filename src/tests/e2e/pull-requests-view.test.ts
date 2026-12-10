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
  fetchForgeImage: vi.fn().mockResolvedValue({ dataUrl: 'data:image/png;base64,AAAA' }),
  listPullRequests: vi.fn().mockResolvedValue([]),
  getPrReviews: vi
    .fn()
    .mockResolvedValue([
      { author: 'tom', state: 'changes_requested', body: 'A few things', submittedAt: '' },
    ]),
}));
vi.mock('$lib/commands/advanced', async (orig) => ({
  ...(await orig<typeof import('$lib/commands/advanced')>()),
  rebaseTodo: vi
    .fn()
    .mockResolvedValue([{ oid: 'c'.repeat(40), shortOid: 'ccccccc', summary: 'Fix footer' }]),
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
import * as forgeCmd from '$lib/commands/forge';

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

  it("shows the pull request's description, as Markdown; none when it has none", async () => {
    const repo = setup();
    const panel = await screen.findByRole('complementary', { name: 'Pull request details' });
    expect(within(panel).queryByText('Description')).toBeNull();
    repo.pullRequests = [
      pr({ number: 482, title: 'Checkout flow', body: 'Adds **Apple Pay** to checkout.' }),
      ...repo.pullRequests.slice(1),
    ];
    await waitFor(() => expect(within(panel).getByText('Description')).toBeTruthy());
    expect(within(panel).getByText('Apple Pay').tagName).toBe('STRONG');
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

  it('formats comments: Markdown, replies under their author, forge notes and images', async () => {
    const forge = await import('$lib/commands/forge');
    const details = await vi.mocked(forge.getPrDetails)('/repo', 1);
    vi.mocked(forge.getPrDetails).mockResolvedValue({
      ...details,
      threads: [
        {
          id: 'T1',
          resolved: false,
          path: 'db/migrations/add_sidebar_image.php',
          line: 4,
          comments: [
            {
              id: '1',
              author: 'kc',
              body: 'Use a **table** for `brand_images`',
              path: null,
              line: null,
              createdAt: '',
            },
            {
              id: '2',
              author: 'jherbert',
              body: 'changed this line in [version 3 of the diff](/a/b/-/merge_requests/1/diffs)',
              path: null,
              line: null,
              createdAt: '',
              system: true,
            },
            {
              id: '3',
              author: 'jherbert',
              body: 'Done\n![Lion](/uploads/abc/lion.png){width=233 height=297}',
              path: null,
              line: null,
              createdAt: '',
            },
          ],
        },
      ],
    });
    setup();
    const strong = await screen.findByText('table');
    expect(strong.tagName).toBe('STRONG');
    expect(screen.getByText('brand_images').tagName).toBe('CODE');
    const note = screen.getByRole('link', { name: 'version 3 of the diff' });
    expect(note.getAttribute('href')).toBe('https://github.com/a/b/-/merge_requests/1/diffs');
    expect(note.closest('.system-note')).toBeTruthy();
    const img = screen.getByRole('img', { name: 'Lion' }) as HTMLImageElement;
    await waitFor(() => expect(img.src).toBe('data:image/png;base64,AAAA'));
    expect(vi.mocked(forge.fetchForgeImage)).toHaveBeenCalledWith('/repo', '/uploads/abc/lion.png');
    expect(screen.queryByText(/width=233/)).toBeNull();
    vi.mocked(forge.getPrDetails).mockResolvedValue(details);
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

  it('m replies (r is left for Repos)', async () => {
    setup();
    await screen.findByText('1 unresolved · 1 resolved');
    const list = screen.getByRole('listbox', { name: 'Pull requests' });
    await fireEvent.keyDown(list, { key: 'r' });
    expect(screen.queryByRole('textbox', { name: 'Reply to this conversation' })).toBeNull();
    await fireEvent.keyDown(list, { key: 'm' });
    expect(
      await screen.findByRole('textbox', { name: 'Reply to this conversation' }),
    ).toBeInTheDocument();
  });

  it('lists conversations oldest first, and the order can be switched', async () => {
    const forge = await import('$lib/commands/forge');
    vi.mocked(forge.getPrComments).mockResolvedValue([
      {
        id: 'n',
        author: 'tom',
        body: 'Newer note',
        path: null,
        line: null,
        createdAt: '2026-03-02T00:00:00Z',
      },
      {
        id: 'o',
        author: 'mei',
        body: 'Older note',
        path: null,
        line: null,
        createdAt: '2026-03-01T00:00:00Z',
      },
    ] as never);
    setup();
    await screen.findByText('Newer note');
    const order = () => screen.getAllByText(/(Newer|Older) note/).map((el) => el.textContent);
    expect(order()).toEqual(['Older note', 'Newer note']);
    await fireEvent.click(screen.getByRole('button', { name: 'Oldest first ↑' }));
    expect(order()).toEqual(['Newer note', 'Older note']);
    expect(localStorage.getItem('prs.newestFirst')).toBe('1');
  });

  it('a pull request with conflicts offers a rebase onto its target', async () => {
    const repo = setup();
    const checkoutPr = vi.spyOn(repo, 'checkoutPr').mockResolvedValue('feature/checkout');
    const fetch = vi.spyOn(repo, 'fetch').mockResolvedValue();
    await screen.findByText('1 unresolved · 1 resolved');
    expect(screen.queryByRole('button', { name: /Rebase onto/ })).toBeNull();
    await fireEvent.click(screen.getByRole('option', { name: /Fix the footer/ }));
    await fireEvent.click(await screen.findByRole('button', { name: 'Rebase onto main…' }));
    expect(checkoutPr).toHaveBeenCalled();
    expect(fetch).toHaveBeenCalledWith('origin');
    expect(await screen.findByRole('dialog', { name: /onto origin\/main/ })).toBeInTheDocument();
  });

  it('shows a thread’s comments once, though the comment list has them again (GitLab)', async () => {
    // GitLab's notes list holds the thread's note too, with no file or line.
    vi.mocked(forgeCmd.getPrComments).mockResolvedValueOnce([
      { id: '9', author: 'tom', body: 'Rename this', path: null, line: null, createdAt: '' },
      {
        id: '10',
        author: 'mei',
        body: 'Looks good overall',
        path: null,
        line: null,
        createdAt: '',
      },
    ] as never);
    setup();
    const panel = await screen.findByRole('complementary', { name: 'Pull request details' });
    await waitFor(() => expect(within(panel).getByText('Looks good overall')).toBeTruthy());
    expect(within(panel).getAllByText('Rename this')).toHaveLength(1);
  });
});
