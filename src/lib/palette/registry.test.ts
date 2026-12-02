import { describe, it, expect, vi, beforeEach } from 'vitest';
import { buildItems } from './registry';
import { TabsStore } from '$lib/stores/tabs.svelte';
import type { RepoStore } from '$lib/stores/repo.svelte';
import type { BranchInfo } from '$lib/types';

function branch(name: string, isHead = false, isRemote = false): BranchInfo {
  return { name, shorthand: name, isHead, isRemote, upstream: null, targetOid: 'x' };
}

/** Minimal RepoStore stand-in for building palette items. */
function fakeRepo(branches: BranchInfo[], status: unknown = null): RepoStore {
  return {
    branches,
    stashes: [],
    status,
    setView: vi.fn(),
    refresh: vi.fn(),
    fetch: vi.fn(),
    pull: vi.fn(),
    push: vi.fn(),
    checkout: vi.fn(),
    select: vi.fn(),
    stashSave: vi.fn(),
    stashPop: vi.fn(),
  } as unknown as RepoStore;
}

describe('buildItems', () => {
  let tabs: TabsStore;
  const onOpenRepo = vi.fn();
  const onToggleTheme = vi.fn();

  beforeEach(() => {
    vi.clearAllMocks();
    tabs = new TabsStore();
  });

  it('always includes global actions', () => {
    const items = buildItems({ tabs, repo: null, onOpenRepo, onToggleTheme });
    const ids = items.map((i) => i.id);
    expect(ids).toContain('action:open-repo');
    expect(ids).toContain('action:cycle-theme');
  });

  it('omits repo-specific items when no repo is active', () => {
    const items = buildItems({ tabs, repo: null, onOpenRepo, onToggleTheme });
    expect(items.every((i) => i.group !== 'Branches')).toBe(true);
    expect(items.find((i) => i.id === 'action:pull')).toBeUndefined();
  });

  it('adds sync actions and local branches for the active repo', () => {
    const repo = fakeRepo([
      branch('main', true),
      branch('dev'),
      branch('origin/main', false, true),
    ]);
    const items = buildItems({ tabs, repo, onOpenRepo, onToggleTheme });
    const ids = items.map((i) => i.id);
    expect(ids).toContain('action:fetch');
    expect(ids).toContain('action:pull');
    expect(ids).toContain('action:push');
    // Local branches become checkout items; remote branches are excluded.
    expect(ids).toContain('branch:main');
    expect(ids).toContain('branch:dev');
    expect(ids).not.toContain('branch:origin/main');
  });

  it('includes changed files as a Files group that jumps to the diff', () => {
    const status = {
      staged: [
        { path: 'staged.ts', origPath: null, status: 'modified', staged: true, unstaged: false },
      ],
      unstaged: [
        { path: 'work.ts', origPath: null, status: 'modified', staged: false, unstaged: true },
      ],
    };
    const repo = fakeRepo([branch('main', true)], status);
    const items = buildItems({ tabs, repo, onOpenRepo, onToggleTheme });
    const files = items.filter((i) => i.group === 'Files');
    expect(files.map((f) => f.title).sort()).toEqual(['staged.ts', 'work.ts']);

    // Running a file item switches to changes view and selects it.
    files.find((f) => f.title === 'work.ts')!.run();
    expect(repo.setView).toHaveBeenCalledWith('changes');
    expect(repo.select).toHaveBeenCalledWith('work.ts', false);
  });

  it('checkout item invokes repo.checkout with the shorthand', () => {
    const repo = fakeRepo([branch('dev')]);
    const items = buildItems({ tabs, repo, onOpenRepo, onToggleTheme });
    const devItem = items.find((i) => i.id === 'branch:dev')!;
    devItem.run();
    expect(repo.checkout).toHaveBeenCalledWith('dev');
  });

  it('lists saved repositories to open, excluding the open one', () => {
    tabs.open('/repos/beta');
    const onOpenProject = vi.fn();
    const items = buildItems({
      tabs,
      repo: null,
      onOpenRepo,
      onToggleTheme,
      projects: [
        { path: '/repos/alpha', name: 'alpha' },
        { path: '/repos/beta', name: 'beta' },
      ],
      onOpenProject,
    });
    const repoItems = items.filter((i) => i.group === 'Repositories');
    expect(repoItems).toHaveLength(1);
    expect(repoItems[0].title).toBe('Open alpha');
    repoItems[0].run();
    expect(onOpenProject).toHaveBeenCalledWith('/repos/alpha');
  });

  it('offers every view when a repository is open', () => {
    const repo = fakeRepo([]);
    const onShowView = vi.fn();
    const items = buildItems({ tabs, repo, onOpenRepo, onToggleTheme, onShowView });
    const ids = items.map((i) => i.id);
    for (const v of ['changes', 'history', 'branches', 'stashes', 'prs']) {
      expect(ids).toContain(`action:show-${v}`);
    }
    items.find((i) => i.id === 'action:show-stashes')!.run();
    expect(onShowView).toHaveBeenCalledWith('stashes');
  });
});
