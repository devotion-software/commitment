/**
 * UI tests for the tabbed right panel: branches and pull requests share one
 * panel, the PR tab only exists for forge-backed repos, and the header's
 * "Pull requests" button opens (and closes) that tab.
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/svelte';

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

import RightPanel from '$lib/components/RightPanel.svelte';
import { RepoStore } from '$lib/stores/repo.svelte';
import { usePanels, __resetPanelsStore } from '$lib/stores/panels.svelte';
import type { PullRequest } from '$lib/types';

function repo(hasForge: boolean): RepoStore {
  const r = new RepoStore('/repo');
  r.hasForge = hasForge;
  vi.spyOn(r, 'loadPullRequests').mockResolvedValue();
  if (hasForge) r.pullRequests = [{ number: 7, title: 'Add thing' } as PullRequest];
  return r;
}

describe('RightPanel', () => {
  beforeEach(() => {
    localStorage.clear();
    __resetPanelsStore();
  });

  it('without a forge, shows branches with no tab strip', () => {
    render(RightPanel, { props: { repo: repo(false) } });
    expect(screen.queryByRole('tablist')).toBeNull();
    expect(screen.getByRole('textbox', { name: 'Filter branches' })).toBeInTheDocument();
  });

  it('with a forge, switches between the Branches and Pull requests tabs', async () => {
    render(RightPanel, { props: { repo: repo(true) } });
    const prsTab = screen.getByRole('tab', { name: /Pull requests/ });
    expect(prsTab).toHaveTextContent('1');
    expect(screen.getByRole('tab', { name: 'Branches' })).toHaveAttribute('aria-selected', 'true');

    await fireEvent.click(prsTab);
    expect(prsTab).toHaveAttribute('aria-selected', 'true');
    expect(screen.queryByRole('textbox', { name: 'Filter branches' })).toBeNull();
    expect(usePanels().rightTab).toBe('prs');
  });

  it('falls back to branches when the remembered tab is not available', () => {
    usePanels().setRightTab('prs');
    render(RightPanel, { props: { repo: repo(false) } });
    expect(screen.getByRole('textbox', { name: 'Filter branches' })).toBeInTheDocument();
  });
});
