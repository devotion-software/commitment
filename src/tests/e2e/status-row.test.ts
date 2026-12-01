/**
 * UI tests for the bottom status row: what it reports about the open
 * repository, and the panel toggle buttons at either end.
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/svelte';
import type { RepoStatus } from '$lib/types';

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

import StatusRow from '$lib/components/StatusRow.svelte';
import { RepoStore } from '$lib/stores/repo.svelte';
import { usePanels, __resetPanelsStore } from '$lib/stores/panels.svelte';

function entry(path: string) {
  return { path, status: 'modified' } as RepoStatus['staged'][number];
}

function repoWith(status: Partial<RepoStatus>, url = 'git@github.com:acme/widgets.git') {
  const repo = new RepoStore('/repo');
  repo.status = {
    branch: 'main',
    upstream: 'origin/main',
    ahead: 0,
    behind: 0,
    detached: false,
    staged: [],
    unstaged: [],
    ...status,
  };
  repo.remotes = [{ name: 'origin', url }];
  return repo;
}

describe('StatusRow', () => {
  beforeEach(() => {
    localStorage.clear();
    __resetPanelsStore();
  });

  it('shows the branch, upstream, divergence, remote and change summary', () => {
    const repo = repoWith({
      ahead: 2,
      behind: 1,
      staged: [entry('a.ts')],
      unstaged: [entry('a.ts'), entry('b.ts')],
    });
    render(StatusRow, { props: { repo, projectCount: 3 } });
    const bar = screen.getByRole('status', { name: 'Status bar' });
    expect(bar).toHaveTextContent('main');
    expect(bar).toHaveTextContent('→ origin/main');
    expect(bar).toHaveTextContent('↑2');
    expect(bar).toHaveTextContent('↓1');
    expect(bar).toHaveTextContent('github.com/acme/widgets');
    expect(bar).toHaveTextContent('2 changed · 1 staged');
  });

  it('shortens https remotes and reports a clean tree', () => {
    const repo = repoWith({}, 'https://user@gitlab.example.com/team/app.git');
    render(StatusRow, { props: { repo, projectCount: 3 } });
    const bar = screen.getByRole('status', { name: 'Status bar' });
    expect(bar).toHaveTextContent('gitlab.example.com/team/app');
    expect(bar).toHaveTextContent('Clean');
  });

  it('flags an unpublished branch', () => {
    const repo = repoWith({ branch: 'feature', upstream: null });
    render(StatusRow, { props: { repo, projectCount: 3 } });
    expect(screen.getByRole('status', { name: 'Status bar' })).toHaveTextContent('not published');
  });

  it('shows the project count with no repository open, toggles disabled', () => {
    render(StatusRow, { props: { repo: null, projectCount: 1 } });
    expect(screen.getByRole('status', { name: 'Status bar' })).toHaveTextContent('1 project');
    expect(screen.getByRole('button', { name: /Projects panel/ })).toBeDisabled();
  });

  it('the end buttons toggle the projects rail and the side panel', async () => {
    const repo = repoWith({});
    const panels = usePanels();
    render(StatusRow, { props: { repo, projectCount: 3 } });
    const projects = screen.getByRole('button', { name: /Projects panel expanded/ });
    await fireEvent.click(projects);
    expect(panels.railMode).toBe('compact');
    await fireEvent.click(projects);
    expect(panels.railMode).toBe('hidden');
    await fireEvent.click(screen.getByRole('button', { name: 'Hide side panel' }));
    expect(panels.collapsed.sidebar).toBe(true);
  });
});
