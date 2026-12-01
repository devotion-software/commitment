/**
 * History view layout: the commit list is resizable (and remembered), and in
 * graph mode rows start just past the graph so ref badges never sit under it.
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/svelte';
import type { CommitGraph, GraphCommit } from '$lib/types';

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

import HistoryView from '$lib/components/HistoryView.svelte';
import { RepoStore } from '$lib/stores/repo.svelte';
import { usePanels, __resetPanelsStore, PANEL_CONFIG } from '$lib/stores/panels.svelte';

function commit(oid: string, column = 0, refs: GraphCommit['refs'] = []): GraphCommit {
  return {
    oid,
    shortOid: oid.slice(0, 7),
    summary: `Commit ${oid}`,
    author: 'A',
    authorEmail: 'a@x',
    timestamp: 0,
    parents: [],
    column,
    refs,
  };
}

function setup(columns = 2) {
  const repo = new RepoStore('/repo');
  repo.graph = {
    commits: [
      commit('aaaaaaa1', 0, [{ name: 'main', kind: 'head' } as GraphCommit['refs'][number]]),
      commit('bbbbbbb2', 1),
    ],
    edges: [],
    columns,
  } as CommitGraph;
  render(HistoryView, { props: { repo } });
  return repo;
}

describe('HistoryView', () => {
  beforeEach(() => {
    localStorage.clear();
    __resetPanelsStore();
  });

  it('rows start just past the graph, however many lanes it has', () => {
    setup(2);
    const list = screen.getByRole('listbox', { name: 'Commit history' });
    expect(list.style.getPropertyValue('--graph-w')).toBe('42px'); // (2 + 1) × 14
  });

  it('the commit list is resizable from its edge', async () => {
    setup();
    const handle = screen.getByRole('separator', { name: 'Resize commit list' });
    expect(handle).toHaveAttribute('aria-valuenow', String(PANEL_CONFIG.history.default));
    await fireEvent.keyDown(handle, { key: 'ArrowRight' });
    expect(usePanels().widths.history).toBe(PANEL_CONFIG.history.default + 8);
  });
});
