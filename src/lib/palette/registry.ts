import type { TabsStore } from '$lib/stores/tabs.svelte';
import type { RepoStore } from '$lib/stores/repo.svelte';
import type { PaletteItem } from './search';

/** Context needed to build the palette's actionable items. */
export interface PaletteContext {
  tabs: TabsStore;
  repo: RepoStore | null;
  onOpenRepo: () => void;
  onToggleTheme: () => void;
  onManageAccounts?: () => void;
}

/**
 * Build the full set of palette items from the current app context: global
 * actions, the active repo's branches (checkout), and open repositories
 * (switch). Pure — returns items with `run` closures; the caller closes the
 * palette after invoking one.
 */
export function buildItems(ctx: PaletteContext): PaletteItem[] {
  const { tabs, repo, onOpenRepo, onToggleTheme, onManageAccounts } = ctx;
  const items: PaletteItem[] = [];

  items.push({
    id: 'action:open-repo',
    title: 'Open Repository…',
    group: 'Actions',
    keywords: ['open', 'add', 'clone'],
    run: onOpenRepo,
  });
  items.push({
    id: 'action:cycle-theme',
    title: 'Cycle Theme',
    group: 'Actions',
    keywords: ['theme', 'dark', 'light', 'appearance'],
    run: onToggleTheme,
  });
  if (onManageAccounts) {
    items.push({
      id: 'action:accounts',
      title: 'Manage Accounts & SSH Keys',
      group: 'Actions',
      keywords: ['account', 'login', 'sign in', 'token', 'ssh', 'credentials'],
      run: onManageAccounts,
    });
  }

  if (repo) {
    items.push({
      id: 'action:show-changes',
      title: 'Show Changes',
      group: 'Actions',
      keywords: ['status', 'staging', 'diff'],
      run: () => repo.setView('changes'),
    });
    items.push({
      id: 'action:show-history',
      title: 'Show History',
      group: 'Actions',
      keywords: ['graph', 'log', 'commits'],
      run: () => repo.setView('history'),
    });
    items.push({
      id: 'action:refresh',
      title: 'Refresh',
      group: 'Actions',
      keywords: ['reload'],
      run: () => repo.refresh(),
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
