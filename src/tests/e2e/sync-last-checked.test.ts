/**
 * The sync button says when the remote was last checked, and warns once
 * that's well past the auto-fetch interval.
 */
import { describe, it, expect } from 'vitest';
import { render, screen } from '@testing-library/svelte';
import SyncButton from '$lib/components/header/SyncButton.svelte';
import { RepoStore } from '$lib/stores/repo.svelte';
import type { RemoteOverview, RepoStatus } from '$lib/types';

function repoFetched(secondsAgo: number | null) {
  const repo = new RepoStore('/repo');
  repo.remotes = [{ name: 'origin', url: 'x' }];
  repo.status = {
    branch: 'main',
    upstream: 'origin/main',
    ahead: 0,
    behind: 0,
    detached: false,
    unstaged: [],
    staged: [],
  } as unknown as RepoStatus;
  repo.remoteOverview = {
    lastFetched: secondsAgo === null ? null : Math.floor(Date.now() / 1000) - secondsAgo,
  } as RemoteOverview;
  return repo;
}

describe('Sync button: last checked', () => {
  it('shows a recent check plainly, and in the tooltip', () => {
    render(SyncButton, { props: { repo: repoFetched(5 * 60) } });
    const checked = screen.getByTestId('last-checked');
    expect(checked).toHaveTextContent('5m ago');
    expect(checked).not.toHaveClass('stale');
    expect(screen.getByRole('button', { name: /Fetch/ }).title).toMatch(
      /Last checked origin 5m ago/,
    );
  });

  it('warns when the last check is hours old, or there never was one', () => {
    const { unmount } = render(SyncButton, { props: { repo: repoFetched(3 * 3600) } });
    expect(screen.getByTestId('last-checked')).toHaveTextContent('3h ago');
    expect(screen.getByTestId('last-checked')).toHaveClass('stale');
    unmount();
    render(SyncButton, { props: { repo: repoFetched(null) } });
    expect(screen.getByTestId('last-checked')).toHaveTextContent('never checked');
    expect(screen.getByTestId('last-checked')).toHaveClass('stale');
  });
});
