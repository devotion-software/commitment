import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, waitFor } from '@testing-library/svelte';
import { flushSync } from 'svelte';
import { invoke } from '@tauri-apps/api/core';
import TrayStatusHost from '../../tests/fixtures/TrayStatusHost.svelte';
import { __resetRepoStores, useRepo } from './repo.svelte';
import type { RepoStatus } from '$lib/types';

const mockInvoke = vi.mocked(invoke);

function status(ahead: number, behind: number): RepoStatus {
  return {
    branch: 'main',
    upstream: 'origin/main',
    ahead,
    behind,
    detached: false,
    staged: [],
    unstaged: [],
  };
}

function trayCalls() {
  return mockInvoke.mock.calls
    .filter(([cmd]) => cmd === 'set_tray_status')
    .map(([, args]) => (args as { active: { path: string; ahead: number } | null }).active);
}

describe('menu bar status', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    __resetRepoStores();
    mockInvoke.mockResolvedValue(null);
  });

  it("follows a newly opened project's status once it loads", async () => {
    const { component } = render(TrayStatusHost);
    component.open('/r/a');
    flushSync();
    useRepo('/r/a').status = status(1, 0);
    flushSync();

    // Switch: the menu bar's lookup is the first to ask for /r/b's store.
    component.open('/r/b');
    flushSync();
    useRepo('/r/b').status = status(3, 2);
    flushSync();

    await waitFor(() =>
      expect(trayCalls().at(-1)).toMatchObject({ path: '/r/b', name: 'b', ahead: 3, behind: 2 }),
    );
  });

  it('clears when no project is open and skips unchanged reports', () => {
    const { component } = render(TrayStatusHost);
    component.open('/r/a');
    flushSync();
    useRepo('/r/a').status = status(1, 0);
    flushSync();
    useRepo('/r/a').status = status(1, 0);
    flushSync();
    component.open(null);
    flushSync();

    const calls = trayCalls();
    expect(calls.filter((c) => c?.ahead === 1)).toHaveLength(1);
    expect(calls.at(-1)).toBeNull();
  });
});
