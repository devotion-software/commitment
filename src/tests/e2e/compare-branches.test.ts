/**
 * The Compare view: the files that differ between two branches (each with
 * its diff), the commits each has that the other doesn't, swapping the two
 * and switching between "since they split" and "tip to tip".
 */
import { tick } from 'svelte';
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, within } from '@testing-library/svelte';
import type { BranchComparison, BranchInfo, FileDiff } from '$lib/types';

vi.mock('$lib/commands/git', async (importOriginal) => ({
  ...(await importOriginal<typeof import('$lib/commands/git')>()),
  compareBranches: vi.fn(),
  compareFileDiff: vi.fn(),
}));

import * as git from '$lib/commands/git';
import BranchCompareDialog from '$lib/components/BranchCompareDialog.svelte';
import { RepoStore } from '$lib/stores/repo.svelte';

const mocked = vi.mocked(git);
const commit = (n: string) => ({
  oid: n.repeat(40).slice(0, 40),
  shortOid: n.repeat(7).slice(0, 7),
  summary: `Commit ${n}`,
  body: '',
  author: 'Ada',
  authorEmail: 'a@x',
  timestamp: Math.floor(Date.now() / 1000) - 60,
  parents: [],
});
const result = (over: Partial<BranchComparison> = {}): BranchComparison => ({
  base: 'main',
  compare: 'feature',
  ahead: 2,
  behind: 1,
  aheadCommits: [commit('a'), commit('b')],
  behindCommits: [commit('c')],
  mergeBase: 'f'.repeat(40),
  sinceSplit: true,
  files: [
    {
      path: 'src/app.ts',
      oldPath: null,
      status: 'modified',
      binary: false,
      additions: 3,
      deletions: 1,
    },
    { path: 'README.md', oldPath: null, status: 'new', binary: false, additions: 5, deletions: 0 },
  ],
  ...over,
});
const fileDiff = (path: string): FileDiff => ({
  path,
  oldPath: null,
  status: 'modified',
  binary: false,
  hunks: [
    {
      header: '@@ -1 +1 @@',
      oldStart: 1,
      oldLines: 1,
      newStart: 1,
      newLines: 1,
      lines: [
        { kind: 'deletion', oldLineno: 1, newLineno: null, content: 'old line\n', staged: false },
        {
          kind: 'addition',
          oldLineno: null,
          newLineno: 1,
          content: `new in ${path}\n`,
          staged: false,
        },
      ],
    },
  ],
  oldOid: null,
  newOid: null,
});
const branch = (name: string, isRemote = false) =>
  ({
    name,
    shorthand: name,
    isHead: false,
    isRemote,
    upstream: null,
    targetOid: null,
  }) as BranchInfo;

async function setup() {
  mocked.compareBranches.mockImplementation(async (_p, base, compare, sinceSplit = true) =>
    result({ base, compare, sinceSplit }),
  );
  mocked.compareFileDiff.mockImplementation(async (_p, _b, _c, _s, file) => fileDiff(file));
  const repo = new RepoStore('/repo');
  repo.branches = [branch('main'), branch('feature'), branch('origin/main', true)];
  render(BranchCompareDialog, { props: { repo } });
  await repo.compare.openComparison('main', 'feature');
  await tick();
  return repo;
}

describe('Compare branches', () => {
  beforeEach(() => vi.clearAllMocks());

  it('lists the files that differ and shows the first one’s diff', async () => {
    await setup();
    const dialog = screen.getByRole('dialog', { name: 'Compare branches' });
    expect(dialog).toHaveTextContent("feature has 2 commits main doesn't, and is 1 behind it");
    expect(dialog).toHaveTextContent('2 files differ');
    const files = within(dialog).getAllByRole('option');
    expect(files.map((f) => f.textContent)).toEqual([
      expect.stringContaining('app.ts'),
      expect.stringContaining('README.md'),
    ]);
    expect(files[0]).toHaveAttribute('aria-selected', 'true');
    await vi.waitFor(() => expect(dialog).toHaveTextContent('new in src/app.ts'));
    expect(mocked.compareFileDiff).toHaveBeenCalledWith(
      '/repo',
      'main',
      'feature',
      true,
      'src/app.ts',
    );
  });

  it('↓ moves to the next file and loads its diff', async () => {
    await setup();
    const files = screen.getAllByRole('option');
    await fireEvent.keyDown(files[0], { key: 'ArrowDown' });
    await vi.waitFor(() =>
      expect(screen.getByRole('dialog')).toHaveTextContent('new in README.md'),
    );
    expect(screen.getAllByRole('option')[1]).toHaveAttribute('aria-selected', 'true');
  });

  it('lists the commits on each side', async () => {
    await setup();
    await fireEvent.click(screen.getByRole('tab', { name: /Commits/ }));
    const dialog = screen.getByRole('dialog');
    expect(dialog).toHaveTextContent('On feature, not on main');
    expect(dialog).toHaveTextContent('Commit a');
    expect(dialog).toHaveTextContent('On main, not on feature');
    expect(dialog).toHaveTextContent('Commit c');
  });

  it('swaps the branches, and switches to tip to tip', async () => {
    const repo = await setup();
    await fireEvent.click(screen.getByRole('button', { name: '⇄' }));
    expect(mocked.compareBranches).toHaveBeenLastCalledWith('/repo', 'feature', 'main', true);
    await tick();
    await fireEvent.click(screen.getByRole('tab', { name: 'Tip to tip' }));
    expect(mocked.compareBranches).toHaveBeenLastCalledWith('/repo', 'feature', 'main', false);
    expect(repo.compare.comparing).toEqual({ base: 'feature', compare: 'main', sinceSplit: false });
  });

  it('says so when nothing differs, and closes', async () => {
    const repo = await setup();
    mocked.compareBranches.mockResolvedValueOnce(
      result({ ahead: 0, behind: 0, files: [], aheadCommits: [], behindCommits: [] }),
    );
    await repo.compare.openComparison('main', 'main');
    await tick();
    expect(screen.getByRole('dialog')).toHaveTextContent('are on the same commit');
    expect(screen.getByRole('dialog')).toHaveTextContent('No files differ');
    await fireEvent.click(screen.getByRole('button', { name: /Close/ }));
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('shows the error when they can’t be compared', async () => {
    const repo = await setup();
    mocked.compareBranches.mockRejectedValueOnce('revspec nope not found');
    await repo.compare.openComparison('main', 'nope');
    await tick();
    expect(screen.getByRole('dialog')).toHaveTextContent("Couldn't compare them");
  });
});
