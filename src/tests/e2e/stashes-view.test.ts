/**
 * The Stashes view (SPEC §6): rows that say whether a stash restores cleanly,
 * chips, and a details panel with the fit sentence and plain-word actions.
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, within } from '@testing-library/svelte';
import type { RepoStatus, StashInfo } from '$lib/types';

vi.mock('$lib/commands/advanced', async (orig) => ({
  ...(await orig<typeof import('$lib/commands/advanced')>()),
  stashFileDiff: vi.fn().mockResolvedValue(null),
}));

import StashesView from '$lib/components/StashesView.svelte';
import { RepoStore } from '$lib/stores/repo.svelte';
import { __resetPanelsStore } from '$lib/stores/panels.svelte';

const NOW = Math.floor(Date.now() / 1000);

function stash(over: Partial<StashInfo> & { oid: string; index: number }): StashInfo {
  return {
    summary: 'Try the new header',
    branch: 'feature/checkout',
    timestamp: NOW - 3600,
    baseOid: 'abcdef1234567',
    baseSummary: 'Add address step',
    branchCommitsSince: 0,
    hasStaged: false,
    hasUnstaged: true,
    newFiles: 0,
    files: [
      { path: 'src/Header.tsx', status: 'modified', additions: 4, deletions: 1, conflicts: false },
    ],
    conflicts: [],
    ...over,
  };
}

function setup() {
  const repo = new RepoStore('/repo');
  repo.status = {
    branch: 'feature/checkout',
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
  repo.stashInfo = [
    stash({ oid: 'aaa', index: 0, newFiles: 1, hasStaged: true }),
    stash({
      oid: 'bbb',
      index: 1,
      summary: 'Apple Pay spike',
      branch: 'spike/apple-pay',
      timestamp: NOW - 86_400 * 40,
      branchCommitsSince: 3,
      files: [
        {
          path: 'src/ProductPage.tsx',
          status: 'modified',
          additions: 9,
          deletions: 2,
          conflicts: true,
        },
      ],
      conflicts: ['src/ProductPage.tsx'],
    }),
  ];
  render(StashesView, { props: { repo } });
  return repo;
}

const rows = () => within(screen.getByRole('listbox', { name: 'Stashes' })).getAllByRole('option');

describe('StashesView', () => {
  beforeEach(() => {
    localStorage.clear();
    __resetPanelsStore();
  });

  it("gives the palette the selected stash's actions, the same as its context menu", async () => {
    const repo = setup();
    await fireEvent.click(rows()[0]);
    expect(repo.selectedActions?.kind).toBe('Stash');
    expect(repo.selectedActions?.name).toBe('Try the new header');
    const labels = repo.selectedActions!.actions.map((a) => a.label);
    await fireEvent.contextMenu(rows()[0]);
    const menu = screen.getAllByRole('menuitem').map((m) => m.textContent?.trim());
    for (const l of labels) expect(menu.some((m) => m?.startsWith(l))).toBe(true);
  });

  it('rows say where a stash was made and whether it restores cleanly', () => {
    setup();
    const [first, second] = rows();
    expect(first).toHaveTextContent('Try the new header');
    expect(first).toHaveTextContent('Restores cleanly');
    expect(first).toHaveTextContent('Includes a new file');
    expect(second).toHaveTextContent('spike/apple-pay');
    expect(second).toHaveTextContent('May conflict in 1 file');
    expect(second).toHaveTextContent('Older than 30 days');
  });

  it('chips filter to this branch and to old stashes', async () => {
    setup();
    expect(screen.getByRole('radio', { name: 'All · 2' })).toBeInTheDocument();
    await fireEvent.click(screen.getByRole('radio', { name: 'This branch · 1' }));
    expect(rows()).toHaveLength(1);
    await fireEvent.click(screen.getByRole('radio', { name: 'Older than 30 days · 1' }));
    expect(rows()[0]).toHaveTextContent('Apple Pay spike');
  });

  it('details: the fit sentence, facts, and restore actions', async () => {
    const repo = setup();
    const apply = vi.spyOn(repo, 'stashApply').mockResolvedValue();
    const pop = vi.spyOn(repo, 'stashPop').mockResolvedValue();
    const panel = screen.getByRole('complementary', { name: 'Stash details' });
    expect(panel).toHaveTextContent('✓ Restores cleanly onto your current branch.');
    expect(panel).toHaveTextContent('Staged + unstaged edits, 1 new file');
    await fireEvent.click(within(panel).getByRole('button', { name: /Restore, keep stash/ }));
    expect(apply).toHaveBeenCalledWith('aaa');
    await fireEvent.click(within(panel).getByRole('button', { name: /Restore and delete stash/ }));
    expect(pop).toHaveBeenCalledWith('aaa');
  });

  it('a conflicting stash from another branch offers Switch to <branch> and restore', async () => {
    const repo = setup();
    const sw = vi.spyOn(repo, 'stashSwitchAndRestore').mockResolvedValue();
    await fireEvent.click(rows()[1]);
    const panel = screen.getByRole('complementary', { name: 'Stash details' });
    expect(panel).toHaveTextContent(
      'Made on another branch. Restoring it here would conflict in ProductPage.tsx. Switch to spike/apple-pay first',
    );
    expect(panel).toHaveTextContent('Branch has 3 new commits');
    expect(within(panel).getByText('conflicts')).toBeInTheDocument();
    await fireEvent.click(
      within(panel).getByRole('button', { name: /Switch to spike\/apple-pay and restore/ }),
    );
    expect(sw).toHaveBeenCalledWith('bbb', 'spike/apple-pay');
  });

  it('a stash from a branch only a remote still has can still switch to it and restore', async () => {
    const repo = setup();
    repo.stashInfo = [
      stash({
        oid: 'ccc',
        index: 0,
        summary: 'Changes saved by GitHub Desktop',
        branch: 'feature/12195-list-rule',
        branchCommitsSince: null,
        remoteBranch: 'origin/feature/12195-list-rule',
      }),
    ];
    const sw = vi.spyOn(repo, 'stashSwitchAndRestore').mockResolvedValue();
    await fireEvent.click(rows()[0]);
    const panel = screen.getByRole('complementary', { name: 'Stash details' });
    expect(panel).toHaveTextContent('Only on origin/feature/12195-list-rule now');
    await fireEvent.click(
      within(panel).getByRole('button', { name: /Switch to feature\/12195-list-rule and restore/ }),
    );
    expect(sw).toHaveBeenCalledWith('ccc', 'feature/12195-list-rule');
  });

  it('a stash made on another branch puts Switch to <branch> and restore first, on Enter', async () => {
    const repo = setup();
    repo.status = { ...repo.status!, branch: 'main' };
    const sw = vi.spyOn(repo, 'stashSwitchAndRestore').mockResolvedValue();
    await fireEvent.click(rows()[0]);
    const panel = screen.getByRole('complementary', { name: 'Stash details' });
    const actions = within(panel)
      .getAllByRole('button')
      .map((b) => b.textContent ?? '');
    const first = actions.findIndex((t) => /Switch to feature\/checkout and restore/.test(t));
    expect(first).toBeGreaterThanOrEqual(0);
    expect(first).toBeLessThan(actions.findIndex((t) => /Restore here, keep stash/.test(t)));
    await fireEvent.keyDown(screen.getByRole('listbox', { name: 'Stashes' }), { key: 'Enter' });
    expect(sw).toHaveBeenCalledWith('aaa', 'feature/checkout');
  });

  it('a stash whose branch was deleted offers to make it again and restore there', async () => {
    const repo = setup();
    repo.stashInfo = [
      stash({ oid: 'ddd', index: 0, branch: 'feature/gone', branchCommitsSince: null }),
    ];
    const make = vi.spyOn(repo, 'stashToBranch').mockResolvedValue();
    await fireEvent.click(rows()[0]);
    const panel = screen.getByRole('complementary', { name: 'Stash details' });
    await fireEvent.click(
      within(panel).getByRole('button', { name: /Make feature\/gone again and restore/ }),
    );
    expect(make).toHaveBeenCalledWith('ddd', 'feature/gone');
  });

  it('a stash that would conflict here only offers the clean ways back', async () => {
    const repo = setup();
    const sw = vi.spyOn(repo, 'stashSwitchAndRestore').mockResolvedValue();
    await fireEvent.click(rows()[1]);
    const panel = screen.getByRole('complementary', { name: 'Stash details' });
    expect(
      within(panel).queryByRole('button', { name: /Restore( here)? and delete stash/ }),
    ).toBeNull();
    expect(within(panel).queryByRole('button', { name: /Restore( here)?, keep stash/ })).toBeNull();
    expect(
      within(panel).getByRole('button', { name: /Make a new branch from it/ }),
    ).toBeInTheDocument();
    // ⏎ switches and restores.
    await fireEvent.keyDown(screen.getByRole('listbox', { name: 'Stashes' }), { key: 'Enter' });
    expect(sw).toHaveBeenCalledWith('bbb', 'spike/apple-pay');
  });

  it('the details panel has a handle to resize it, and keeps its width', async () => {
    setup();
    const panel = screen.getByRole('complementary', { name: 'Stash details' });
    expect(panel.style.width).toBe('400px');
    const handle = within(panel).getByRole('separator', { name: 'Resize stash details' });
    // ← widens a left-edge panel.
    await fireEvent.keyDown(handle, { key: 'ArrowLeft' });
    expect(parseInt(panel.style.width)).toBeGreaterThan(400);
  });

  it('⌘⌥N starts a new branch from the selected stash', async () => {
    const repo = setup();
    const panel = screen.getByRole('complementary', { name: 'Stash details' });
    expect(
      within(panel).getByRole('button', { name: /Make a new branch from it/ }),
    ).toHaveTextContent('⌘⌥N');
    repo.requests.send('stash-branch', true);
    expect(await screen.findByRole('textbox', { name: 'New branch name' })).toBeInTheDocument();
  });

  it('rows show the stash number, and F2 renames', async () => {
    setup();
    expect(rows()[0]).toHaveTextContent('0');
    expect(rows()[1].querySelector('.index')?.textContent).toBe('1');
    await fireEvent.keyDown(screen.getByRole('listbox', { name: 'Stashes' }), { key: 'F2' });
    expect(await screen.findByRole('textbox', { name: 'Stash message' })).toBeInTheDocument();
  });

  it('⌘⌫ asks before deleting', async () => {
    const repo = setup();
    const drop = vi.spyOn(repo, 'stashDrop').mockResolvedValue();
    await fireEvent.keyDown(screen.getByRole('listbox', { name: 'Stashes' }), {
      key: 'Backspace',
      metaKey: true,
    });
    expect(drop).not.toHaveBeenCalled();
    await fireEvent.click(screen.getByRole('button', { name: 'Delete' }));
    expect(drop).toHaveBeenCalledWith('aaa');
  });

  it('right-clicking a stash opens a menu with the panel’s actions', async () => {
    const repo = setup();
    const apply = vi.spyOn(repo, 'stashApply').mockResolvedValue();
    const drop = vi.spyOn(repo, 'stashDrop').mockResolvedValue();
    await fireEvent.contextMenu(rows()[0]);
    expect(rows()[0]).toHaveAttribute('aria-selected', 'true');
    await fireEvent.click(screen.getByRole('menuitem', { name: /Restore, keep stash/ }));
    expect(apply).toHaveBeenCalledWith('aaa');

    await fireEvent.contextMenu(rows()[0]);
    await fireEvent.click(screen.getByRole('menuitem', { name: /Rename…/ }));
    expect(
      await screen.findByRole('textbox', { name: /rename|stash message/i }),
    ).toBeInTheDocument();

    await fireEvent.contextMenu(rows()[0]);
    await fireEvent.click(screen.getByRole('menuitem', { name: /Delete stash…/ }));
    await fireEvent.click(screen.getByRole('button', { name: 'Delete' }));
    expect(drop).toHaveBeenCalledWith('aaa');
  });
});
