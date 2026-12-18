import type { RepoStore, ViewMode } from '$lib/stores/repo.svelte';
import type { PaletteItem } from './search';
import type { CommandDef } from '$lib/keybindings/keymap';
import { COMMANDS } from '$lib/keybindings/defaults';

/** Context needed to build the palette's actionable items. */
export interface PaletteContext {
  /** The repository open in this window, if any (not offered to switch to). */
  activePath: string | null;
  repo: RepoStore | null;
  onOpenRepo: () => void;
  onToggleTheme: () => void;
  /** Show/hide a layout panel (the Changes view's file list). */
  onTogglePanel?: (_key: 'changes') => void;
  /** Switch the open repository to a view (defaults to `repo.setView`). */
  onShowView?: (_view: ViewMode) => void;
  /** Show the Repositories page (or go back from it). */
  onRepositories?: () => void;
  /** Show My pull requests (every repo's), or go back from it. */
  onMyPullRequests?: () => void;
  /** Show or hide the current view's details panel. */
  onToggleDetails?: () => void;
  /** Cycle the views sidebar: full → compact → hidden. */
  onToggleSidebar?: () => void;
  /** Saved repositories, offered as "Open …" items. */
  projects?: { path: string; name: string }[];
  /** Open a saved repository. */
  onOpenProject?: (_path: string) => void;
  onOpenSettings?: () => void;
  onManageAccounts?: () => void;
  onEditKeybindings?: () => void;
  /** Open the keyboard help overlay (also `?`). */
  onShowKeyHelp?: () => void;
  /** Resolve a command id to its raw chord (e.g. `Mod+k`), for the palette. */
  chordFor?: (_commandId: string) => string;
  /** Every keyboard command: those without an item above are listed too,
   *  run through `runCommand`, so the palette has them all (SPEC §13). */
  commands?: CommandDef[];
  runCommand?: (_commandId: string) => void;
}

/** Commands the items above already stand for, under another id. */
const COVERED_ELSEWHERE: Record<string, string> = {
  'command-palette': '',
  'show-repositories': 'action:repositories',
  'manage-accounts': 'action:accounts',
  // Offered only with a stash to restore, below.
  'stash-pop': 'action:stash-pop',
};

/** A command's title and subtitle, worded as in the menu and Settings. */
function wordingOf(id: string): { title: string; subtitle?: string } {
  const c = COMMANDS.find((c) => c.id === id);
  return c ? splitLabel(c.label) : { title: id };
}

/** Commands that act on the open repository (shown only with one open). */
const REPO_CATEGORIES = new Set([
  'Changes',
  'History',
  'Branches',
  'Stashes',
  'Pull Requests',
  'Repository',
]);

/** "Undo Last Commit (if not pushed: …)" → title and subtitle. */
function splitLabel(label: string): { title: string; subtitle?: string } {
  const m = label.match(/^(.*?)\s*\((.*)\)$/);
  return m ? { title: m[1], subtitle: m[2] } : { title: label };
}

/**
 * Build the full set of palette items from the current app context: global
 * actions, the active repo's branches (checkout), and open repositories
 * (switch). Pure — returns items with `run` closures; the caller closes the
 * palette after invoking one.
 */
