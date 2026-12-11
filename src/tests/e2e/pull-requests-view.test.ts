/**
 * The Pull requests view (SPEC §7): groups by whose it is, status pills, and a
 * details panel whose verdict and checklist come from reviews, checks and
 * conflicts.
 */
import { describe, it, expect, vi, beforeEach, onTestFinished } from 'vitest';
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
  listPullRequestPage: vi.fn().mockResolvedValue({ items: [], next: null }),
  submitPrReview: vi.fn().mockResolvedValue(undefined),
  setPrOpen: vi.fn().mockResolvedValue(undefined),
  markPrReady: vi.fn().mockResolvedValue(undefined),
  setPrAutoMerge: vi.fn().mockResolvedValue(undefined),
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
import { useToast } from '$lib/stores/toast.svelte';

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
  repo.prs.prLoaded = true;
  repo.remotes = [{ name: 'origin', url: 'git@github.com:a/b.git' } as never];
  repo.prs.pullRequests = [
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
    repo.prs.pullRequests = [
      pr({ number: 482, title: 'Checkout flow', body: 'Adds **Apple Pay** to checkout.' }),
      ...repo.prs.pullRequests.slice(1),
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

  it('merging asks first, naming the method and target, and can delete the branch', async () => {
    const ci = vi.mocked(forgeCmd.getCiStatus);
    const reviews = vi.mocked(forgeCmd.getPrReviews);
    const det = vi.mocked(forgeCmd.getPrDetails);
    const saved = {
      ci: ci.getMockImplementation(),
      reviews: reviews.getMockImplementation(),
      det: det.getMockImplementation(),
    };
    const details = await det('/repo', 1);
    ci.mockResolvedValue({ state: 'success', checks: [] });
    reviews.mockResolvedValue([]);
    det.mockResolvedValue({ ...details, requiredApprovals: 0, threads: [] });
    onTestFinished(() => {
      ci.mockImplementation(saved.ci!);
      reviews.mockImplementation(saved.reviews!);
      det.mockImplementation(saved.det!);
    });
    const repo = new RepoStore('/repo');
    repo.hasForge = true;
    repo.prs.prLoaded = true;
    repo.remotes = [{ name: 'origin', url: 'git@github.com:a/b.git' } as never];
    repo.prs.pullRequests = [pr({ number: 482, fromFork: false })];
    const mergePr = vi.spyOn(repo.prs, 'mergePr').mockResolvedValue({ deleted: [], kept: [] });
    render(PullRequestsView, { repo });

    const button = await screen.findByRole('button', { name: /Squash and merge…/ });
    await waitFor(() => expect(button).toBeEnabled());
    await fireEvent.click(button);
    expect(mergePr).not.toHaveBeenCalled();
    const dialog = screen.getByRole('dialog', { name: 'Squash and merge #482?' });
    expect(dialog).toHaveTextContent('goes into main on GitHub');
    const del = within(dialog).getByRole('checkbox', { name: /Delete branch feature\/checkout/ });
    expect(del).not.toBeChecked();
    await fireEvent.click(del);
    await fireEvent.click(within(dialog).getByRole('button', { name: /^Squash and merge/ }));
    expect(mergePr).toHaveBeenCalledWith('squash', true);
    expect(localStorage.getItem('commitment.prDeleteBranchAfterMerge')).toBe('1');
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
    vi.mocked(forge.listPullRequestPage).mockResolvedValue({
      items: [pr({ number: 300, title: 'Old work', state: 'merged' })],
      next: null,
    });
    setup();
    await fireEvent.click(screen.getByRole('radio', { name: /Merged/ }));
    expect((await screen.findAllByText('Old work')).length).toBeGreaterThan(0);
    expect(screen.getByRole('radio', { name: 'Merged · 1' })).toBeTruthy();
    expect(screen.queryByRole('button', { name: 'Load more' })).toBeNull();
  });

  it('loads merged pull requests 50 at a time, then the next page on request', async () => {
    const forge = await import('$lib/commands/forge');
    const page = (from: number, n: number) =>
      Array.from({ length: n }, (_, i) =>
        pr({ number: from + i, title: `Merged ${from + i}`, state: 'merged' }),
      );
    vi.mocked(forge.listPullRequestPage).mockReset();
    vi.mocked(forge.listPullRequestPage)
      .mockResolvedValueOnce({ items: page(1000, 50), next: 'c1' })
      .mockResolvedValueOnce({ items: page(1050, 3), next: null });
    setup();
    await fireEvent.click(screen.getByRole('radio', { name: /Merged/ }));
    expect(await screen.findByRole('radio', { name: 'Merged · 50+' })).toBeTruthy();
    await fireEvent.click(screen.getByRole('button', { name: 'Load more' }));
    expect(await screen.findByRole('radio', { name: 'Merged · 53' })).toBeTruthy();
    expect(vi.mocked(forge.listPullRequestPage)).toHaveBeenLastCalledWith(
      '/repo',
      'merged',
      '',
      'c1',
    );
    expect(screen.queryByRole('button', { name: 'Load more' })).toBeNull();
  });

  it('searches all merged pull requests on the forge, and filters open ones here', async () => {
    const forge = await import('$lib/commands/forge');
    vi.mocked(forge.listPullRequestPage).mockReset();
    vi.mocked(forge.listPullRequestPage).mockImplementation(async (_p, _s, q) =>
      q
        ? {
            items: [pr({ number: 12, title: 'Login fix from long ago', state: 'merged' })],
            next: null,
          }
        : { items: [pr({ number: 300, title: 'Old work', state: 'merged' })], next: null },
    );
    setup();
    const search = screen.getByRole('textbox', { name: 'Search pull requests' });
    // Open: filtered here.
    await fireEvent.input(search, { target: { value: 'footer' } });
    await waitFor(() => expect(screen.queryAllByText('Checkout flow')).toHaveLength(0));
    expect(screen.getAllByText('Fix the footer').length).toBeGreaterThan(0);
    // Merged: asked of the forge with the search, once typing stops.
    await fireEvent.input(search, { target: { value: '' } });
    await fireEvent.click(screen.getByRole('radio', { name: /Merged/ }));
    expect((await screen.findAllByText('Old work')).length).toBeGreaterThan(0);
    await fireEvent.input(search, { target: { value: 'login' } });
    expect((await screen.findAllByText('Login fix from long ago')).length).toBeGreaterThan(0);
    expect(screen.queryAllByText('Old work')).toHaveLength(0);
    expect(vi.mocked(forge.listPullRequestPage)).toHaveBeenLastCalledWith(
      '/repo',
      'merged',
      'login',
    );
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
    const checkoutPr = vi.spyOn(repo.prs, 'checkoutPr').mockResolvedValue('feature/checkout');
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

  it('approves, asks for changes, takes a draft out of draft, sets auto-merge and closes', async () => {
    const det = vi.mocked(forgeCmd.getPrDetails);
    const saved = det.getMockImplementation();
    det.mockImplementation(async (...a) => ({ ...(await saved!(...a)), autoMerge: false }));
    onTestFinished(() => {
      det.mockImplementation(saved!);
    });
    const repo = setup();
    // Reloading the list (after each action) keeps what's there.
    const list = vi.mocked(forgeCmd.listPullRequests);
    list.mockImplementation(async () => repo.prs.pullRequests);
    onTestFinished(() => {
      list.mockResolvedValue([]);
    });
    const panel = await screen.findByRole('complementary', { name: 'Pull request details' });

    // Request changes needs words; Approve doesn't.
    await fireEvent.click(within(panel).getByRole('button', { name: 'Request changes' }));
    expect(forgeCmd.submitPrReview).not.toHaveBeenCalled();
    const box = within(panel).getByRole('textbox', { name: 'Comment' });
    await waitFor(() => expect(box).toHaveFocus());
    await fireEvent.input(box, { target: { value: 'Rename the helper' } });
    await fireEvent.click(within(panel).getByRole('button', { name: 'Request changes' }));
    await waitFor(() =>
      expect(forgeCmd.submitPrReview).toHaveBeenCalledWith(
        '/repo',
        482,
        'requestChanges',
        'Rename the helper',
      ),
    );
    // The words were sent, so the box is empty again.
    await waitFor(() =>
      expect((screen.getByRole('textbox', { name: 'Comment' }) as HTMLTextAreaElement).value).toBe(
        '',
      ),
    );
    // Focus stays where it was (keyboard users carry on from there).
    const approve = screen.getByRole('button', { name: 'Approve' });
    approve.focus();
    await fireEvent.click(approve);
    await waitFor(() => expect(forgeCmd.submitPrReview).toHaveBeenCalledTimes(2));
    await new Promise((r) => setTimeout(r, 50));
    expect(screen.getByRole('button', { name: 'Approve' })).toHaveFocus();
    await waitFor(() =>
      expect(forgeCmd.submitPrReview).toHaveBeenLastCalledWith('/repo', 482, 'approve', ''),
    );

    // Auto-merge, with the chosen method.
    const auto = await screen.findByRole('checkbox', { name: 'Merge by itself when ready' });
    await fireEvent.click(auto);
    await waitFor(() =>
      expect(forgeCmd.setPrAutoMerge).toHaveBeenCalledWith('/repo', 482, 'squash', true),
    );

    // Close asks first.
    await fireEvent.click(screen.getByRole('button', { name: 'Close without merging…' }));
    await fireEvent.click(screen.getByRole('button', { name: 'Close' }));
    await waitFor(() => expect(forgeCmd.setPrOpen).toHaveBeenCalledWith('/repo', 482, false));
    // It leaves the Open list, so its notice has Reopen.
    const toast = useToast();
    const closed = await vi.waitFor(() => {
      const t = toast.toasts.find((t) => t.message === 'Closed #482 without merging.');
      if (!t) throw new Error('no notice yet');
      return t;
    });
    closed.action!.onClick();
    await waitFor(() => expect(forgeCmd.setPrOpen).toHaveBeenLastCalledWith('/repo', 482, true));

    // A draft can be made ready.
    const rows = within(screen.getByRole('listbox', { name: 'Pull requests' })).getAllByRole(
      'option',
    );
    await fireEvent.click(rows.find((r) => r.textContent?.includes('Spike'))!);
    await fireEvent.click(await screen.findByRole('button', { name: 'Ready for review' }));
    await waitFor(() => expect(forgeCmd.markPrReady).toHaveBeenCalledWith('/repo', 9));
  });
});
