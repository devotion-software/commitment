/**
 * The History view (SPEC §4): filter chips, ref pills in plain words, the
 * uncommitted row, rows clear of the graph, and the details panel (status
 * pill, files with their diffs, the action grid).
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, within } from '@testing-library/svelte';
import { tick } from 'svelte';
import type { CommitGraph, GraphCommit, RepoStatus } from '$lib/types';

vi.mock('$lib/commands/credentials', () => ({
  listAccounts: vi.fn().mockResolvedValue([]),
}));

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
  resetPreview: vi.fn().mockResolvedValue({
    branch: 'feature',
    leaving: 1,
    leavingPushed: 1,
    gaining: 0,
    uncommitted: ['src/a.ts'],
  }),
}));

import HistoryView from '$lib/components/HistoryView.svelte';
import { RepoStore } from '$lib/stores/repo.svelte';
import { usePanels, __resetPanelsStore, PANEL_CONFIG } from '$lib/stores/panels.svelte';
import { usePreferences, __resetPreferencesStore } from '$lib/stores/preferences.svelte';
import type { FileDiff } from '$lib/types';

function commit(
  oid: string,
  column = 0,
  refs: GraphCommit['refs'] = [],
  authorEmail = 'a@x',
): GraphCommit {
  return {
    oid,
    shortOid: oid.slice(0, 7),
    summary: `Commit ${oid}`,
    author: 'A',
    authorEmail,
    timestamp: 0,
    parents: [],
    column,
    refs,
  };
}

function setup(columns = 2, withDetail = false) {
  const repo = new RepoStore('/repo');
  repo.history.graph = {
    commits: [
      commit('aaaaaaa1', 0, [
        { name: 'HEAD', kind: 'head' },
        { name: 'feature', kind: 'localBranch' },
        { name: 'origin/feature', kind: 'remoteBranch' },
      ]),
      commit('bbbbbbb2', 1, [{ name: 'main', kind: 'localBranch' }], 'me@acme.com'),
    ],
    edges: [],
    columns,
  } as CommitGraph;
  repo.remotes = [{ name: 'origin', url: 'git@github.com:acme/web.git' }];
  repo.identity = { name: 'Me', email: 'me@acme.com' };
  repo.remoteOverview = {
    latest: null,
    base: 'main',
    baseRef: 'origin/main',
    onBase: false,
    baseBehind: 0,
    baseAhead: 1,
    lastFetched: null,
  };
  if (withDetail) {
    repo.history.selectedCommit = 'aaaaaaa1';
    repo.history.commitDetail = {
      info: {
        oid: 'aaaaaaa1',
        shortOid: 'aaaaaaa',
        summary: 'Commit aaaaaaa1',
        body: '',
        author: 'A',
        authorEmail: 'a@x',
        timestamp: 0,
        parents: [],
      },
      files: [
        {
          path: 'src/a.ts',
          oldPath: null,
          status: 'modified',
          binary: false,
          additions: 3,
          deletions: 1,
        },
        {
          path: 'src/b.ts',
          oldPath: null,
          status: 'new',
          binary: false,
          additions: 2,
          deletions: 0,
        },
      ],
      signature: null,
    } as unknown as RepoStore['history']['commitDetail'];
  }
  // Opened files' diffs load on demand: answer from the fixture.
  vi.spyOn(repo.history, 'loadCommitFileDiff').mockImplementation(async (file: string) => {
    repo.history.commitFileDiffs = {
      ...repo.history.commitFileDiffs,
      [file]: {
        path: file,
        oldPath: null,
        status: 'modified',
        binary: false,
        hunks: [],
      } as FileDiff,
    };
  });
  render(HistoryView, { props: { repo } });
  return repo;
}

describe('HistoryView', () => {
  beforeEach(() => {
    localStorage.clear();
    __resetPanelsStore();
    __resetPreferencesStore();
  });

  it('a commit’s menu makes a new branch there, switched to or not', async () => {
    const repo = setup();
    const create = vi.spyOn(repo, 'createBranch').mockResolvedValue();
    const row = document.querySelectorAll<HTMLElement>('.commit-row')[1];
    await fireEvent.contextMenu(row);
    await fireEvent.click(screen.getByRole('menuitem', { name: /New branch here/ }));
    const dialog = await screen.findByRole('dialog', { name: 'New branch here' });
    expect(within(dialog).getByText('bbbbbbb')).toBeInTheDocument();
    const create_ = within(dialog).getByRole('button', { name: 'Create branch' });
    expect(create_).toBeDisabled();
    await fireEvent.input(within(dialog).getByLabelText('New branch name'), {
      target: { value: 'fix/old-bug' },
    });
    await fireEvent.click(within(dialog).getByRole('checkbox', { name: /Switch to it/ }));
    await fireEvent.click(create_);
    expect(create).toHaveBeenCalledWith('fix/old-bug', false, 'bbbbbbb2');
    await tick();
    expect(screen.queryByRole('dialog', { name: 'New branch here' })).toBeNull();
  });

  it('a commit’s menu checks it out and reverts it, like its panel', async () => {
    const repo = setup();
    const checkout = vi.spyOn(repo, 'checkoutCommit').mockResolvedValue();
    const revert = vi.spyOn(repo, 'revertCommit').mockResolvedValue('new');
    const row = document.querySelectorAll<HTMLElement>('.commit-row')[1];
    await fireEvent.contextMenu(row);
    await fireEvent.click(screen.getByRole('menuitem', { name: /Check out/ }));
    expect(checkout).toHaveBeenCalledWith('bbbbbbb2');
    await fireEvent.contextMenu(row);
    await fireEvent.click(screen.getByRole('menuitem', { name: /Revert commit/ }));
    expect(revert).toHaveBeenCalledWith('bbbbbbb2');
  });

  it('Reset branch to here explains each mode; discarding is a danger button listing what’s lost', async () => {
    const repo = setup();
    const reset = vi.spyOn(repo, 'resetTo').mockResolvedValue();
    const row = document.querySelectorAll<HTMLElement>('.commit-row')[1];
    await fireEvent.contextMenu(row);
    await fireEvent.click(screen.getByRole('menuitem', { name: /Reset branch to here/ }));
    const dialog = await screen.findByRole('dialog', { name: 'Reset branch to here' });
    expect(await within(dialog).findByText(/1 commit after it will no longer/)).toBeInTheDocument();
    expect(within(dialog).getByRole('alert')).toHaveTextContent(/already\s+pushed/);
    // Mixed by default: a plain Reset, nothing listed as lost.
    expect(within(dialog).getByRole('radio', { name: /unstaged/ })).toBeChecked();
    expect(within(dialog).queryByText('src/a.ts')).toBeNull();
    await fireEvent.click(within(dialog).getByRole('radio', { name: /Discard everything/ }));
    expect(within(dialog).getByText('src/a.ts')).toBeInTheDocument();
    const go = within(dialog).getByRole('button', { name: 'Discard and reset' });
    expect(go).toHaveClass('danger');
    await fireEvent.click(go);
    expect(reset).toHaveBeenCalledWith('bbbbbbb2', 'hard');
  });

  it('the Show chips are one Tab stop, and ←/→ choose the next', async () => {
    const repo = setup();
    const filter = vi.spyOn(repo.history, 'setHistoryFilter').mockResolvedValue();
    const radios = within(screen.getByRole('radiogroup', { name: 'Show' })).getAllByRole('radio');
    const checked = radios.find((r) => r.getAttribute('aria-checked') === 'true')!;
    expect(radios.filter((r) => r.tabIndex === 0)).toEqual([checked]);
    checked.focus();
    await fireEvent.keyDown(checked, { key: 'ArrowRight' });
    expect(filter).toHaveBeenCalled();
  });

  it('g opens Go to branch; picking one selects its latest commit', async () => {
    const repo = setup();
    repo.branches = [
      {
        name: 'refs/heads/feature',
        shorthand: 'feature',
        isHead: true,
        isRemote: false,
        upstream: null,
        targetOid: 'aaaaaaa1',
      },
      {
        name: 'refs/heads/main',
        shorthand: 'main',
        isHead: false,
        isRemote: false,
        upstream: null,
        targetOid: 'bbbbbbb2',
      },
    ];
    const select = vi.spyOn(repo.history, 'selectCommit').mockImplementation(async (oid) => {
      repo.history.selectedCommit = oid;
    });
    await tick();
    const list = screen.getByRole('listbox', { name: 'Commit history' });
    await fireEvent.keyDown(list, { key: 'g' });
    const input = screen.getByRole('textbox', { name: 'Find a branch' });
    await fireEvent.input(input, { target: { value: 'mai' } });
    await fireEvent.keyDown(input, { key: 'Enter' });
    await tick();
    expect(select).toHaveBeenLastCalledWith('bbbbbbb2');
    expect(screen.queryByRole('dialog', { name: 'Go to branch' })).toBeNull();
  });

  it('offers older commits when the list is full, and ↓ off the end loads them', async () => {
    const repo = setup();
    repo.history.graphLimit = 2; // the fixture's two commits fill it
    const more = vi.spyOn(repo.history, 'loadMoreHistory').mockResolvedValue();
    await tick();
    await fireEvent.click(screen.getByRole('button', { name: 'Load older commits' }));
    expect(more).toHaveBeenCalledTimes(1);
    const list = screen.getByRole('listbox', { name: 'Commit history' });
    repo.history.selectedCommit = 'bbbbbbb2';
    await tick();
    await fireEvent.keyDown(list, { key: 'ArrowDown' });
    expect(more).toHaveBeenCalledTimes(2);
  });

  it('with thousands of commits, renders only the rows near view; End reaches the last', async () => {
    const repo = setup();
    const many = Array.from({ length: 5000 }, (_, i) => commit(`c${String(i).padStart(7, '0')}`));
    repo.history.graph = {
      commits: many,
      edges: many.slice(1).map((_, i) => ({
        fromRow: i,
        fromColumn: 0,
        toRow: i + 1,
        toColumn: 0,
      })),
      columns: 1,
    } as CommitGraph;
    vi.spyOn(repo.history, 'selectCommit').mockResolvedValue();
    await tick();
    const list = screen.getByRole('listbox', { name: 'Commit history' });
    const rows = () => within(list).getAllByRole('option');
    expect(rows().length).toBeLessThan(200);
    expect(rows()[0]).toHaveAccessibleName(/Commit c000000/);
    // The rest is spacing, so the scroll height is still every row's.
    expect(list.style.paddingBottom).toBe(`${(5000 - rows().length) * 34}px`);
    expect(document.querySelectorAll('svg.graph circle.dot').length).toBe(rows().length);

    await fireEvent.keyDown(list, { key: 'End' });
    await tick();
    await tick();
    expect(rows().length).toBeLessThan(200);
    const last = within(list).getByRole('option', { name: /Commit c0004999/ });
    expect(last).toHaveFocus();
  });

  it('rows start just past the graph, however many lanes it has', () => {
    setup(2);
    const list = screen.getByRole('listbox', { name: 'Commit history' });
    expect(list.style.getPropertyValue('--graph-w')).toBe('42px'); // (2 + 1) × 14
  });

  it('the details panel is resizable from its left edge', async () => {
    setup();
    const handle = screen.getByRole('separator', { name: 'Resize commit details' });
    expect(handle).toHaveAttribute('aria-valuenow', String(PANEL_CONFIG.history.default));
    await fireEvent.keyDown(handle, { key: 'ArrowLeft' });
    expect(usePanels().widths.history).toBe(PANEL_CONFIG.history.default + 8);
  });

  it('with the graph setting off there is no graph and rows start at the edge', () => {
    usePreferences().current.showCommitGraph = false;
    const { container } = render(HistoryView, { props: { repo: setupRepoOnly() } });
    expect(container.querySelector('.graph-layer')).toBeNull();
  });

  it('filter chips: This branch + main by default; Only mine shows just my commits', async () => {
    const repo = setup();
    const setFilter = vi.spyOn(repo.history, 'setHistoryFilter').mockImplementation(async (f) => {
      repo.history.historyFilter = f;
    });
    expect(screen.getByRole('radio', { name: 'This branch + main' })).toHaveAttribute(
      'aria-checked',
      'true',
    );
    await fireEvent.click(screen.getByRole('radio', { name: 'Only mine' }));
    expect(setFilter).toHaveBeenCalledWith('mine');
    const rows = within(screen.getByRole('listbox', { name: 'Commit history' })).getAllByRole(
      'option',
    );
    expect(rows).toHaveLength(1);
    expect(rows[0]).toHaveTextContent('Commit bbbbbbb2');
  });

  it('ref pills are in plain words', () => {
    setup();
    const rows = within(screen.getByRole('listbox', { name: 'Commit history' })).getAllByRole(
      'option',
    );
    expect(within(rows[0]).getByText('You are here')).toHaveClass('head');
    expect(within(rows[0]).getByText('feature')).toHaveClass('local');
    // The remote copy of a branch shown on the same row is just "on GitHub".
    expect(within(rows[0]).getByText('on GitHub')).toHaveAttribute('title', 'origin/feature');
    expect(within(rows[1]).getByText('main')).toHaveClass('main');
  });

  it('shows Uncommitted changes first when the tree is dirty', async () => {
    const repo = setup();
    repo.status = {
      branch: 'feature',
      upstream: null,
      ahead: 0,
      behind: 0,
      detached: false,
      staged: [],
      unstaged: [
        {
          path: 'x.ts',
          origPath: null,
          status: 'modified',
          staged: false,
          unstaged: true,
          additions: 1,
          deletions: 0,
        },
      ],
    } as RepoStatus;
    await tick();
    expect(screen.getByText('Uncommitted changes · 1 file')).toBeInTheDocument();
  });

  it('details: status pill, every file folded, and the action grid', async () => {
    const repo = setup(1, true);
    repo.unpushed = [{ ...repo.history.commitDetail!.info, additions: 1, deletions: 0 }];
    await tick();
    const panel = screen.getByRole('complementary', { name: 'Commit details' });
    expect(within(panel).getByText('Committed · not on GitHub yet')).toBeInTheDocument();
    expect(within(panel).getByText('2 files changed')).toBeInTheDocument();
    // Each file's +/− comes with the list; its lines load when it's opened.
    expect(within(panel).getByText('+3')).toBeInTheDocument();
    expect(repo.history.loadCommitFileDiff).not.toHaveBeenCalled();
    const rows = Array.from(panel.querySelectorAll<HTMLElement>('.file-row'));
    expect(rows.map((r) => r.getAttribute('aria-expanded'))).toEqual(['false', 'false']);
    expect(rows[0]).toHaveTextContent('a.ts');
    expect(rows[1]).toHaveTextContent('b.ts');
    // Opening one loads its lines.
    await fireEvent.click(rows[0]);
    expect(repo.history.loadCommitFileDiff).toHaveBeenCalledWith('src/a.ts');
    expect(repo.history.loadCommitFileDiff).not.toHaveBeenCalledWith('src/b.ts');
    for (const name of ['Check out', 'Revert commit', 'Copy to branch…', 'Copy SHA']) {
      expect(within(panel).getByRole('button', { name: new RegExp(name) })).toBeInTheDocument();
    }
  });

  it('File history narrows the list to the commits that changed the file', async () => {
    const repo = setup(1, true);
    const show = vi
      .spyOn(repo.history, 'showFileHistory')
      .mockImplementation(async (file: string) => {
        repo.history.fileHistory = { path: file, oids: new Set(['bbbbbbb2']) };
      });
    await tick();
    const panel = screen.getByRole('complementary', { name: 'Commit details' });
    await fireEvent.click(panel.querySelector<HTMLElement>('[data-file-row="src/a.ts"]')!);
    await fireEvent.click(within(panel).getByRole('button', { name: /^File history/ }));
    expect(show).toHaveBeenCalledWith('src/a.ts');
    expect(await screen.findByText('a.ts', { selector: 'b' })).toBeInTheDocument();
    expect(screen.queryByText('Commit aaaaaaa1', { selector: '.summary, .msg, span' })).toBeNull();
    await fireEvent.click(screen.getByRole('button', { name: 'Show all commits again' }));
    expect(repo.history.fileHistory).toBeNull();
  });

  it("⇧⏎ opens the focused file's full diff, even one not opened yet", async () => {
    setup(1, true);
    await tick();
    const panel = screen.getByRole('complementary', { name: 'Commit details' });
    const row = within(panel)
      .getAllByRole('button', { expanded: false })
      .find((b) => b.textContent?.includes('b.ts'))!;
    row.focus();
    await fireEvent.keyDown(row, { key: 'Enter', shiftKey: true });
    await tick();
    await tick();
    expect(await screen.findByRole('dialog', { name: 'Diff for src/b.ts' })).toBeInTheDocument();
  });

  it('the keyboard moves between the commit’s files: ↑ ↓ on the rows, ] [ opens and follows', async () => {
    setup(1, true);
    await tick();
    const panel = screen.getByRole('complementary', { name: 'Commit details' });
    const a = panel.querySelector<HTMLElement>('[data-file-row="src/a.ts"]')!;
    const b = panel.querySelector<HTMLElement>('[data-file-row="src/b.ts"]')!;
    a.focus();
    await fireEvent.keyDown(a, { key: 'ArrowDown' });
    expect(document.activeElement).toBe(b);
    await fireEvent.keyDown(b, { key: 'ArrowUp' });
    expect(document.activeElement).toBe(a);
    // ] opens the next file (with none open, the first) and focus goes with it.
    await fireEvent.keyDown(a, { key: ']' });
    await tick();
    await tick();
    expect(a).toHaveAttribute('aria-expanded', 'true');
    await fireEvent.keyDown(document.activeElement!, { key: ']' });
    await tick();
    await tick();
    const b2 = panel.querySelector<HTMLElement>('[data-file-row="src/b.ts"]')!;
    expect(b2).toHaveAttribute('aria-expanded', 'true');
    expect(document.activeElement).toBe(b2);
  });

  it('⌥↓ / ⌥↑ jump to the oldest and newest commit', async () => {
    const repo = setup(1);
    const pick = vi.spyOn(repo.history, 'selectCommit').mockResolvedValue();
    await tick();
    const rows = screen.getAllByRole('option');
    rows[0].focus();
    await fireEvent.keyDown(rows[0], { key: 'ArrowDown', altKey: true });
    expect(pick).toHaveBeenLastCalledWith('bbbbbbb2');
    expect(document.activeElement).toBe(rows[1]);
    await fireEvent.keyDown(rows[1], { key: 'ArrowUp', altKey: true });
    expect(pick).toHaveBeenLastCalledWith('aaaaaaa1');
  });

  it('the File history shortcut acts on the open file', async () => {
    const repo = setup(1, true);
    const show = vi.spyOn(repo.history, 'showFileHistory').mockResolvedValue();
    await tick();
    repo.requests.send('history', 'file-history');
    await tick();
    expect(show).toHaveBeenCalledWith('src/a.ts');
  });

  it('Revert commit reverts; Copy to branch… picks a branch to copy onto', async () => {
    const repo = setup(1, true);
    repo.branches = [
      {
        name: 'refs/heads/feature',
        shorthand: 'feature',
        isHead: true,
        isRemote: false,
        upstream: null,
        targetOid: null,
      },
      {
        name: 'refs/heads/release',
        shorthand: 'release',
        isHead: false,
        isRemote: false,
        upstream: null,
        targetOid: null,
      },
    ];
    const revert = vi.spyOn(repo, 'revertCommit').mockResolvedValue('new');
    const copy = vi.spyOn(repo, 'copyToBranch').mockResolvedValue('new');
    await tick();
    const panel = screen.getByRole('complementary', { name: 'Commit details' });
    // Not the latest unpushed commit: no Undo, only Revert.
    expect(within(panel).queryByRole('button', { name: /Undo commit/ })).toBeNull();
    await fireEvent.click(within(panel).getByRole('button', { name: /Revert commit/ }));
    expect(revert).toHaveBeenCalledWith('aaaaaaa1');
    await fireEvent.click(within(panel).getByRole('button', { name: /Copy to branch/ }));
    const picker = screen.getByRole('dialog', { name: 'Copy to branch' });
    await fireEvent.click(within(picker).getByText('release'));
    expect(copy).toHaveBeenCalledWith('aaaaaaa1', 'release');

    // By keyboard: ↓ moves, Enter picks the one highlighted (not the first).
    copy.mockClear();
    await fireEvent.click(within(panel).getByRole('button', { name: /Copy to branch/ }));
    const input = screen.getByRole('textbox', { name: 'Find a branch' });
    await fireEvent.keyDown(input, { key: 'ArrowDown' });
    expect(screen.getByRole('option', { name: /release/ })).toHaveAttribute(
      'aria-selected',
      'true',
    );
    await fireEvent.keyDown(input, { key: 'Enter' });
    expect(copy).toHaveBeenCalledWith('aaaaaaa1', 'release');

    // Clicking away closes it.
    await fireEvent.click(within(panel).getByRole('button', { name: /Copy to branch/ }));
    await fireEvent.blur(screen.getByRole('textbox', { name: 'Find a branch' }));
    await vi.waitFor(() =>
      expect(screen.queryByRole('dialog', { name: 'Copy to branch' })).toBeNull(),
    );
  });

  it('the latest commit, not pushed yet, can be undone outright', async () => {
    const repo = setup(1, true);
    repo.status = {
      branch: 'main',
      upstream: null,
      ahead: 1,
      behind: 0,
      detached: false,
      staged: [],
      unstaged: [],
    } as RepoStatus;
    repo.unpushed = [
      { oid: 'aaaaaaa1', shortOid: 'aaaaaaa', summary: 'Latest', timestamp: 0 } as never,
    ];
    const undo = vi
      .spyOn(repo, 'undoLastCommit')
      .mockResolvedValue({ oid: 'aaaaaaa1', message: 'Latest' });
    await tick();
    const panel = screen.getByRole('complementary', { name: 'Commit details' });
    await fireEvent.click(within(panel).getByRole('button', { name: /Undo commit/ }));
    expect(undo).toHaveBeenCalled();
    expect(within(panel).getByRole('button', { name: /Revert commit/ })).toBeInTheDocument();
  });
});

function setupRepoOnly() {
  const repo = new RepoStore('/repo');
  repo.history.graph = { commits: [commit('aaaaaaa1')], edges: [], columns: 1 } as CommitGraph;
  return repo;
}
