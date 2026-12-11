/**
 * The Branches view (SPEC §5): groups, plain-word columns, filters, and the
 * details panel's sentence and state-dependent actions.
 */
import { tick } from 'svelte';
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, within } from '@testing-library/svelte';
import type { BranchStats, RepoStatus } from '$lib/types';

vi.mock('$lib/commands/credentials', () => ({
  listAccounts: vi.fn().mockResolvedValue([]),
}));

vi.mock('$lib/commands/advanced', async (importOriginal) => ({
  ...(await importOriginal<typeof import('$lib/commands/advanced')>()),
  rebaseTodo: vi.fn().mockResolvedValue([
    { oid: 'a'.repeat(40), shortOid: 'aaaaaaa', summary: 'Add checkout' },
    { oid: 'b'.repeat(40), shortOid: 'bbbbbbb', summary: 'Fix totals' },
  ]),
}));

import BranchesView from '$lib/components/BranchesView.svelte';
import { RepoStore } from '$lib/stores/repo.svelte';
import { __resetPanelsStore } from '$lib/stores/panels.svelte';
import { OPEN_REPO_KEY } from '$lib/stores/openRepoContext';
import type { WorktreeInfo } from '$lib/types';

const NOW = Math.floor(Date.now() / 1000);

function stats(over: Partial<BranchStats> & { name: string }): BranchStats {
  return {
    isHead: false,
    lastCommitTime: NOW - 3600,
    lastCommitAuthor: 'Ada',
    lastCommitSummary: 'Do a thing',
    authors: [{ name: 'Ada Lovelace', commits: 3 }],
    base: 'main',
    baseAhead: 0,
    baseBehind: 0,
    mergeState: 'notMerged',
    mergedInto: null,
    upstream: null,
    upstreamGone: false,
    ahead: null,
    behind: null,
    checkedOutAt: null,
    dirty: null,
    stashes: 0,
    createdTime: NOW - 86_400 * 4,
    remoteOnly: false,
    ...over,
  };
}

function setup(opts: { worktrees?: WorktreeInfo[]; openRepo?: (p: string) => Promise<void> } = {}) {
  const repo = new RepoStore('/code/web');
  repo.worktrees = opts.worktrees ?? [];
  repo.status = {
    branch: 'feature/checkout',
    upstream: 'origin/feature/checkout',
    ahead: 2,
    behind: 0,
    detached: false,
    staged: [],
    unstaged: [],
  } as RepoStatus;
  repo.remotes = [{ name: 'origin', url: 'git@github.com:acme/web.git' }];
  repo.identity = { name: 'Ada Lovelace', email: 'ada@acme.com' };
  repo.branchStats = [
    stats({
      name: 'feature/checkout',
      isHead: true,
      upstream: 'origin/feature/checkout',
      ahead: 2,
      behind: 0,
      baseAhead: 5,
    }),
    stats({
      name: 'main',
      upstream: 'origin/main',
      ahead: 0,
      behind: 0,
      mergeState: null,
      authors: [{ name: 'Tom Ellis', commits: 9 }],
      lastCommitAuthor: 'Tom Ellis',
    }),
    stats({ name: 'spike/apple-pay', baseAhead: 7, baseBehind: 42, stashes: 2 }),
    stats({
      name: 'fix/cart',
      upstream: 'origin/fix/cart',
      ahead: 0,
      behind: 0,
      mergeState: 'merged',
    }),
    stats({
      name: 'chore/old',
      upstream: null,
      upstreamGone: true,
      lastCommitTime: NOW - 86_400 * 60,
    }),
    stats({
      name: 'origin/feature/gift-cards',
      remoteOnly: true,
      upstream: 'origin/feature/gift-cards',
    }),
  ];
  render(BranchesView, {
    props: { repo },
    context: new Map(opts.openRepo ? [[OPEN_REPO_KEY, opts.openRepo]] : []),
  });
  return repo;
}

const row = (name: string) =>
  screen.getAllByRole('option').find((o) => o.querySelector('.name')?.textContent === name)!;

