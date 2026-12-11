/**
 * UI tests for the repository header: the smart sync button picks the most
 * useful action for the branch's state, and the branch picker switches to or
 * creates a branch from the keyboard.
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, within, waitFor } from '@testing-library/svelte';
import type { BranchInfo, RepoStatus, StatusEntry } from '$lib/types';

vi.mock('$lib/commands/advanced', () => ({
  stashList: vi.fn().mockResolvedValue([]),
  listWorktrees: vi.fn().mockResolvedValue([]),
  listSubmodules: vi.fn().mockResolvedValue([]),
  lfsStatus: vi.fn().mockResolvedValue({ patterns: [] }),
  getSigningConfig: vi
    .fn()
    .mockResolvedValue({ signCommits: false, signingKey: null, format: null }),
  bisectState: vi.fn().mockResolvedValue({
    inProgress: false,
    current: null,
    remaining: 0,
    firstBad: null,
    possiblyFirstBad: [],
  }),
  operationState: vi.fn().mockResolvedValue({ kind: 'clean', conflicted: [] }),
}));

import SyncButton from '$lib/components/header/SyncButton.svelte';
import BranchPicker from '$lib/components/header/BranchPicker.svelte';
import TitleBar from '$lib/components/header/TitleBar.svelte';
import ViewsSidebar from '$lib/components/ViewsSidebar.svelte';
import { usePanels, __resetPanelsStore } from '$lib/stores/panels.svelte';
import { RepoStore } from '$lib/stores/repo.svelte';

function status(over: Partial<RepoStatus> = {}): RepoStatus {
  return {
    branch: 'main',
    upstream: 'origin/main',
    ahead: 0,
    behind: 0,
    detached: false,
    staged: [],
    unstaged: [],
    ...over,
  };
}

function entry(path: string): StatusEntry {
  return {
    path,
    origPath: null,
    status: 'modified',
    staged: false,
    unstaged: true,
    additions: 1,
    deletions: 0,
  };
}

function branch(shorthand: string, isHead = false): BranchInfo {
  return {
    name: `refs/heads/${shorthand}`,
    shorthand,
    isHead,
    isRemote: false,
    upstream: null,
    targetOid: null,
  };
}

function repoWith(s: RepoStatus | null, remotes = ['origin']): RepoStore {
  const repo = new RepoStore('/repo');
  repo.status = s;
  repo.remotes = remotes.map((name) => ({ name, url: `https://example.test/${name}.git` }));
  vi.spyOn(repo, 'fetch').mockResolvedValue();
  vi.spyOn(repo, 'pull').mockResolvedValue('upToDate');
  vi.spyOn(repo, 'push').mockResolvedValue();
  return repo;
}

describe('SyncButton', () => {
  beforeEach(() => vi.clearAllMocks());

  it('offers to publish the repository when there is no remote', async () => {
    const repo = repoWith(status(), []);
    render(SyncButton, { props: { repo } });
    await fireEvent.click(screen.getByRole('button', { name: /Publish repository/ }));
    expect(repo.addRemoteOpen).toBe(true);
  });

  it('publishes a branch with no upstream', async () => {
    const repo = repoWith(status({ branch: 'feature', upstream: null }));
    render(SyncButton, { props: { repo } });
    await fireEvent.click(screen.getByRole('button', { name: /Publish branch/ }));
    expect(repo.push).toHaveBeenCalledWith('origin');
  });

  it('pulls first when the branch is behind, even if also ahead', async () => {
    const repo = repoWith(status({ ahead: 1, behind: 3 }));
    render(SyncButton, { props: { repo } });
    const btn = screen.getByRole('button', { name: /Pull/ });
    expect(btn).toHaveTextContent('↓3');
    expect(btn).toHaveTextContent('↑1');
    await fireEvent.click(btn);
    expect(repo.pull).toHaveBeenCalledWith('origin');
  });

  it('pushes when only ahead, using the upstream remote', async () => {
    const repo = repoWith(status({ upstream: 'backup/main', ahead: 2 }), ['origin', 'backup']);
    render(SyncButton, { props: { repo } });
    await fireEvent.click(screen.getByRole('button', { name: /Push/ }));
    expect(repo.push).toHaveBeenCalledWith('backup');
  });

  it('fetches when in sync', async () => {
    const repo = repoWith(status());
    render(SyncButton, { props: { repo } });
    await fireEvent.click(screen.getByRole('button', { name: /^Fetch/ }));
    expect(repo.fetch).toHaveBeenCalledWith('origin');
  });
});

describe('BranchPicker', () => {
  beforeEach(() => vi.clearAllMocks());

  function setup() {
    const repo = repoWith(status());
    repo.branches = [branch('main', true), branch('develop'), branch('feature/login')];
    const checkout = vi.spyOn(repo, 'checkout').mockResolvedValue();
    const create = vi.spyOn(repo, 'createBranch').mockResolvedValue();
    const onclose = vi.fn();
    render(BranchPicker, { props: { repo, anchor: undefined, open: true, onclose } });
    const input = screen.getByRole('textbox', { name: 'Filter branches' });
    return { checkout, create, onclose, input };
  }

  it('focuses the filter when it opens, even if focus was elsewhere', async () => {
    const repo = repoWith(status());
    repo.branches = [branch('main', true)];
    const other = document.createElement('button');
    document.body.appendChild(other);
    other.focus();
    const { rerender } = render(BranchPicker, {
      props: { repo, anchor: undefined, open: false, onclose: vi.fn() },
    });
    await rerender({ repo, anchor: undefined, open: true, onclose: vi.fn() });
    const input = screen.getByRole('textbox', { name: 'Filter branches' });
    expect(document.activeElement).toBe(input);
    // Something taking focus back straight after is undone next frame.
    other.focus();
    await new Promise((r) => requestAnimationFrame(() => r(null)));
    expect(document.activeElement).toBe(input);
    other.remove();
  });

  it('filters branches and checks out the highlighted one on Enter', async () => {
    const { checkout, onclose, input } = setup();
    await fireEvent.input(input, { target: { value: 'dev' } });
    expect(screen.getAllByRole('option')).toHaveLength(2); // develop + "Create branch"
    await fireEvent.keyDown(input, { key: 'Enter' });
    expect(onclose).toHaveBeenCalled();
    expect(checkout).toHaveBeenCalledWith('develop');
  });

  it('creates a branch when the typed name does not exist', async () => {
    const { create, input } = setup();
    await fireEvent.input(input, { target: { value: 'fix/typo' } });
    expect(screen.getByRole('option', { name: /Create branch “fix\/typo”/ })).toBeInTheDocument();
    await fireEvent.keyDown(input, { key: 'Enter' });
    expect(create).toHaveBeenCalledWith('fix/typo', true);
  });

  it('lists branches only on a remote below yours, and switches to one via a local copy', async () => {
    const repo = repoWith(status());
    const remote = (short: string) => ({
      ...branch(short),
      name: `refs/remotes/${short}`,
      isRemote: true,
    });
    repo.branches = [
      branch('main', true),
      remote('origin/HEAD'),
      remote('origin/main'),
      remote('origin/feature/gift-cards'),
    ];
    const switchTo = vi.spyOn(repo, 'switchToRemoteBranch').mockResolvedValue('feature/gift-cards');
    render(BranchPicker, { props: { repo, anchor: undefined, open: true, onclose: vi.fn() } });
    const options = screen.getAllByRole('option');
    // main (yours), then only the remote branch with no local copy.
    expect(options.map((o) => o.textContent?.trim())).toEqual([
      'main',
      'origin/feature/gift-cards',
    ]);
    expect(screen.getByText('Remote only')).toBeInTheDocument();
    const input = screen.getByRole('textbox', { name: 'Filter branches' });
    // Its full name matches it alone: nothing to create.
    await fireEvent.input(input, { target: { value: 'feature/gift-cards' } });
    expect(screen.getAllByRole('option')).toHaveLength(1);
    await fireEvent.input(input, { target: { value: 'gift' } });
    await fireEvent.keyDown(input, { key: 'Enter' });
    expect(switchTo).toHaveBeenCalledWith('origin/feature/gift-cards');
  });

  it('pinned branches come first, under Pinned; ⌘P pins the highlighted one', async () => {
    const { input } = setup();
    // main is pinned out of the box.
    expect(screen.getByText('Pinned')).toBeInTheDocument();
    expect(screen.getAllByRole('option')[0]).toHaveTextContent('main');
    expect(screen.getByRole('button', { name: 'Unpin main' })).toBeInTheDocument();
    // Highlight feature/login and pin it: it joins main at the top.
    const names = () => screen.getAllByRole('option').map((o) => o.textContent?.trim());
    const at = names().findIndex((n) => n?.startsWith('feature/login'));
    for (let i = 0; i < at; i++) await fireEvent.keyDown(input, { key: 'ArrowDown' });
    await fireEvent.keyDown(input, { key: 'p', metaKey: true });
    await waitFor(() => expect(names()[1]).toMatch(/^feature\/login/));
    expect(screen.getByRole('button', { name: 'Unpin feature/login' })).toBeInTheDocument();
    // The highlight followed it.
    await waitFor(() =>
      expect(screen.getAllByRole('option')[1]).toHaveAttribute('aria-selected', 'true'),
    );
  });

  it('unpinned branches are ordered by when you last checked them out', () => {
    const repo = repoWith(status());
    repo.branches = [
      branch('main', true),
      { ...branch('alpha'), lastCheckout: 100 },
      { ...branch('beta'), lastCheckout: 300 },
      branch('aaa-never'),
      { ...branch('gamma'), lastCheckout: 200 },
    ];
    render(BranchPicker, {
      props: { repo, anchor: undefined, open: true, onclose: vi.fn() },
    });
    const names = screen.getAllByRole('option').map((o) => o.textContent?.trim().split(/\s/)[0]);
    expect(names.slice(0, 5)).toEqual(['main', 'beta', 'gamma', 'alpha', 'aaa-never']);
  });

  it('arrows move the highlight', async () => {
    const { checkout, input } = setup();
    await fireEvent.keyDown(input, { key: 'ArrowDown' });
    await fireEvent.keyDown(input, { key: 'Enter' });
    // main is pinned by default and listed first; one step down is the next branch.
    expect(checkout).toHaveBeenCalledTimes(1);
    expect(checkout.mock.calls[0][0]).not.toBe('main');
  });
});

describe('TitleBar', () => {
  beforeEach(() => {
    localStorage.clear();
    __resetPanelsStore();
  });

  function setup(view: 'changes' | 'prs' = 'changes', files = [entry('a.ts')]) {
    const repo = new RepoStore('/repo');
    repo.status = status({ branch: 'feature/a-really-long-branch-name', unstaged: files });
    repo.view = view;
    const onRepositories = vi.fn();
    const onPalette = vi.fn();
    render(TitleBar, { props: { repo, repoName: 'repo', onRepositories, onPalette } });
    return { repo, onRepositories, onPalette };
  }

  it('the repo name opens Repositories and the command bar opens the palette', async () => {
    const { onRepositories, onPalette } = setup();
    await fireEvent.click(screen.getByRole('button', { name: /^repo/ }));
    expect(onRepositories).toHaveBeenCalledTimes(1);
    await fireEvent.click(screen.getByRole('button', { name: 'Command palette' }));
    expect(onPalette).toHaveBeenCalledTimes(1);
    expect(screen.getByText('Do something...')).toBeInTheDocument();
  });

  it('shows the full branch name and opens the branch picker', async () => {
    const { repo } = setup();
    const branch = screen.getByRole('button', { name: /feature\/a-really-long-branch-name/ });
    await fireEvent.click(branch);
    expect(repo.branchPickerOpen).toBe(true);
  });

  it('Show / Hide details toggles the details panel', async () => {
    setup();
    const panels = usePanels();
    await fireEvent.click(screen.getByRole('button', { name: /Hide details/ }));
    expect(panels.details).toBe(false);
    expect(screen.getByRole('button', { name: /Show details/ })).toBeInTheDocument();
  });

  it('has no details toggle on views without a details panel yet', () => {
    setup('prs');
    expect(screen.queryByRole('button', { name: /details/ })).toBeNull();
  });

  it('Changes with no files to diff has no details panel, so no toggle', () => {
    setup('changes', []);
    expect(screen.queryByRole('button', { name: /details/ })).toBeNull();
  });

  it('…but a local commit open in its panel brings the toggle back', async () => {
    const { repo } = setup('changes', []);
    repo.history.changesCommit = 'a41c9e2aaaa';
    expect(await screen.findByRole('button', { name: /details/ })).toBeInTheDocument();
  });

  describe('branch right-click menu', () => {
    function openMenu(over: Partial<RepoStatus> = {}) {
      const repo = new RepoStore('/repo');
      repo.status = status({ branch: 'feature/x', upstream: 'origin/feature/x', ...over });
      repo.branches = [branch('main'), branch('feature/x', true)];
      repo.remotes = [{ name: 'origin', url: 'git@github.com:acme/web.git' }];
      repo.hasForge = true;
      render(TitleBar, {
        props: { repo, repoName: 'repo', onRepositories: vi.fn(), onPalette: vi.fn() },
      });
      const name = repo.status.branch as string;
      const btn = screen.getByRole('button', { name: new RegExp(`^${name}`) });
      return { repo, btn };
    }

    it('copies the branch name', async () => {
      const writeText = vi.fn().mockResolvedValue(undefined);
      Object.assign(navigator, { clipboard: { writeText } });
      const { btn } = openMenu();
      await fireEvent.contextMenu(btn);
      await fireEvent.click(screen.getByRole('menuitem', { name: /Copy branch name/ }));
      expect(writeText).toHaveBeenCalledWith('feature/x');
      await waitFor(() => expect(screen.queryByRole('menu')).toBeNull());
    });

    it('switches to main, and offers the branch picker, sync and a pull request', async () => {
      const { repo, btn } = openMenu({ ahead: 2 });
      const checkout = vi.spyOn(repo, 'checkout').mockResolvedValue();
      await fireEvent.contextMenu(btn);
      const menu = screen.getByRole('menu');
      for (const name of [
        /Switch branch/,
        /Fetch origin/,
        /^Pull/,
        /Push \(2\)/,
        /Open pull request/,
        /Show in Branches/,
      ])
        expect(within(menu).getByRole('menuitem', { name })).toBeInTheDocument();
      await fireEvent.click(within(menu).getByRole('menuitem', { name: /Switch to main/ }));
      await waitFor(() => expect(checkout).toHaveBeenCalledWith('main'));
    });

    it('on main: Switch to main is disabled and there is no pull request to open', async () => {
      const { btn } = openMenu({ branch: 'main', upstream: 'origin/main' });
      await fireEvent.contextMenu(btn);
      expect(screen.getByRole('menuitem', { name: /Switch to main/ })).toBeDisabled();
      expect(screen.queryByRole('menuitem', { name: /pull request/ })).toBeNull();
    });

    it('a merged branch gone from the remote offers to go back to its base and delete it', async () => {
      const { repo, btn } = openMenu({
        upstream: null,
        upstreamGone: true,
        mergedInto: 'origin/main',
        baseBranch: 'main',
      });
      const leave = vi
        .spyOn(repo, 'leaveMergedBranch')
        .mockResolvedValue({ branch: 'feature/x', base: 'main', pulled: 0 });
      await fireEvent.contextMenu(btn);
      expect(screen.getByRole('menuitem', { name: /^Push again/ })).toBeInTheDocument();
      await fireEvent.click(
        screen.getByRole('menuitem', { name: /Switch to main and delete branch/ }),
      );
      await waitFor(() => expect(leave).toHaveBeenCalled());
    });
  });

  it('on the Repositories page there is no repo or branch, just the command bar', () => {
    render(TitleBar, {
      props: { repo: null, onRepositories: vi.fn(), onPalette: vi.fn() },
    });
    expect(screen.getByText('Commitment')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Command palette' })).toBeInTheDocument();
  });
});

describe('ViewsSidebar', () => {
  function setup(compact = false) {
    const repo = new RepoStore('/repo');
    repo.status = status({
      staged: [entry('a.ts')],
      unstaged: [entry('a.ts'), entry('b.ts')],
    });
    repo.branches = [
      branch('main', true),
      branch('dev'),
      { ...branch('origin/main'), name: 'refs/remotes/origin/main', isRemote: true },
    ];
    const onView = vi.fn();
    const onSettings = vi.fn();
    const onToggleCompact = vi.fn();
    render(ViewsSidebar, { props: { repo, onView, onSettings, onToggleCompact, compact } });
    return { repo, onView, onSettings, onToggleCompact };
  }

  it('compact: icons only, with the name, count and key in each tooltip', () => {
    setup(true);
    // Screen readers get the count too, in words.
    const changes = screen.getByRole('button', { name: 'Changes, 2 changed files' });
    expect(changes).toHaveAttribute('title', 'Changes · 2 (C)');
    expect(screen.getByRole('button', { name: 'Branches, 2 branches' })).toBeInTheDocument();
    expect(changes).not.toHaveTextContent('Changes');
    expect(screen.getByRole('button', { name: 'Expand sidebar' })).toBeInTheDocument();
  });

  it('lists the views with counts, marking the current one', () => {
    setup();
    const nav = screen.getByRole('navigation', { name: 'Views' });
    const changes = within(nav).getByRole('button', { name: /Changes/ });
    expect(changes).toHaveAttribute('aria-current', 'page');
    // a.ts is partly staged: it counts once.
    expect(changes).toHaveTextContent('Changes 2');
    expect(changes).toHaveAccessibleName('Changes, 2 changed files');
    expect(within(nav).getByRole('button', { name: /Branches/ })).toHaveTextContent('Branches 2');
    expect(within(nav).queryByRole('button', { name: /All shortcuts/ })).toBeNull();
    for (const name of ['History', 'Stashes', 'Pull requests', 'Settings', 'Collapse sidebar']) {
      expect(within(nav).getByRole('button', { name: new RegExp(name) })).toBeInTheDocument();
    }
  });

  it('clicking a view opens it; Settings and the collapse button have their own actions', async () => {
    const { onView, onSettings, onToggleCompact } = setup();
    await fireEvent.click(screen.getByRole('button', { name: /Stashes/ }));
    expect(onView).toHaveBeenCalledWith('stashes', true);
    await fireEvent.click(screen.getByRole('button', { name: /Settings/ }));
    expect(onSettings).toHaveBeenCalled();
    await fireEvent.click(screen.getByRole('button', { name: 'Collapse sidebar' }));
    expect(onToggleCompact).toHaveBeenCalled();
  });

  it('arrows open each view as they reach it, keeping the keyboard here; Enter moves in', async () => {
    const { onView, onSettings } = setup();
    const changes = screen.getByRole('button', { name: /Changes/ });
    changes.focus();
    await fireEvent.keyDown(changes, { key: 'ArrowDown' });
    expect(document.activeElement).toBe(screen.getByRole('button', { name: /History/ }));
    expect(onView).toHaveBeenLastCalledWith('history', false);
    await fireEvent.keyDown(document.activeElement!, { key: 'Enter' });
    expect(onView).toHaveBeenLastCalledWith('history', true);
    // Arrowing onto Settings doesn't open it.
    await fireEvent.keyDown(document.activeElement!, { key: 'End' });
    expect(document.activeElement).toBe(screen.getByRole('button', { name: /Settings/ }));
    expect(onSettings).not.toHaveBeenCalled();
  });
});
