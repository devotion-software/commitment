import type { TabsStore } from '$lib/stores/tabs.svelte';
import type { RepoStore } from '$lib/stores/repo.svelte';
import type { PaletteItem } from './search';

/** Context needed to build the palette's actionable items. */
export interface PaletteContext {
  tabs: TabsStore;
  repo: RepoStore | null;
  onOpenRepo: () => void;
  onToggleTheme: () => void;
  /** Show/hide a layout panel: the projects rail, the side panel, the file
   *  list, or the side panel's pull requests tab (`pr`). */
  onTogglePanel?: (_key: 'rail' | 'sidebar' | 'changes' | 'pr') => void;
  onOpenSettings?: () => void;
  onManageAccounts?: () => void;
  onEditKeybindings?: () => void;
  /** Open the keyboard help overlay (also `?`). */
  onShowKeyHelp?: () => void;
  /** Resolve a command id to its raw chord (e.g. `Mod+k`), for the palette. */
  chordFor?: (_commandId: string) => string;
}

/**
 * Build the full set of palette items from the current app context: global
 * actions, the active repo's branches (checkout), and open repositories
 * (switch). Pure — returns items with `run` closures; the caller closes the
 * palette after invoking one.
 */
export function buildItems(ctx: PaletteContext): PaletteItem[] {
  const {
    tabs,
    repo,
    onOpenRepo,
    onToggleTheme,
    onOpenSettings,
    onManageAccounts,
    onEditKeybindings,
  } = ctx;
  const chord = ctx.chordFor ?? (() => '');
  const items: PaletteItem[] = [];

  items.push({
    id: 'action:open-repo',
    title: 'Open Repository…',
    group: 'Actions',
    shortcut: chord('open-repo'),
    keywords: ['open', 'add', 'clone'],
    run: onOpenRepo,
  });
  if (onOpenSettings) {
    items.push({
      id: 'action:open-settings',
      title: 'Open Settings',
      group: 'Actions',
      shortcut: chord('open-settings'),
      keywords: ['settings', 'preferences', 'config', 'options', 'theme'],
      run: onOpenSettings,
    });
  }
  items.push({
    id: 'action:cycle-theme',
    title: 'Cycle Theme',
    group: 'Actions',
    shortcut: chord('cycle-theme'),
    keywords: ['theme', 'dark', 'light', 'appearance'],
    run: onToggleTheme,
  });
  if (onManageAccounts) {
    items.push({
      id: 'action:accounts',
      title: 'Manage Accounts & SSH Keys',
      group: 'Actions',
      shortcut: chord('manage-accounts'),
      keywords: ['account', 'login', 'sign in', 'token', 'ssh', 'credentials'],
      run: onManageAccounts,
    });
  }
  if (ctx.onShowKeyHelp) {
    items.push({
      id: 'action:key-help',
      title: 'Keyboard Help',
      subtitle: 'Every key, and which work in the current panel',
      group: 'Actions',
      shortcut: '?',
      keywords: ['keyboard', 'keys', 'shortcuts', 'help', 'cheat sheet'],
      run: ctx.onShowKeyHelp,
    });
  }
  if (onEditKeybindings) {
    items.push({
      id: 'action:keybindings',
      title: 'Keyboard Shortcuts',
      group: 'Actions',
      keywords: ['keybinding', 'shortcut', 'keymap', 'hotkey', 'remap'],
      run: onEditKeybindings,
    });
  }

  if (repo) {
    items.push({
      id: 'action:show-changes',
      title: 'Show Changes',
      group: 'Actions',
      shortcut: chord('show-changes'),
      keywords: ['status', 'staging', 'diff'],
      run: () => repo.setView('changes'),
    });
    items.push({
      id: 'action:show-history',
      title: 'Show History',
      group: 'Actions',
      shortcut: chord('show-history'),
      keywords: ['graph', 'log', 'commits'],
      run: () => repo.setView('history'),
    });
    if (ctx.onTogglePanel) {
      const toggle = ctx.onTogglePanel;
      items.push({
        id: 'action:toggle-projects',
        title: 'Cycle Projects Panel',
        subtitle: 'Expanded → compact → hidden',
        group: 'Actions',
        shortcut: chord('toggle-projects'),
        keywords: ['projects', 'rail', 'repositories', 'hide', 'show', 'panel', 'left'],
        run: () => toggle('rail'),
      });
      items.push({
        id: 'action:toggle-sidebar',
        title: 'Toggle Side Panel',
        group: 'Actions',
        shortcut: chord('toggle-sidebar'),
        keywords: ['branches', 'pull requests', 'sidebar', 'hide', 'show', 'panel'],
        run: () => toggle('sidebar'),
      });
      items.push({
        id: 'action:toggle-file-list',
        title: 'Toggle File List',
        group: 'Actions',
        shortcut: chord('toggle-file-list'),
        keywords: ['files', 'changes', 'hide', 'show', 'panel'],
        run: () => toggle('changes'),
      });
      if (repo.hasForge) {
        items.push({
          id: 'action:toggle-pr-panel',
          title: 'Show / Hide Pull Requests',
          group: 'Actions',
          shortcut: chord('toggle-pr-panel'),
          keywords: ['pr', 'pull request', 'merge request', 'hide', 'show', 'panel'],
          run: () => toggle('pr'),
        });
      }
    }
    items.push({
      id: 'action:toggle-diff-layout',
      title: repo.diffView === 'unified' ? 'Use Split Diff' : 'Use Unified Diff',
      group: 'Actions',
      shortcut: chord('toggle-diff-layout'),
      keywords: ['diff', 'side by side', 'split', 'unified', 'layout'],
      run: () => {
        repo.diffView = repo.diffView === 'unified' ? 'split' : 'unified';
      },
    });
    items.push({
      id: 'action:switch-branch',
      title: 'Switch Branch…',
      group: 'Actions',
      shortcut: chord('switch-branch'),
      keywords: ['branch', 'checkout', 'create', 'new branch'],
      run: () => {
        repo.branchPickerOpen = true;
      },
    });
    items.push({
      id: 'action:refresh',
      title: 'Refresh',
      group: 'Actions',
      shortcut: chord('refresh'),
      keywords: ['reload'],
      run: () => repo.refresh(),
    });
    items.push({
      id: 'action:stage-all',
      title: 'Stage All / Unstage All',
      group: 'Actions',
      shortcut: chord('stage-all'),
      keywords: ['stage', 'unstage', 'add', 'reset', 'all'],
      run: () => {
        repo.setView('changes');
        repo.toggleStageAll();
      },
    });
    items.push({
      id: 'action:fetch',
      title: 'Fetch',
      group: 'Actions',
      run: () => repo.fetch(),
    });
    items.push({
      id: 'action:pull',
      title: 'Pull',
      group: 'Actions',
      run: () => {
        repo.pull();
      },
    });
    items.push({
      id: 'action:push',
      title: 'Push',
      group: 'Actions',
      run: () => repo.push(),
    });
    items.push({
      id: 'action:stash',
      title: 'Stash All Changes',
      group: 'Actions',
      keywords: ['stash', 'wip', 'shelve'],
      run: () => repo.stashSave(null, true),
    });
    if (repo.stashes.length > 0) {
      items.push({
        id: 'action:stash-pop',
        title: 'Pop Latest Stash',
        group: 'Actions',
        keywords: ['stash', 'unstash', 'restore'],
        run: () => repo.stashPop(0),
      });
    }
    items.push({
      id: 'action:add-remote',
      title: 'Add Remote',
      group: 'Actions',
      keywords: ['remote', 'origin', 'link', 'github', 'gitlab', 'publish', 'url'],
      run: () => {
        repo.addRemoteOpen = true;
      },
    });
    items.push({
      id: 'action:settings',
      title: 'Repository Settings',
      group: 'Actions',
      keywords: ['signing', 'gpg', 'ssh', 'lfs', 'config'],
      run: () => {
        repo.settingsOpen = true;
      },
    });
    items.push({
      id: 'action:bisect',
      title: 'Start Bisect',
      group: 'Actions',
      keywords: ['bisect', 'debug', 'regression'],
      run: () => {
        repo.bisectDialogOpen = true;
      },
    });

    for (const branch of repo.branches) {
      if (branch.isRemote) continue;
      items.push({
        id: `branch:${branch.name}`,
        title: `Checkout ${branch.shorthand}`,
        subtitle: branch.isHead ? 'current branch' : undefined,
        group: 'Branches',
        keywords: [branch.shorthand, 'checkout', 'switch'],
        run: () => repo.checkout(branch.shorthand),
      });
    }

    // Changed files — selecting one jumps to its diff in the changes view.
    const changed = new Map<string, boolean>(); // path → staged
    for (const e of repo.status?.staged ?? []) changed.set(e.path, true);
    for (const e of repo.status?.unstaged ?? [])
      if (!changed.has(e.path)) changed.set(e.path, false);
    for (const [file, staged] of changed) {
      items.push({
        id: `file:${file}`,
        title: file,
        group: 'Files',
        keywords: ['file', 'diff'],
        run: () => {
          repo.setView('changes');
          repo.select(file, staged);
        },
      });
    }
  }

  for (const tab of tabs.tabs) {
    if (tab.id === tabs.activeId) continue;
    items.push({
      id: `repo:${tab.id}`,
      title: `Switch to ${tab.name}`,
      subtitle: tab.path,
      group: 'Repositories',
      keywords: [tab.name],
      run: () => tabs.select(tab.id),
    });
  }

  return items;
}
