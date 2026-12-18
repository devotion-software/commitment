import { describe, it, expect, vi, beforeEach } from 'vitest';
import { buildItems } from './registry';
import { COMMANDS } from '$lib/keybindings/defaults';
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
  let activePath: string | null;
  const onOpenRepo = vi.fn();
  const onToggleTheme = vi.fn();

  beforeEach(() => {
    vi.clearAllMocks();
    activePath = null;
  });

  it("puts the selected object's actions first, leaving out ones it can't do now", () => {
    const run = vi.fn();
    const repo = fakeRepo([]);
    (repo as { selectedActions: unknown }).selectedActions = {
      kind: 'Stash',
      name: 'Try the header',
      actions: [
        { id: 'restore-delete', label: 'Restore and delete stash', shortcut: 'Mod+Enter', run },
        { id: 'delete', label: 'Delete stash…', disabled: true, run },
      ],
    };
    const items = buildItems({ activePath: '/r', repo, onOpenRepo, onToggleTheme });
    expect(items[0]).toMatchObject({
      id: 'selected:Stash:restore-delete',
      title: 'Restore and delete stash',
      subtitle: 'Stash: Try the header',
      group: 'Selected',
    });
    expect(items.find((i) => i.id === 'selected:Stash:delete')).toBeUndefined();
    items[0].run();
    expect(run).toHaveBeenCalled();
  });

  it('always includes global actions', () => {
    const items = buildItems({ activePath, repo: null, onOpenRepo, onToggleTheme });
    const ids = items.map((i) => i.id);
    expect(ids).toContain('action:open-repo');
    expect(ids).toContain('action:cycle-theme');
  });

  it('omits repo-specific items when no repo is active', () => {
    const items = buildItems({ activePath, repo: null, onOpenRepo, onToggleTheme });
    expect(items.every((i) => i.group !== 'Branches')).toBe(true);
    expect(items.find((i) => i.id === 'action:pull')).toBeUndefined();
  });

  it('adds sync actions and local branches for the active repo', () => {
    const repo = fakeRepo([
      branch('main', true),
      branch('dev'),
      branch('origin/main', false, true),
    ]);
    const items = buildItems({ activePath, repo, onOpenRepo, onToggleTheme });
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
    const items = buildItems({ activePath, repo, onOpenRepo, onToggleTheme });
    const files = items.filter((i) => i.group === 'Files');
    expect(files.map((f) => f.title).sort()).toEqual(['staged.ts', 'work.ts']);

    // Running a file item switches to changes view and selects it.
    files.find((f) => f.title === 'work.ts')!.run();
    expect(repo.setView).toHaveBeenCalledWith('changes');
    expect(repo.select).toHaveBeenCalledWith('work.ts', false);
  });

  it('checkout item invokes repo.checkout with the shorthand', () => {
    const repo = fakeRepo([branch('dev')]);
    const items = buildItems({ activePath, repo, onOpenRepo, onToggleTheme });
    const devItem = items.find((i) => i.id === 'branch:dev')!;
    devItem.run();
    expect(repo.checkout).toHaveBeenCalledWith('dev');
  });

  it('lists saved repositories to open, excluding the open one', () => {
    activePath = '/repos/beta';
    const onOpenProject = vi.fn();
    const items = buildItems({
      activePath,
      repo: null,
      onOpenRepo,
      onToggleTheme,
      projects: [
        { path: '/repos/alpha', name: 'alpha' },
        { path: '/repos/beta', name: 'beta' },
      ],
      onOpenProject,
    });
    const repoItems = items.filter((i) => i.group === 'Repos');
    expect(repoItems).toHaveLength(1);
    expect(repoItems[0].title).toBe('Open alpha');
    repoItems[0].run();
    expect(onOpenProject).toHaveBeenCalledWith('/repos/alpha');
  });

  it('offers every view when a repository is open', () => {
    const repo = fakeRepo([]);
    const onShowView = vi.fn();
    const items = buildItems({ activePath, repo, onOpenRepo, onToggleTheme, onShowView });
    const ids = items.map((i) => i.id);
    for (const v of ['changes', 'history', 'branches', 'stashes', 'prs']) {
      expect(ids).toContain(`action:show-${v}`);
    }
    items.find((i) => i.id === 'action:show-stashes')!.run();
    expect(onShowView).toHaveBeenCalledWith('stashes');
  });

  it('adds the optional global actions only when their handlers are given, with chords', () => {
    const bare = buildItems({ activePath, repo: null, onOpenRepo, onToggleTheme }).map((i) => i.id);
    for (const id of [
      'action:open-settings',
      'action:accounts',
      'action:key-help',
      'action:keybindings',
      'action:repositories',
      'action:my-pull-requests',
    ]) {
      expect(bare).not.toContain(id);
    }

    const handlers = {
      onOpenSettings: vi.fn(),
      onManageAccounts: vi.fn(),
      onShowKeyHelp: vi.fn(),
      onEditKeybindings: vi.fn(),
      onRepositories: vi.fn(),
      onMyPullRequests: vi.fn(),
    };
    const items = buildItems({
      activePath,
      repo: null,
      onOpenRepo,
      onToggleTheme,
      ...handlers,
      chordFor: (id) => `Mod+${id}`,
    });
    const byId = (id: string) => items.find((i) => i.id === id)!;
    expect(byId('action:open-repo').shortcut).toBe('Mod+open-repo');
    expect(byId('action:open-settings').shortcut).toBe('Mod+open-settings');
    expect(byId('action:key-help').shortcut).toBe('?');
    expect(byId('action:repositories').shortcut).toBe('Mod+show-repositories');
    expect(byId('action:keybindings').shortcut).toBeUndefined();

    byId('action:open-settings').run();
    byId('action:accounts').run();
    byId('action:key-help').run();
    byId('action:keybindings').run();
    byId('action:repositories').run();
    byId('action:my-pull-requests').run();
    byId('action:cycle-theme').run();
    byId('action:open-repo').run();
    for (const fn of Object.values(handlers)) expect(fn).toHaveBeenCalledTimes(1);
    expect(onToggleTheme).toHaveBeenCalledTimes(1);
    expect(onOpenRepo).toHaveBeenCalledTimes(1);
  });

  it('leaves shortcuts empty without a chord resolver', () => {
    const items = buildItems({ activePath, repo: null, onOpenRepo, onToggleTheme });
    expect(items.find((i) => i.id === 'action:open-repo')!.shortcut).toBe('');
  });

  describe('with a repository open', () => {
    function fullRepo(extra: Record<string, unknown> = {}) {
      return {
        ...fakeRepo([]),
        diffView: 'unified',
        branchPickerOpen: false,
        addRemoteOpen: false,
        settingsOpen: false,
        bisectDialogOpen: false,
        mainBranch: null,
        stageAll: vi.fn(),
        unstageAll: vi.fn(),
        ...extra,
      } as unknown as RepoStore & Record<string, unknown>;
    }
    const run = (items: ReturnType<typeof buildItems>, id: string) =>
      items.find((i) => i.id === id)!.run();

    it('shows a view through repo.setView when no handler is given', () => {
      const repo = fullRepo();
      const items = buildItems({ activePath, repo, onOpenRepo, onToggleTheme });
      run(items, 'action:show-checks');
      expect(repo.setView).toHaveBeenCalledWith('checks');
    });

    it('adds details, sidebar and file-list toggles only with their handlers', () => {
      const repo = fullRepo();
      const plain = buildItems({ activePath, repo, onOpenRepo, onToggleTheme }).map((i) => i.id);
      expect(plain).not.toContain('action:toggle-details');
      expect(plain).not.toContain('action:toggle-sidebar');
      expect(plain).not.toContain('action:toggle-file-list');

      const onToggleDetails = vi.fn();
      const onToggleSidebar = vi.fn();
      const onTogglePanel = vi.fn();
      const items = buildItems({
        activePath,
        repo,
        onOpenRepo,
        onToggleTheme,
        onToggleDetails,
        onToggleSidebar,
        onTogglePanel,
      });
      run(items, 'action:toggle-details');
      run(items, 'action:toggle-sidebar');
      run(items, 'action:toggle-file-list');
      expect(onToggleDetails).toHaveBeenCalled();
      expect(onToggleSidebar).toHaveBeenCalled();
      expect(onTogglePanel).toHaveBeenCalledWith('changes');
    });

    it('flips the diff layout, naming the layout it switches to', () => {
      const repo = fullRepo();
      let item = buildItems({ activePath, repo, onOpenRepo, onToggleTheme }).find(
        (i) => i.id === 'action:toggle-diff-layout',
      )!;
      expect(item.title).toBe('Use Split Diff');
      item.run();
      expect(repo.diffView).toBe('split');
      item = buildItems({ activePath, repo, onOpenRepo, onToggleTheme }).find(
        (i) => i.id === 'action:toggle-diff-layout',
      )!;
      expect(item.title).toBe('Use Unified Diff');
      item.run();
      expect(repo.diffView).toBe('unified');
    });

    it('opens the branch picker, Add Remote, Repository Settings and Bisect', () => {
      const repo = fullRepo();
      const items = buildItems({ activePath, repo, onOpenRepo, onToggleTheme });
      run(items, 'action:switch-branch');
      run(items, 'action:add-remote');
      run(items, 'action:repo-settings');
      run(items, 'action:bisect');
      expect(repo.branchPickerOpen).toBe(true);
      expect(repo.addRemoteOpen).toBe(true);
      expect(repo.settingsOpen).toBe(true);
      expect(repo.bisectDialogOpen).toBe(true);
    });

    it('offers Switch to main only when on another branch', () => {
      const onMain = fullRepo({ mainBranch: 'main', status: { branch: 'main' } });
      expect(
        buildItems({ activePath, repo: onMain, onOpenRepo, onToggleTheme }).map((i) => i.id),
      ).not.toContain('action:switch-to-main');
      expect(
        buildItems({ activePath, repo: fullRepo(), onOpenRepo, onToggleTheme }).map((i) => i.id),
      ).not.toContain('action:switch-to-main');

      const elsewhere = fullRepo({ mainBranch: 'main', status: { branch: 'feature' } });
      const items = buildItems({ activePath, repo: elsewhere, onOpenRepo, onToggleTheme });
      const item = items.find((i) => i.id === 'action:switch-to-main')!;
      expect(item.title).toBe('Switch to main');
      item.run();
      expect(elsewhere.checkout).toHaveBeenCalledWith('main');
    });

    it('runs the sync, refresh and stash actions on the repo', () => {
      const repo = fullRepo();
      const items = buildItems({ activePath, repo, onOpenRepo, onToggleTheme });
      run(items, 'action:refresh');
      run(items, 'action:fetch');
      run(items, 'action:pull');
      run(items, 'action:push');
      run(items, 'action:stash');
      expect(repo.refresh).toHaveBeenCalled();
      expect(repo.fetch).toHaveBeenCalled();
      expect(repo.pull).toHaveBeenCalled();
      expect(repo.push).toHaveBeenCalled();
      expect(repo.stashSave).toHaveBeenCalledWith(null, true);
      // No stashes, no Pop.
      expect(items.map((i) => i.id)).not.toContain('action:stash-pop');
    });

    it('offers Restore and Delete Latest Stash when there is one', () => {
      const repo = fullRepo({ stashes: [{ index: 0 }] });
      const items = buildItems({ activePath, repo, onOpenRepo, onToggleTheme });
      run(items, 'action:stash-pop');
      expect(repo.stashPop).toHaveBeenCalledWith(null);
    });

    it('Stage All / Unstage All switch to Changes and pass every path', () => {
      const repo = fullRepo({
        status: { staged: [{ path: 's.ts' }], unstaged: [{ path: 'a.ts' }, { path: 'b.ts' }] },
      });
      const items = buildItems({ activePath, repo, onOpenRepo, onToggleTheme });
      run(items, 'action:stage-all');
      expect(repo.setView).toHaveBeenCalledWith('changes');
      expect(repo.stageAll).toHaveBeenCalledWith(['a.ts', 'b.ts']);
      run(items, 'action:unstage-all');
      expect(repo.unstageAll).toHaveBeenCalledWith(['s.ts']);
    });

    it('Stage All / Unstage All pass nothing when there is no status', () => {
      const repo = fullRepo();
      const items = buildItems({ activePath, repo, onOpenRepo, onToggleTheme });
      run(items, 'action:stage-all');
      run(items, 'action:unstage-all');
      expect(repo.stageAll).toHaveBeenCalledWith([]);
      expect(repo.unstageAll).toHaveBeenCalledWith([]);
    });

    it('labels the current branch, and lists a file both staged and not once, as staged', () => {
      const repo = fullRepo({
        branches: [branch('main', true), branch('dev')],
        status: {
          staged: [{ path: 'both.ts' }],
          unstaged: [{ path: 'both.ts' }],
        },
      });
      const items = buildItems({ activePath, repo, onOpenRepo, onToggleTheme });
      expect(items.find((i) => i.id === 'branch:main')!.subtitle).toBe('current branch');
      expect(items.find((i) => i.id === 'branch:dev')!.subtitle).toBeUndefined();
      const files = items.filter((i) => i.group === 'Files');
      expect(files).toHaveLength(1);
      files[0].run();
      expect(repo.select).toHaveBeenCalledWith('both.ts', true);
    });
  });

  it('lists no saved repositories without an open handler', () => {
    const items = buildItems({
      activePath,
      repo: null,
      onOpenRepo,
      onToggleTheme,
      projects: [{ path: '/repos/alpha', name: 'alpha' }],
    });
    expect(items.filter((i) => i.group === 'Repos')).toHaveLength(0);
  });

  it('lists every keyboard command, each once, run by its id', () => {
    const repo = fakeRepo([branch('main', true)]);
    const runCommand = vi.fn();
    const items = buildItems({
      activePath,
      repo,
      onOpenRepo,
      onToggleTheme,
      commands: COMMANDS,
      runCommand,
    });
    const ids = items.map((i) => i.id);
    expect(new Set(ids).size).toBe(ids.length);
    for (const id of [
      'merge-branch',
      'rebase-onto',
      'force-push',
      'discard-all',
      'commit',
      'revert-commit',
      'undo-last-commit',
      'copy-to-branch',
      'clean-up-branches',
      'compare-branches',
    ])
      expect(ids).toContain(`action:${id}`);
    const undo = items.find((i) => i.id === 'action:undo-last-commit')!;
    expect(undo.title).toBe('Undo Last Commit');
    expect(undo.subtitle).toMatch(/not pushed/);
    undo.run();
    expect(runCommand).toHaveBeenCalledWith('undo-last-commit');
    // A view's own keys (Unstage the file, Rename…) need that view focused.
    expect(ids).not.toContain('action:unstage-file');
    expect(ids).not.toContain('action:rename-item');
    // Without a repository, only the ones that don't need one.
    const none = buildItems({
      activePath,
      repo: null,
      onOpenRepo,
      onToggleTheme,
      commands: COMMANDS,
      runCommand,
    }).map((i) => i.id);
    expect(none).not.toContain('action:discard-all');
    expect(none).toContain('action:my-pull-requests');
  });
});
