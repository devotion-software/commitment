/**
 * UI tests for the repository header: the smart sync button picks the most
 * useful action for the branch's state, and the branch picker switches to or
 * creates a branch from the keyboard.
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/svelte';
import type { BranchInfo, RepoStatus } from '$lib/types';

vi.mock('$lib/commands/advanced', () => ({
  stashList: vi.fn().mockResolvedValue([]),
  listWorktrees: vi.fn().mockResolvedValue([]),
  listSubmodules: vi.fn().mockResolvedValue([]),
  lfsStatus: vi.fn().mockResolvedValue({ patterns: [] }),
  getSigningConfig: vi
    .fn()
    .mockResolvedValue({ signCommits: false, signingKey: null, format: null }),
  bisectState: vi
    .fn()
    .mockResolvedValue({ inProgress: false, current: null, remaining: 0, firstBad: null }),
  operationState: vi.fn().mockResolvedValue({ kind: 'clean', conflicted: [] }),
}));

import SyncButton from '$lib/components/header/SyncButton.svelte';
import BranchPicker from '$lib/components/header/BranchPicker.svelte';
import RepoHeader from '$lib/components/header/RepoHeader.svelte';
import { usePanels, __resetPanelsStore } from '$lib/stores/panels.svelte';
import { RepoStore, useRepo } from '$lib/stores/repo.svelte';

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

  it('arrows move the highlight', async () => {
    const { checkout, input } = setup();
    await fireEvent.keyDown(input, { key: 'ArrowDown' });
    await fireEvent.keyDown(input, { key: 'Enter' });
    // main is pinned by default and listed first; one step down is the next branch.
    expect(checkout).toHaveBeenCalledTimes(1);
    expect(checkout.mock.calls[0][0]).not.toBe('main');
  });
});

describe('RepoHeader', () => {
  beforeEach(() => {
    localStorage.clear();
    __resetPanelsStore();
  });

  const props = {
    tab: { id: 't1', path: '/repo', name: 'repo' },
    onOpenProject: vi.fn(),
    onHome: vi.fn(),
  };

  it('shows the Changes / History toggle normally', () => {
    render(RepoHeader, { props });
    expect(screen.getByRole('tab', { name: 'History' })).toBeInTheDocument();
  });

  it('has no Pull requests button (the right panel tab and r cover it)', () => {
    const repo = useRepo('/repo');
    repo.hasForge = true;
    render(RepoHeader, { props });
    expect(screen.queryByRole('button', { name: /Pull requests/ })).toBeNull();
  });

  it('hides it in single panel mode, where History is its own panel', () => {
    usePanels().setSinglePanel(true);
    render(RepoHeader, { props });
    expect(screen.queryByRole('tab', { name: 'History' })).toBeNull();
  });
});