describe('BranchesView', () => {
  beforeEach(() => {
    localStorage.clear();
    __resetPanelsStore();
  });

  it('groups local branches (pinned, then current, first) and those only on GitHub', () => {
    setup();
    expect(screen.getByText('Local branches')).toBeInTheDocument();
    expect(screen.getByText('Only on GitHub')).toBeInTheDocument();
    const names = screen.getAllByRole('option').map((o) => o.querySelector('.name')?.textContent);
    expect(names.slice(0, 2)).toEqual(['main', 'feature/checkout']);
    expect(names.at(-1)).toBe('feature/gift-cards');
  });

  it('pinned branches come first (main until unpinned); ⌘P pins the selected one', async () => {
    const repo = setup();
    vi.spyOn(repo, 'togglePin').mockImplementation(async (b) => {
      repo.pinnedBranches = new Set([...repo.pinnedBranches, b.name]);
    });
    const names = () =>
      within(screen.getByRole('listbox', { name: 'Branches' }))
        .getAllByRole('option')
        .map((o) => o.querySelector('.name')?.textContent);
    expect(names().slice(0, 2)).toEqual(['main', 'feature/checkout']);
    expect(row('main').querySelector('.pin')).not.toBeNull();
    await fireEvent.click(row('spike/apple-pay'));
    await fireEvent.keyDown(row('spike/apple-pay'), { key: 'p', metaKey: true });
    await tick();
    expect(names().slice(0, 3)).toEqual(['main', 'spike/apple-pay', 'feature/checkout']);
  });

  it('shows the Extras column only when some branch has something in it', async () => {
    const repo = setup();
    expect(screen.getByText('Extras')).toBeInTheDocument();
    repo.branchStats = repo.branchStats!.map((b) => ({ ...b, stashes: 0 }));
    await tick();
    expect(screen.queryByText('Extras')).toBeNull();
  });

  it('says a branch is being checked while its squash-merge check runs', async () => {
    const repo = setup();
    repo.branchStats = repo.branchStats!.map((b) =>
      b.name === 'spike/apple-pay' ? { ...b, mergeState: null, mergeChecking: true } : b,
    );
    await tick();
    expect(within(row('spike/apple-pay')).getByText('Checking…')).toBeInTheDocument();
    expect(within(row('fix/cart')).queryByText('Checking…')).toBeNull();
  });

  it('shows the first 50 remote-only branches, the rest on request', async () => {
    const repo = setup();
    repo.branchStats = [
      ...repo.branchStats!.filter((b) => !b.remoteOnly),
      ...Array.from({ length: 60 }, (_, i) =>
        stats({ name: `origin/team/b${i}`, remoteOnly: true, upstream: `origin/team/b${i}` }),
      ),
    ];
    await tick();
    const remote = () =>
      screen
        .getAllByRole('option')
        .filter((o) => o.querySelector('.name')?.textContent?.startsWith('team/'));
    expect(remote()).toHaveLength(50);
    await fireEvent.click(screen.getByRole('button', { name: 'Show 10 more branches' }));
    expect(remote()).toHaveLength(60);
  });

  it('the filter is fuzzy: letters in order, gaps allowed', async () => {
    setup();
    await fireEvent.input(screen.getByPlaceholderText('Filter branches'), {
      target: { value: 'gftcrd' },
    });
    const names = screen.getAllByRole('option').map((o) => o.querySelector('.name')?.textContent);
    expect(names).toEqual(['feature/gift-cards']);
  });

  it('says where each branch stands in plain words', () => {
    setup();
    expect(within(row('feature/checkout')).getByText('Current')).toBeInTheDocument();
    expect(row('feature/checkout')).toHaveTextContent('↑2 to push');
    expect(row('main')).toHaveTextContent('This is main');
    expect(row('spike/apple-pay')).toHaveTextContent('Only on this');
    expect(row('spike/apple-pay')).toHaveTextContent('7 ahead · 42 behind');
    expect(row('spike/apple-pay')).toHaveTextContent('≡2');
    expect(within(row('fix/cart')).getByText('Merged')).toBeInTheDocument();
    expect(within(row('chore/old')).getByText('Remote deleted')).toBeInTheDocument();
    expect(within(row('chore/old')).getByText('Stale')).toBeInTheDocument();
    expect(row('feature/gift-cards')).toHaveTextContent('↓ Not on this');
  });

  it('a branch with nothing committed yet is New, not Merged or Stale', async () => {
    const repo = setup();
    repo.branchStats = [
      ...repo.branchStats!,
      stats({
        name: 'feature/sidebar',
        mergeState: 'new',
        baseAhead: 0,
        // Started from an old commit of main.
        lastCommitTime: NOW - 86_400 * 90,
      }),
    ];
    await tick();
    const r = row('feature/sidebar');
    expect(within(r).getByText('New')).toBeInTheDocument();
    expect(within(r).queryByText('Merged')).toBeNull();
    expect(within(r).queryByText('Stale')).toBeNull();
    await fireEvent.click(screen.getByRole('radio', { name: 'Merged · safe to delete' }));
    expect(screen.getAllByRole('option').map((o) => o.querySelector('.name')?.textContent)).toEqual(
      ['fix/cart'],
    );
  });

  it('chips filter: merged · safe to delete, and mine', async () => {
    setup();
    await fireEvent.click(screen.getByRole('radio', { name: 'Merged · safe to delete' }));
    expect(screen.getAllByRole('option').map((o) => o.querySelector('.name')?.textContent)).toEqual(
      ['fix/cart'],
    );
    await fireEvent.click(screen.getByRole('radio', { name: 'Mine' }));
    expect(screen.queryByText('main', { selector: '.name' })).toBeNull();
  });

  it('pulls a branch you are not on from GitHub, without switching to it', async () => {
    const repo = setup();
    vi.spyOn(repo, 'loadBranchStats').mockResolvedValue();
    const pull = vi
      .spyOn(repo, 'pullBranch')
      .mockResolvedValue({ kind: 'fastForwarded', commits: 3 });
    const checkout = vi.spyOn(repo, 'checkout').mockResolvedValue();
    await fireEvent.click(row('fix/cart'));
    const panel = screen.getByRole('complementary', { name: 'Branch details' });
    await fireEvent.click(within(panel).getByRole('button', { name: /Pull from GitHub/ }));
    expect(pull).toHaveBeenCalledWith('fix/cart');
    expect(checkout).not.toHaveBeenCalled();
    // Not offered for the current branch (the usual Pull does that), nor a
    // branch that isn't on GitHub.
    await fireEvent.click(row('feature/checkout'));
    expect(within(panel).queryByRole('button', { name: /Pull from GitHub/ })).toBeNull();
    await fireEvent.click(row('spike/apple-pay'));
    expect(within(panel).queryByRole('button', { name: /Pull from GitHub/ })).toBeNull();
  });

  it("copies a branch's name: its button, or ⌘⇧C for the selected branch", async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
    const repo = setup();
    vi.spyOn(repo, 'loadBranchStats').mockResolvedValue();
    await fireEvent.click(row('spike/apple-pay'));
    const panel = screen.getByRole('complementary', { name: 'Branch details' });
    await fireEvent.click(within(panel).getByRole('button', { name: 'Copy branch name' }));
    expect(writeText).toHaveBeenLastCalledWith('spike/apple-pay');
    // And among the Actions.
    writeText.mockClear();
    await fireEvent.click(within(panel).getByRole('button', { name: /^Copy branch name\s*spike/ }));
    expect(writeText).toHaveBeenLastCalledWith('spike/apple-pay');
    // A teammate's branch copies the name to check out, without "origin/".
    await fireEvent.click(row('feature/gift-cards'));
    repo.branchAction = { kind: 'copy-name', n: 99 };
    await vi.waitFor(() => expect(writeText).toHaveBeenLastCalledWith('feature/gift-cards'));
  });

  it('the details panel explains the branch and offers the right actions', async () => {
    const repo = setup();
    const checkout = vi.spyOn(repo, 'checkout').mockResolvedValue();
    const publish = vi.spyOn(repo, 'publishBranch').mockResolvedValue();
    vi.spyOn(repo, 'loadBranchStats').mockResolvedValue();
    await fireEvent.click(row('spike/apple-pay'));
    const panel = screen.getByRole('complementary', { name: 'Branch details' });
    expect(panel).toHaveTextContent('This branch only exists on this');
    expect(panel).toHaveTextContent('its 7 commits are gone');
    expect(within(panel).getByRole('button', { name: /Delete branch/ })).toHaveTextContent(
      'Its 2 stashes are kept',
    );
    await fireEvent.click(within(panel).getByRole('button', { name: /Publish to GitHub/ }));
    expect(publish).toHaveBeenCalledWith('spike/apple-pay');
    await fireEvent.click(within(panel).getByRole('button', { name: /Switch to this branch/ }));
    expect(checkout).toHaveBeenCalledWith('spike/apple-pay');
  });

  it('the branch Enter switches to moves up the list, and the list follows it there', async () => {
    const repo = setup();
    vi.spyOn(repo, 'checkout').mockImplementation(async (name) => {
      repo.status = { ...repo.status!, branch: name };
      repo.branchStats = repo.branchStats!.map((b) => ({ ...b, isHead: b.name === name }));
    });
    const scrolled: Element[] = [];
    Element.prototype.scrollIntoView = function (this: Element) {
      scrolled.push(this);
    };
    const target = row('chore/old');
    target.focus();
    await fireEvent.click(target);
    await fireEvent.keyDown(target, { key: 'Enter' });
    await vi.waitFor(() => expect(scrolled.length).toBeGreaterThan(0));
    const names = screen.getAllByRole('option').map((o) => o.querySelector('.name')?.textContent);
    expect(names.slice(0, 2)).toEqual(['main', 'chore/old']);
    const now = row('chore/old');
    expect(scrolled.at(-1)).toBe(now);
    expect(now).toHaveAttribute('aria-selected', 'true');
    expect(document.activeElement).toBe(now);
  });

  it('compares a branch with the current one, and the current one with main', async () => {
    const repo = setup();
    const open = vi.spyOn(repo, 'openComparison').mockResolvedValue();
    await fireEvent.click(row('spike/apple-pay'));
    const panel = screen.getByRole('complementary', { name: 'Branch details' });
    await fireEvent.click(
      within(panel).getByRole('button', { name: /Compare with feature\/checkout/ }),
    );
    expect(open).toHaveBeenLastCalledWith('feature/checkout', 'spike/apple-pay');
    await fireEvent.click(row('feature/checkout'));
    await fireEvent.click(within(panel).getByRole('button', { name: /Compare with main/ }));
    expect(open).toHaveBeenLastCalledWith('main', 'feature/checkout');
    // From the keymap (⌘⌥C), for the selected branch.
    await fireEvent.click(row('fix/cart'));
    repo.branchAction = { kind: 'compare', n: 1 };
    await tick();
    expect(open).toHaveBeenLastCalledWith('feature/checkout', 'fix/cart');
  });

  it("a teammate's branch switches via a local copy", async () => {
    const repo = setup();
    const sw = vi.spyOn(repo, 'switchToRemoteBranch').mockResolvedValue('feature/gift-cards');
    vi.spyOn(repo, 'loadBranchStats').mockResolvedValue();
    await fireEvent.click(row('feature/gift-cards'));
    const panel = screen.getByRole('complementary', { name: 'Branch details' });
    expect(panel).toHaveTextContent("A teammate's branch");
    expect(within(panel).queryByRole('button', { name: /Delete branch/ })).toBeNull();
    await fireEvent.click(within(panel).getByRole('button', { name: /Switch to this branch/ }));
    expect(sw).toHaveBeenCalledWith('origin/feature/gift-cards');
  });

  it('the current branch offers Push and Open pull request, not Switch or Delete', async () => {
    setup();
    await fireEvent.click(row('feature/checkout'));
    const panel = screen.getByRole('complementary', { name: 'Branch details' });
    expect(panel).toHaveTextContent('It has 2 commits that aren');
    expect(within(panel).getByRole('button', { name: /Push 2 commits/ })).toBeInTheDocument();
    expect(within(panel).getByRole('button', { name: /Open pull request/ })).toBeInTheDocument();
    expect(within(panel).queryByRole('button', { name: /Switch to this branch/ })).toBeNull();
    expect(within(panel).queryByRole('button', { name: /Delete branch/ })).toBeNull();
  });

  it('⌘⇧M asks to merge the selected branch into the current one', async () => {
    const repo = setup();
    await fireEvent.click(row('spike/apple-pay'));
    repo.branchAction = { kind: 'merge', n: 1 };
    expect(await screen.findByText(/Merge spike\/apple-pay into/)).toBeInTheDocument();
  });
  it('rebases the current branch onto the selected one: its action, ⌘⌥R, and the base from anywhere', async () => {
    const repo = setup();
    const run = vi
      .spyOn(repo, 'runRebase')
      .mockResolvedValue({ newTip: 'x', rewritten: 2, paused: null });
    await fireEvent.click(row('spike/apple-pay'));
    const panel = screen.getByRole('complementary', { name: 'Branch details' });
    await fireEvent.click(
      within(panel).getByRole('button', { name: /Rebase feature\/checkout onto this/ }),
    );
    const dialog = await screen.findByRole('dialog', {
      name: 'Rebase feature/checkout onto spike/apple-pay',
    });
    expect(await within(dialog).findByText('Add checkout')).toBeInTheDocument();
    await fireEvent.click(within(dialog).getByRole('button', { name: 'Rebase' }));
    await vi.waitFor(() =>
      expect(run).toHaveBeenCalledWith('refs/heads/spike/apple-pay', [
        { oid: 'a'.repeat(40), action: 'pick', message: null },
        { oid: 'b'.repeat(40), action: 'pick', message: null },
      ]),
    );
    // From the title bar (or ⌘⌥R elsewhere): onto main, whatever is selected.
    repo.branchAction = { kind: 'rebase-base', n: 1 };
    expect(
      await screen.findByRole('dialog', { name: 'Rebase feature/checkout onto main' }),
    ).toBeInTheDocument();
  });

  it('right-clicking a branch opens its menu, with the same actions', async () => {
    const repo = setup();
    const checkout = vi.spyOn(repo, 'checkout').mockResolvedValue();
    await fireEvent.contextMenu(row('spike/apple-pay'));
    const menu = await screen.findByRole('menu');
    expect(
      within(menu).getByText(/Rebase feature\/checkout onto spike\/apple-pay/),
    ).toBeInTheDocument();
    expect(
      within(menu).getByText(/Merge spike\/apple-pay into feature\/checkout/),
    ).toBeInTheDocument();
    expect(within(menu).getByText(/Delete branch/)).toBeInTheDocument();
    const sw = within(menu).getByRole('menuitem', { name: /Switch to this branch/ });
    await fireEvent.click(sw);
    expect(checkout).toHaveBeenCalledWith('spike/apple-pay');
    // The current branch's menu offers a rebase onto main instead.
    await fireEvent.contextMenu(row('feature/checkout'));
    const own = await screen.findByRole('menu');
    expect(within(own).getByText('Rebase onto main…')).toBeInTheDocument();
    expect(within(own).queryByText('Switch to this branch')).toBeNull();
  });

  it('Clean up… lists merged and deleted-on-GitHub branches, all ticked, and deletes the ticked ones', async () => {
    const repo = setup();
    const del = vi.spyOn(repo, 'deleteBranches').mockResolvedValue([]);
    await fireEvent.click(screen.getByRole('button', { name: /Clean up 2/ }));
    const dialog = await screen.findByRole('dialog', { name: 'Clean up 2 branches?' });
    const list = within(dialog).getByRole('list', { name: 'Branches to delete' });
    expect(list).toHaveTextContent('fix/cart');
    expect(list).toHaveTextContent('Merged into main');
    expect(list).toHaveTextContent('chore/old');
    expect(list).toHaveTextContent('Deleted on GitHub');
    // Keep chore/old; delete fix/cart here and on GitHub.
    await fireEvent.click(within(dialog).getByLabelText('Delete chore/old'));
    await fireEvent.click(within(dialog).getByLabelText(/Also delete fix\/cart on GitHub/));
    await fireEvent.click(within(dialog).getByRole('button', { name: 'Delete 1' }));
    expect(del).toHaveBeenCalledWith([{ local: 'fix/cart', remote: 'origin/fix/cart' }]);
  });

  it('deleting one branch leaves GitHub alone unless asked', async () => {
    const repo = setup();
    const del = vi.spyOn(repo, 'deleteBranches').mockResolvedValue([]);
    await fireEvent.click(row('fix/cart'));
    const panel = screen.getByRole('complementary', { name: 'Branch details' });
    await fireEvent.click(within(panel).getByRole('button', { name: /Delete branch/ }));
    const dialog = await screen.findByRole('dialog', { name: 'Delete fix/cart?' });
    expect(dialog).toHaveTextContent('Also delete it on GitHub');
    expect(within(dialog).queryByRole('alert')).toBeNull();
    await fireEvent.click(within(dialog).getByRole('button', { name: 'Delete' }));
    expect(del).toHaveBeenCalledWith([{ local: 'fix/cart', remote: undefined }]);
  });

  it("deleting a branch that isn't merged warns what would be lost", async () => {
    setup();
    await fireEvent.click(row('spike/apple-pay'));
    const panel = screen.getByRole('complementary', { name: 'Branch details' });
    await fireEvent.click(within(panel).getByRole('button', { name: /Delete branch/ }));
    const dialog = await screen.findByRole('dialog', { name: 'Delete spike/apple-pay?' });
    expect(within(dialog).getByRole('alert')).toHaveTextContent(
      "Not merged: 7 commits aren't in main yet. It isn't on GitHub either, so they'll only be reachable from the reflog.",
    );
  });

  it("a teammate's branch can be deleted on GitHub", async () => {
    const repo = setup();
    const del = vi.spyOn(repo, 'deleteBranches').mockResolvedValue([]);
    await fireEvent.click(row('feature/gift-cards'));
    const panel = screen.getByRole('complementary', { name: 'Branch details' });
    await fireEvent.click(within(panel).getByRole('button', { name: /Delete on GitHub/ }));
    const dialog = await screen.findByRole('dialog', {
      name: 'Delete feature/gift-cards on GitHub?',
    });
    await fireEvent.click(within(dialog).getByRole('button', { name: 'Delete on GitHub' }));
    expect(del).toHaveBeenCalledWith([{ remote: 'origin/feature/gift-cards' }]);
  });
  const wt = (over: Partial<WorktreeInfo> & { name: string; path: string }): WorktreeInfo => ({
    locked: false,
    lockReason: null,
    main: false,
    current: false,
    missing: false,
    branch: null,
    head: 'abc1234',
    changes: 0,
    ...over,
  });

  it('lists worktrees with their branch and changes; Open opens one here', async () => {
    const openRepo = vi.fn().mockResolvedValue(undefined);
    setup({
      openRepo,
      worktrees: [
        wt({
          name: 'web',
          path: '/code/web',
          main: true,
          current: true,
          branch: 'feature/checkout',
        }),
        wt({ name: 'cart', path: '/code/web-cart', branch: 'fix/cart', changes: 3 }),
        wt({ name: 'old', path: '/code/web-old', missing: true }),
      ],
    });
    const list = screen.getByRole('listbox', { name: 'Worktrees' });
    expect(list).toHaveTextContent('This window');
    expect(list).toHaveTextContent('Main');
    expect(list).toHaveTextContent('3 uncommitted files');
    expect(list).toHaveTextContent('Folder missing');
    // No Open (or Remove) for the one in this window.
    expect(within(list).getAllByRole('button', { name: 'Open' })).toHaveLength(1);
    await fireEvent.click(within(list).getByRole('button', { name: 'Open' }));
    expect(openRepo).toHaveBeenCalledWith('/code/web-cart');
  });

  it('removing a worktree with changes says they will be lost, then forces it', async () => {
    const repo = setup({
      worktrees: [
        wt({ name: 'web', path: '/code/web', main: true, current: true }),
        wt({ name: 'cart', path: '/code/web-cart', branch: 'fix/cart', changes: 3 }),
      ],
    });
    const remove = vi.spyOn(repo, 'removeWorktree').mockResolvedValue();
    await fireEvent.click(screen.getByRole('button', { name: 'Remove worktree cart' }));
    const dialog = screen.getByRole('dialog');
    expect(dialog).toHaveTextContent("3 uncommitted files — they'll be lost");
    expect(dialog).toHaveTextContent('The branch fix/cart and its commits are kept');
    await fireEvent.click(within(dialog).getByRole('button', { name: 'Remove anyway' }));
    expect(remove).toHaveBeenCalledWith('cart', true);
  });

  it('a branch checked out in another worktree opens it instead of switching', async () => {
    const openRepo = vi.fn().mockResolvedValue(undefined);
    const repo = setup({ openRepo });
    repo.branchStats = repo.branchStats!.map((b) =>
      b.name === 'fix/cart' ? { ...b, checkedOutAt: '/code/web-cart' } : b,
    );
    await tick();
    const checkout = vi.spyOn(repo, 'checkout').mockResolvedValue();
    await fireEvent.click(row('fix/cart'));
    const panel = screen.getByRole('complementary', { name: 'Branch details' });
    expect(within(panel).queryByRole('button', { name: /Switch to this branch/ })).toBeNull();
    expect(within(panel).queryByRole('button', { name: /new worktree/ })).toBeNull();
    await fireEvent.click(within(panel).getByRole('button', { name: /Open its worktree/ }));
    expect(openRepo).toHaveBeenCalledWith('/code/web-cart');
    await fireEvent.keyDown(row('fix/cart'), { key: 'Enter' });
    expect(openRepo).toHaveBeenCalledTimes(2);
    expect(checkout).not.toHaveBeenCalled();
  });

  it('checks a branch out in a new worktree, in a folder beside the repository', async () => {
    const repo = setup();
    const add = vi
      .spyOn(repo, 'addWorktree')
      .mockResolvedValue(
        wt({ name: 'apple-pay', path: '/code/web-apple-pay', branch: 'spike/apple-pay' }),
      );
    await fireEvent.click(row('spike/apple-pay'));
    const panel = screen.getByRole('complementary', { name: 'Branch details' });
    await fireEvent.click(within(panel).getByRole('button', { name: /new worktree/ }));
    const dialog = await screen.findByRole('dialog', { name: 'Add worktree' });
    expect(within(dialog).getByLabelText('Worktree folder')).toHaveValue('/code/web-apple-pay');
    await fireEvent.click(within(dialog).getByRole('button', { name: 'Add worktree' }));
    expect(add).toHaveBeenCalledWith('/code/web-apple-pay', 'spike/apple-pay', false);
  });

  it('Add worktree… makes a new branch; the folder follows its name until edited', async () => {
    const repo = setup();
    const add = vi
      .spyOn(repo, 'addWorktree')
      .mockResolvedValue(wt({ name: 'login', path: '/code/web-login', branch: 'feature/login' }));
    await fireEvent.click(screen.getByRole('button', { name: /Add worktree/ }));
    const dialog = await screen.findByRole('dialog', { name: 'Add worktree' });
    await fireEvent.input(within(dialog).getByLabelText('New branch name'), {
      target: { value: 'feature/login' },
    });
    const folder = within(dialog).getByLabelText('Worktree folder');
    expect(folder).toHaveValue('/code/web-login');
    await fireEvent.input(folder, { target: { value: '/tmp/login' } });
    await fireEvent.input(within(dialog).getByLabelText('New branch name'), {
      target: { value: 'feature/login-2' },
    });
    expect(folder).toHaveValue('/tmp/login');
    await fireEvent.click(within(dialog).getByRole('button', { name: 'Add worktree' }));
    expect(add).toHaveBeenCalledWith('/tmp/login', 'feature/login-2', true);
  });
});