export function buildItems(ctx: PaletteContext): PaletteItem[] {
  const {
    activePath,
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

  if (ctx.onRepositories) {
    items.push({
      id: 'action:repositories',
      title: 'Repos',
      subtitle: 'All your repos',
      group: 'Actions',
      shortcut: chord('show-repositories'),
      keywords: ['projects', 'repositories', 'repos', 'switch', 'open'],
      run: ctx.onRepositories,
    });
  }

  if (ctx.onMyPullRequests) {
    items.push({
      id: 'action:my-pull-requests',
      title: 'My Pull Requests',
      subtitle: 'Yours and ones waiting for your review, in every repo, with their checks',
      group: 'Actions',
      shortcut: chord('my-pull-requests'),
      keywords: ['pull requests', 'merge requests', 'prs', 'mrs', 'checks', 'ci', 'review', 'all'],
      run: ctx.onMyPullRequests,
    });
  }

  if (repo) {
    const showView = ctx.onShowView ?? ((view: ViewMode) => void repo.setView(view));
    const views: { view: ViewMode; title: string; keywords: string[] }[] = [
      { view: 'changes', title: 'Show Changes', keywords: ['status', 'staging', 'diff'] },
      { view: 'history', title: 'Show History', keywords: ['graph', 'log', 'commits'] },
      { view: 'branches', title: 'Show Branches', keywords: ['branch', 'local', 'remote'] },
      { view: 'stashes', title: 'Show Stashes', keywords: ['stash', 'shelve', 'saved'] },
      { view: 'prs', title: 'Show Pull Requests', keywords: ['pr', 'pull request', 'review'] },
      {
        view: 'checks',
        title: 'Show Checks',
        keywords: ['ci', 'actions', 'pipeline', 'build', 'workflow', 'logs'],
      },
    ];
    for (const v of views) {
      items.push({
        id: `action:show-${v.view}`,
        title: v.title,
        group: 'Actions',
        shortcut: chord(`show-${v.view}`),
        keywords: v.keywords,
        run: () => showView(v.view),
      });
    }
    if (ctx.onToggleDetails) {
      items.push({
        id: 'action:toggle-details',
        title: 'Show / Hide Details',
        subtitle: 'The panel on the right of the view',
        group: 'Actions',
        shortcut: chord('toggle-details'),
        keywords: ['details', 'diff', 'panel', 'right', 'hide', 'show'],
        run: ctx.onToggleDetails,
      });
    }
    if (ctx.onToggleSidebar) {
      items.push({
        id: 'action:toggle-sidebar',
        title: 'Collapse / Expand Sidebar',
        subtitle: 'The views list on the left',
        group: 'Actions',
        shortcut: chord('toggle-sidebar'),
        keywords: ['sidebar', 'views', 'left', 'compact', 'collapse', 'expand', 'hide', 'show'],
        run: ctx.onToggleSidebar,
      });
    }
    if (ctx.onTogglePanel) {
      const toggle = ctx.onTogglePanel;
      items.push({
        id: 'action:toggle-file-list',
        title: 'Toggle File List',
        group: 'Actions',
        shortcut: chord('toggle-file-list'),
        keywords: ['files', 'changes', 'hide', 'show', 'panel'],
        run: () => toggle('changes'),
      });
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
    if (repo.mainBranch && repo.status?.branch !== repo.mainBranch) {
      const main = repo.mainBranch;
      items.push({
        id: 'action:switch-to-main',
        title: `Switch to ${main}`,
        group: 'Actions',
        shortcut: chord('switch-to-main'),
        keywords: ['main', 'master', 'checkout', 'branch', 'default'],
        run: () => void repo.checkout(main),
      });
    }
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
      title: 'Stage All',
      group: 'Actions',
      shortcut: chord('stage-all'),
      keywords: ['stage', 'add', 'all'],
      run: () => {
        repo.setView('changes');
        repo.stageAll((repo.status?.unstaged ?? []).map((e) => e.path));
      },
    });
    items.push({
      id: 'action:unstage-all',
      title: 'Unstage All',
      group: 'Actions',
      shortcut: chord('unstage-all'),
      keywords: ['unstage', 'reset', 'all'],
      run: () => {
        repo.setView('changes');
        repo.unstageAll((repo.status?.staged ?? []).map((e) => e.path));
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
      ...wordingOf('stash'),
      group: 'Actions',
      shortcut: chord('stash'),
      keywords: ['stash', 'wip', 'shelve'],
      run: () => repo.stashSave(null, true),
    });
    if (repo.stashes.length > 0) {
      items.push({
        id: 'action:stash-pop',
        ...wordingOf('stash-pop'),
        group: 'Actions',
        keywords: ['stash', 'unstash', 'restore'],
        run: () => repo.stashPop(null),
      });
    }
    items.push({
      id: 'action:add-remote',
      ...wordingOf('add-remote'),
      group: 'Actions',
      keywords: ['remote', 'origin', 'link', 'github', 'gitlab', 'publish', 'url'],
      run: () => {
        repo.addRemoteOpen = true;
      },
    });
    items.push({
      id: 'action:repo-settings',
      ...wordingOf('repo-settings'),
      group: 'Actions',
      keywords: ['signing', 'gpg', 'ssh', 'lfs', 'config'],
      run: () => {
        repo.settingsOpen = true;
      },
    });
    items.push({
      id: 'action:bisect',
      ...wordingOf('bisect'),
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

  // What can be done with what's selected in the open view: the same set its
  // context menu shows, first in the list.
  const selection = repo?.selectedActions;
  if (selection) {
    const selected: PaletteItem[] = [];
    for (const a of selection.actions) {
      if (a.disabled) continue;
      selected.push({
        id: `selected:${selection.kind}:${a.id}`,
        title: a.label,
        subtitle: `${selection.kind}: ${selection.name}`,
        group: 'Selected',
        shortcut: a.shortcut ?? undefined,
        keywords: [selection.kind.toLowerCase(), selection.name],
        run: () => void a.run(),
      });
    }
    items.unshift(...selected);
  }

  if (ctx.commands && ctx.runCommand) {
    const run = ctx.runCommand;
    const have = new Set(items.map((i) => i.id));
    for (const c of ctx.commands) {
      if (c.id in COVERED_ELSEWHERE || c.scoped) continue;
      if (have.has(`action:${c.id}`)) continue;
      if (!repo && REPO_CATEGORIES.has(c.category)) continue;
      const { title, subtitle } = splitLabel(c.label);
      items.push({
        id: `action:${c.id}`,
        title,
        subtitle,
        group: 'Actions',
        shortcut: chord(c.id),
        keywords: [c.category.toLowerCase(), ...c.id.split('-')],
        run: () => run(c.id),
      });
    }
  }

  if (ctx.projects && ctx.onOpenProject) {
    const open = ctx.onOpenProject;
    for (const p of ctx.projects) {
      if (p.path === activePath) continue;
      items.push({
        id: `repo:${p.path}`,
        title: `Open ${p.name}`,
        subtitle: p.path,
        group: 'Repos',
        keywords: [p.name, 'switch', 'repository'],
        run: () => open(p.path),
      });
    }
  }

  return items;
}
