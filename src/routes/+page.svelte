<script lang="ts">
  import { undoLastCommitWithNotice, undoLastOperationWithNotice } from '$lib/util/undoNotice';
  import { describeError } from '$lib/errors';
  import { personName } from '$lib/util/people';
  import { fuzzyFilter } from '$lib/util/fuzzy';
  import { panelSlide } from '$lib/util/motion';
  import { onMount } from 'svelte';
  import { listen } from '@tauri-apps/api/event';
  import type { BranchRequest, HistoryRequest } from '$lib/stores/requests';
  import {
    focusWindowShowing,
    listenHere,
    openWindow,
    restoreWindows,
    setWindowRepo,
    thisWindow,
  } from '$lib/commands/windows';
  import RepoView from '$lib/components/RepoView.svelte';
  import ProjectsHome from '$lib/components/ProjectsHome.svelte';
  import MyPullRequestsPage from '$lib/components/MyPullRequestsPage.svelte';
  import type { MyPullRequest } from '$lib/types';
  import ViewsSidebar from '$lib/components/ViewsSidebar.svelte';
  import CloneDialog from '$lib/components/CloneDialog.svelte';
  import OpenRepoResolveDialog from '$lib/components/OpenRepoResolveDialog.svelte';
  import CommandPalette from '$lib/components/CommandPalette.svelte';
  import TitleBar from '$lib/components/header/TitleBar.svelte';
  import SettingsDialog from '$lib/components/SettingsDialog.svelte';
  import { useActiveRepo } from '$lib/stores/activeRepo.svelte';
  import { menuUpdates } from '$lib/keybindings/menu';
  import { useProjects } from '$lib/stores/projects.svelte';
  import { useTheme } from '$lib/stores/theme.svelte';
  import { useKeybindings } from '$lib/stores/keybindings.svelte';
  import { droppedPath } from '$lib/util/droppedPath';
  import { displayChord } from '$lib/keybindings/keymap';
  import { heldByOverlay, overlayOpen } from '$lib/keybindings/overlay';
  import { usePreferences } from '$lib/stores/preferences.svelte';
  import { usePanels, FOCUS_PANELS, type FocusPanel } from '$lib/stores/panels.svelte';
  import type { ViewMode } from '$lib/stores/repo.svelte';
  import ConfirmDialog from '$lib/components/ui/ConfirmDialog.svelte';
  import { disposeRepo, peekRepo, refreshRepoIfOpen, useRepo } from '$lib/stores/repo.svelte';
  import {
    openRepoDialog,
    openRepo,
    initRepo,
    linkFolderToRemote,
    closeRepo,
    findParentRepo,
  } from '$lib/commands/repo';
  import { loadSession, saveSession, setMenuItems } from '$lib/commands/config';
  import { searchCommits, listTreeFiles } from '$lib/commands/git';
  import { checkForUpdates } from '$lib/commands/updater';
  import { buildItems } from '$lib/palette/registry';
  import {
    moveRegionFocus,
    forwardSidebarKey,
    isForwardedKey,
    cycleRegionFocus,
    isTextEntry,
    focusRegionEntry,
  } from '$lib/util/listNav';
  import { trackInputMode } from '$lib/keyboard/inputMode';
  import KeyboardHelp from '$lib/components/KeyboardHelp.svelte';
  import { tick } from 'svelte';
  import { copyText } from '$lib/util/os';
  import { useToast } from '$lib/stores/toast.svelte';
  import { COMMANDS } from '$lib/keybindings/defaults';
  import type { AppError } from '$lib/types';
  import { provideOpenRepo } from '$lib/stores/openRepoContext';
  import { trackTrayStatus } from '$lib/stores/trayStatus.svelte';

  const current = useActiveRepo();
  const projects = useProjects();
  const theme = useTheme();
  const keybindings = useKeybindings();
  const prefs = usePreferences();
  const panels = usePanels();
  const toast = useToast();

  type SettingsSection =
    'general' | 'appearance' | 'keyboard' | 'git' | 'accounts' | 'diff' | 'notifications' | 'about';

  let paletteOpen = $state(false);
  let helpOpen = $state(false);
  let cloneOpen = $state(false);
  let settingsOpen = $state(false);
  // "Not a repository" resolution flow (shown when Open Repo picks a non-repo folder).
  let resolveOpen = $state(false);
  let resolvePath = $state('');
  let resolveParent = $state<string | null>(null);
  let resolveBusy = $state(false);
  let settingsSection = $state<SettingsSection>('appearance');
  let restored = $state(false);
  /** When true, show the Repositories page even if a repository is open. */
  let showHome = $state(false);
  /** Which window-wide page shows while `showHome`: the Repos page, or My pull
   *  requests (every repo's). */
  let homePage = $state<'repos' | 'prs'>('repos');
  // Leaving the window-wide pages (Esc, opening a repo…) starts the next visit
  // on the Repos page.
  $effect(() => {
    if (!showHome && current.repo) homePage = 'repos';
  });
  let projectsHome = $state<ReturnType<typeof ProjectsHome>>();
  /** Force push waiting on confirmation: the repo path, branch and remote. */
  let forcePush = $state<{ path: string; branch: string; remote: string } | null>(null);
  /** The workspace element — spans the views sidebar + the view for ←/→ nav. */
  let workspaceEl = $state<HTMLElement>();

  function openSettings(section: SettingsSection = 'appearance') {
    settingsSection = section;
    settingsOpen = true;
  }

  async function handleCheckUpdates() {
    toast.addToast('Checking for updates…', 'info', 2500);
    const result = await checkForUpdates();
    if (result.status === 'upToDate') toast.addToast('You are on the latest version.', 'success');
    else if (result.status === 'error')
      toast.addToast(`Update check failed: ${result.message}`, 'error');
    else {
      toast.addToast(`Version ${result.version} is available.`, 'info', 0, {
        label: 'Install & restart',
        onClick: () => {
          result.install();
        },
      });
    }
  }

  /** Is `canonical` open in another window? Then that window comes forward,
   *  and this one leaves it be (one window per repository). */
  async function shownElsewhere(canonical: string): Promise<boolean> {
    if (current.repo?.path === canonical) return false;
    return focusWindowShowing(canonical).catch(() => false);
  }

  /** Make `canonical` (already opened in the backend, so watched) the open
   *  repository, one at a time. */
  function showOpened(canonical: string) {
    const previous = current.open(canonical);
    if (previous) closeShown(previous.path);
  }

  /** Make `path` the open repository, staying on the Repositories page if
   *  it's showing. Opens it in the backend first, which starts watching it
   *  for live updates and gives its canonical path. Returns that path, or
   *  null (with a toast) when it can't be opened. */
  let switchSeq = 0;
  async function switchProject(path: string): Promise<string | null> {
    const seq = ++switchSeq;
    try {
      const canonical = await openRepo(path);
      // Arrowing on to another repository meanwhile: that one wins.
      if (seq !== switchSeq) return null;
      // Open in another window already: that one comes forward instead.
      if (await shownElsewhere(canonical)) return null;
      showOpened(canonical);
      return canonical;
    } catch (e) {
      toast.addToast(describeError(e).message, 'error', 0);
      return null;
    }
  }

  /** Show a repository the backend has just opened (its canonical path),
   *  unless another window shows it already. */
  async function openProject(canonical: string) {
    if (await shownElsewhere(canonical)) return;
    showOpened(canonical);
    showHome = false;
  }

  /** Open a repository in this window (a worktree, or one picked in the
   *  menu bar). */
  async function openRepoHere(path: string) {
    if (!(await switchProject(path))) return;
    showHome = false;
    projects.load();
  }
  provideOpenRepo(openRepoHere);

  // The menu bar shows the open repository's ↑push ↓pull counts.
  trackTrayStatus(() => current.repo?.path ?? null);

  /** R / the repo name: show the Repositories page, or go back from it. */
  function toggleRepositories() {
    if (showHome && homePage === 'prs') homePage = 'repos';
    else {
      homePage = 'repos';
      showHome = current.repo ? !showHome : true;
    }
  }

  /** ⇧⌘P: show My pull requests, or go back from it. */
  function toggleMyPullRequests() {
    if (showHome && homePage === 'prs') {
      homePage = 'repos';
      showHome = !current.repo;
    } else {
      homePage = 'prs';
      showHome = true;
    }
  }

  /** Open one of My pull requests in its repository's Pull requests view. */
  async function openMyPullRequest(item: MyPullRequest) {
    let path = item.repoPath;
    if (current.repo?.path !== path) {
      const canonical = await switchProject(path);
      if (!canonical) return;
      path = canonical;
    }
    showHome = false;
    homePage = 'repos';
    await tick();
    // Switched away meanwhile: don't bring the store back.
    const repo = peekRepo(path);
    if (!repo || current.repo?.path !== path) return;
    repo.prs.prToSelect = item.pr.number;
    if (repo.view !== 'prs') await repo.setView('prs');
  }

  /** Switch the open repository to a view (C H B S P, the views sidebar). */
  async function showView(view: ViewMode) {
    if (!current.repo) return;
    showHome = false;
    const repo = useRepo(current.repo.path);
    if (repo.view !== view) await repo.setView(view);
  }

  async function handleOpenRepo() {
    const picked = await openRepoDialog();
    if (picked) await openFolder(picked);
  }

  // ── Drop a folder on the window to open it ─────────────────────────────────
  // Only drags from outside the app (files from Finder); the app's own drags
  // carry their own types. The folder's path comes from the drag's file URL.
  function isOutsideFileDrag(e: DragEvent): boolean {
    const types = e.dataTransfer?.types ?? [];
    return types.includes('Files') && !types.some((t) => t.startsWith('application/x-commitment'));
  }
  function onWindowDragOver(e: DragEvent) {
    if (!isOutsideFileDrag(e)) return;
    // Never let the webview navigate to a dropped file.
    e.preventDefault();
    if (e.dataTransfer) e.dataTransfer.dropEffect = 'copy';
  }
  async function onWindowDrop(e: DragEvent) {
    if (!isOutsideFileDrag(e)) return;
    e.preventDefault();
    const path = droppedPath(e.dataTransfer);
    if (path) await openFolder(path);
    else
      toast.addToast(
        `Couldn't tell where that folder is. Use Open Repository (${displayChord(keybindings.chordFor('open-repo') ?? 'Mod+o')}) instead.`,
        'info',
        5000,
      );
  }

  /** Open `picked` as a repository, offering to init it or open its parent
   *  repository when it isn't one. */
  async function openFolder(picked: string) {
    try {
      // Validate + canonicalise via the backend before opening. This is strict:
      // the picked folder must itself be a repository root.
      const canonical = await openRepo(picked);
      openProject(canonical);
      projects.load(); // The backend records it as a recent/saved project.
    } catch (e) {
      // Picked folder isn't a repo root — offer to init here or open a parent.
      if ((e as AppError)?.code === 'REPO_NOT_FOUND') {
        resolvePath = picked;
        resolveParent = await findParentRepo(picked).catch(() => null);
        resolveBusy = false;
        resolveOpen = true;
      } else {
        toast.addToast(describeError(e).message, 'error', 0);
      }
    }
  }

  /** Complete the open flow once the user picks how to resolve a non-repo folder. */
  async function finishOpen(action: () => Promise<string>, successMessage?: string) {
    resolveBusy = true;
    try {
      const canonical = await action();
      openProject(canonical);
      projects.load();
      if (successMessage) toast.addToast(successMessage, 'success');
      resolveOpen = false;
    } catch (e) {
      toast.addToast(describeError(e).message, 'error', 0);
    } finally {
      resolveBusy = false;
    }
  }

  function resolveInit() {
    finishOpen(() => initRepo(resolvePath), 'Initialized empty Git repository.');
  }

  function resolveLink(url: string) {
    // "owner/repo" from https://host/owner/repo.git or git@host:owner/repo.git.
    const name = url
      .replace(/\/+$/, '')
      .replace(/\.git$/i, '')
      .split(/[/:]/)
      .slice(-2)
      .join('/');
    finishOpen(() => linkFolderToRemote(resolvePath, url), `Linked to ${name}.`);
  }

  function resolveUseParent() {
    if (!resolveParent) return;
    finishOpen(() => openRepo(resolveParent as string));
  }

  function resolveCancel() {
    if (resolveBusy) return;
    resolveOpen = false;
  }

  async function handleInitRepo() {
    const picked = await openRepoDialog();
    if (!picked) return;
    try {
      const canonical = await initRepo(picked);
      openProject(canonical);
      projects.load();
    } catch (e) {
      toast.addToast(describeError(e).message, 'error', 0);
    }
  }

  /** Reveal a freshly cloned repository and add it to the projects list. */
  function handleCloned(canonical: string) {
    openProject(canonical);
    projects.load();
    toast.addToast('Repository cloned.', 'success');
  }

  /** Let go of a repository no longer shown: its store and its watcher. */
  function closeShown(path: string) {
    disposeRepo(path);
    closeRepo(path).catch(() => {});
  }

  function paletteItems() {
    const active = current.repo;
    return buildItems({
      activePath: active?.path ?? null,
      repo: active ? useRepo(active.path) : null,
      onOpenRepo: handleOpenRepo,
      onToggleTheme: () => theme.cycle(),
      onTogglePanel: (key) => panels.toggleCollapsed(key),
      onShowView: (view) => void showView(view),
      onRepositories: toggleRepositories,
      onMyPullRequests: toggleMyPullRequests,
      onToggleDetails: () => panels.toggleDetails(),
      onToggleSidebar: prefs.current.hideSidebar ? undefined : () => panels.toggleSidebar(),
      projects: projects.projects,
      onOpenProject: openProject,
      onOpenSettings: () => openSettings('appearance'),
      onManageAccounts: () => openSettings('accounts'),
      onEditKeybindings: () => openSettings('keyboard'),
      onShowKeyHelp: () => (helpOpen = true),
      chordFor: (id) => keybindings.chordFor(id) ?? '',
      commands: COMMANDS,
      runCommand: (id) => actions[id]?.(),
    });
  }

  /** Startup update check that only surfaces a toast when something is available. */
  async function autoCheckUpdates() {
    try {
      const result = await checkForUpdates();
      if (result.status === 'available') {
        toast.addToast(`Version ${result.version} is available.`, 'info', 0, {
          label: 'Install & restart',
          onClick: () => {
            result.install();
          },
        });
      }
    } catch {
      // Silent — the user can check manually from Settings.
    }
  }

  // Query-dependent palette results: search the active repo's commits (by
  // message/author/hash) and tracked files (plan §8 — the palette searches
  // commits and files in one place).
  /** The open repo's tracked files, for the palette (cleared on close). */
  let paletteFiles: { path: string; files: Promise<string[]> } | null = null;
  $effect(() => {
    if (!paletteOpen) paletteFiles = null;
  });

  async function paletteDynamicSearch(query: string) {
    const active = current.repo;
    if (!active) return [];
    const repo = useRepo(active.path);
    // The file list doesn't depend on the query: fetch it once per opening.
    if (!paletteFiles || paletteFiles.path !== active.path) {
      paletteFiles = {
        path: active.path,
        files: listTreeFiles(active.path, 50000).catch(() => []),
      };
    }
    const [commits, files] = await Promise.all([
      searchCommits(active.path, query, 15).catch(() => []),
      paletteFiles.files,
    ]);
    const commitItems = commits.map((c) => ({
      id: `commit:${c.oid}`,
      title: c.summary,
      subtitle: `${c.shortOid} · ${personName(c.author)}`,
      group: 'Commits',
      run: () => void repo.history.revealCommit(c.oid),
    }));
    const fileItems = fuzzyFilter(files, query, (f) => f)
      .slice(0, 15)
      .map((f) => ({
        id: `treefile:${f}`,
        title: f,
        group: 'Files',
        run: () => {
          repo.setView('changes');
          repo.select(f, false).catch(() => {});
        },
      }));
    return [...commitItems, ...fileItems];
  }

  // ── Session restore + persistence + background wiring ──────────────────────
  onMount(() => trackInputMode());

  onMount(() => {
    // The listeners come after awaits, so the page can be gone (cleanup run)
    // before they're set up: one arriving then is removed at once.
    let disposed = false;
    const unlistens: (() => void)[] = [];
    const keep = (unlisten: () => void) => {
      if (disposed) unlisten();
      else unlistens.push(unlisten);
    };

    (async () => {
      // Load user keybinding overrides before wiring the keymap.
      await keybindings.load();
      // Load app preferences before restoring repos, so per-repo defaults
      // (view, diff layout) are already in effect when the repository opens.
      await prefs.load();
      // Load user custom themes (best-effort).
      theme.loadCustomThemes();
      // Load the saved-projects list for the Repositories page and the palette.
      projects.load();
      // Restore the previous session: re-register each repo in the backend
      // (which also starts its file watcher), dropping any that no longer exist.
      const me = await thisWindow().catch(() => null);
      isMainWindow = me?.main ?? true;
      if (!isMainWindow) {
        // A new window: the repository it was opened for, if any.
        if (me?.repo) {
          try {
            current.open(await openRepo(me.repo));
          } catch {
            // Gone since: start on Repositories.
          }
        }
      } else if (prefs.current.restoreSession) {
        // The other windows open when the app last quit come back too.
        restoreWindows().catch(() => {});
        try {
          const session = await loadSession();
          // One repository per window: the one that was showing (older
          // sessions may list several, from when a window had tabs).
          const path = session.activePath ?? session.tabs[0]?.path;
          if (path) {
            try {
              current.open(await openRepo(path));
            } catch {
              // Repo moved/deleted since last run — start on Repositories.
            }
          }
        } catch {
          // No session or backend unavailable — start empty.
        }
      }
      restored = true;

      // Optional startup update check.
      if (prefs.current.autoUpdateCheck) autoCheckUpdates();

      if (disposed) return;
      keep(
        await listen<{ path: string; refs: boolean }>('repo-changed', (e) => {
          refreshRepoIfOpen(e.payload.path, e.payload.refs);
        }),
      );
      keep(
        await listenHere<string>('tray-open-repo', (e) => {
          if (current.repo?.path === e.payload) showHome = false;
          else void openRepoHere(e.payload);
        }),
      );
      keep(
        await listen<string>('forge-activity', (e) => {
          // Background monitoring saw PR/CI activity — refresh that repo's PRs.
          if (current.repo?.path === e.payload) peekRepo(e.payload)?.prs.loadPullRequests();
        }),
      );
      keep(
        await listenHere<string>('menu', (e) => {
          const active = current.repo;
          const repo = active ? useRepo(active.path) : null;
          switch (e.payload) {
            // App menu.
            case 'settings':
              openSettings('appearance');
              break;
            case 'manage-accounts':
              openSettings('accounts');
              break;
            case 'keybindings':
              openSettings('keyboard');
              break;
            case 'check-updates':
              handleCheckUpdates();
              break;
            // File menu.
            case 'open-repo':
              handleOpenRepo();
              break;
            case 'clone-repo':
              cloneOpen = true;
              break;
            // Repository menu — no-ops when no repo is open.
            case 'init-repo':
            case 'add-remote':
            case 'stash-pop':
            case 'bisect':
            case 'repo-settings':
              actions[e.payload]();
              break;
            // The same as the shortcuts: the repo's sync remote (not always
            // `origin`), fetch-only without an upstream, failures as toasts.
            case 'fetch':
            case 'pull':
            case 'push':
              actions[e.payload]();
              break;
            case 'stash':
              repo?.stashSave(null, true);
              break;
            // View menu.
            case 'command-palette':
              paletteOpen = true;
              break;
            case 'cycle-theme':
              theme.cycle();
              break;
            // Shared with in-app keybindings — delegate to the action map.
            case 'stage-all':
            case 'unstage-all':
            case 'refresh':
            case 'switch-branch':
            case 'show-repositories':
            case 'toggle-file-list':
            case 'toggle-details':
            case 'toggle-sidebar':
            case 'toggle-diff-layout':
            case 'show-changes':
            case 'show-history':
            case 'show-branches':
            case 'show-stashes':
            case 'show-prs':
            case 'show-checks':
            case 'force-push':
              actions[e.payload]?.();
              break;
            case 'commit':
            case 'commit-all':
              void openCommit(e.payload === 'commit' ? 'staged' : 'all', true);
              break;
          }
        }),
      );
    })();

    return () => {
      disposed = true;
      for (const u of unlistens.splice(0)) u();
    };
  });

  // Note: the native window title is deliberately left as "Commitment". On macOS
  // setting it re-lays-out the titlebar and resets the custom traffic-light
  // position (tao only re-applies it on a later redraw). The open repository is
  // shown in the in-app header instead.

  // The native menu says and shows what the keymap does: its labels and the
  // keys as bound (again after every remap).
  $effect(() => {
    setMenuItems(menuUpdates(keybindings.commands, (id) => keybindings.chordFor(id))).catch(
      () => {},
    );
  });

  // Persist the session whenever the open repository changes (after the initial restore).
  /** The app's first window: it keeps the saved session (others are saved
   *  as windows by Rust). */
  let isMainWindow = true;
  $effect(() => {
    const snapshot = current.snapshot();
    if (!restored || !isMainWindow) return;
    saveSession(snapshot).catch(() => {});
  });
  // Rust keeps which window shows what. If another window got there first,
  // this one lets it go (that window is brought forward).
  $effect(() => {
    const path = current.repo?.path ?? null;
    if (!restored) return;
    void setWindowRepo(path)
      .then((ok) => {
        if (ok || current.repo?.path !== path || !path) return;
        current.close();
        disposeRepo(path);
        showHome = true;
      })
      .catch(() => {});
  });

  // Action handlers keyed by command id — the keymap resolves an event to a
  // command id, and this map runs it. Bindings themselves are user-remappable.
  const actions: Record<string, () => void> = {
    'command-palette': () => (paletteOpen = !paletteOpen),
    'open-repo': handleOpenRepo,
    'new-window': () => void openWindow(null),
    'open-settings': () => openSettings('appearance'),
    'manage-accounts': () => openSettings('accounts'),
    'cycle-theme': () => theme.cycle(),
    'show-changes': () => void showChangesOrSummary(),
    'show-history': () => void showViewByKey('history'),
    'show-branches': () => void showViewByKey('branches'),
    'show-stashes': () => void showViewByKey('stashes'),
    'show-prs': () => void showViewByKey('prs'),
    'show-checks': () => void showViewByKey('checks'),
    'toggle-details': () => panels.toggleDetails(),
    'toggle-sidebar': () => {
      if (!prefs.current.hideSidebar) panels.toggleSidebar();
    },
    refresh: () => current.repo && useRepo(current.repo.path).refresh(),
    'init-repo': () => void handleInitRepo(),
    'add-remote': () => {
      if (current.repo) useRepo(current.repo.path).addRemoteOpen = true;
    },
    'stash-pop': () => {
      if (current.repo) void useRepo(current.repo.path).stashPop(null);
    },
    bisect: () => {
      if (current.repo) useRepo(current.repo.path).bisectDialogOpen = true;
    },
    'repo-settings': () => {
      if (current.repo) useRepo(current.repo.path).settingsOpen = true;
    },
    'switch-branch': () => {
      if (!current.repo || showHome) return;
      const repo = useRepo(current.repo.path);
      repo.branchPickerOpen = !repo.branchPickerOpen;
    },
    'switch-to-main': () => void switchToMain(),
    'open-file': () => {
      if (!current.repo || showHome) return;
      const repo = useRepo(current.repo.path);
      if (repo.view === 'changes' && repo.selection)
        void repo.openInExternalEditor(repo.selection.file);
      // The file open in the Changes page's commit panel.
      else if (
        repo.view === 'changes' &&
        repo.history.changesCommit &&
        repo.history.changesCommitFile
      )
        void repo.openInExternalEditor(repo.history.changesCommitFile);
      else if (repo.view === 'history') historyAction('open-file');
    },
    'show-repositories': toggleRepositories,
    'my-pull-requests': toggleMyPullRequests,
    'toggle-file-list': () => panels.toggleCollapsed('changes'),
    'toggle-diff-layout': () => {
      if (!current.repo) return;
      const repo = useRepo(current.repo.path);
      repo.diffView = repo.diffView === 'unified' ? 'split' : 'unified';
    },
    commit: () => void openCommit('staged'),
    'commit-all': () => void openCommit('all'),
    push: () => {
      if ((showHome && homePage === 'repos') || !current.repo) {
        projectsHome?.pushSelected();
        return;
      }
      // On Branches, ⌘↑ publishes the selected local-only branch (or pushes).
      if (activeRepo()?.view === 'branches' && !showHome) branchAction('push');
      else void remoteAction('push');
    },
    'merge-branch': () => branchAction('merge'),
    'rebase-onto': async () => {
      const repo = activeRepo();
      if (!repo || showHome) return;
      if (repo.view !== 'branches') {
        // From anywhere else: onto main, in Branches (where the dialog lives).
        void repo.setView('branches');
        await tick();
        branchAction('rebase-base');
        return;
      }
      branchAction('rebase');
    },
    'stash-to-branch': () => {
      const repo = activeRepo();
      if (repo && !showHome && repo.view === 'stashes') repo.requests.send('stash-branch', true);
    },
    'open-pull-request': () => branchAction('open-pr'),
    'new-pull-request': () => {
      const repo = activeRepo();
      if (repo?.view === 'prs') repo.requests.send('new-pr', true);
    },
    'merge-pr': () => {
      const repo = activeRepo();
      if (repo && !showHome && repo.view === 'prs') repo.prs.mergePrRequest++;
    },
    'copy-branch-name': () => branchAction('copy-name'),
    'compare-branches': () => {
      const repo = activeRepo();
      if (!repo || showHome) return;
      if (repo.view === 'branches') {
        branchAction('compare');
        return;
      }
      // Elsewhere: the branch you're on, against main (or main against its
      // remote copy, for its unpushed commits).
      const c = repo.compare.currentComparison;
      if (c) void repo.compare.openComparison(c.base, c.compare);
      else toast.addToast('Open Branches and pick a branch to compare.', 'info', 3000);
    },
    'clean-up-branches': async () => {
      const repo = activeRepo();
      if (!repo || showHome) return;
      if (repo.view !== 'branches') {
        void repo.setView('branches');
        await tick(); // let Branches mount, so it takes the request
      }
      branchAction('clean-up');
    },
    'force-push': () => void remoteAction('force-push'),
    pull: () => {
      if ((showHome && homePage === 'repos') || !current.repo) {
        projectsHome?.pullSelected();
        return;
      }
      void remoteAction('pull');
    },
    'clone-repo': () => (cloneOpen = true),
    'fetch-all-repos': () => {
      if (showHome || !current.repo) projectsHome?.fetchAll();
    },
    fetch: () => {
      if ((showHome && homePage === 'repos') || !current.repo) {
        projectsHome?.fetchSelected();
        return;
      }
      const repo = activeRepo();
      if (repo && repo.remotes.length) void repo.fetch(repo.syncRemote);
    },
    'revert-commit': () => historyAction('revert'),
    'undo-last-commit': () => void undoLastCommit(),
    'undo-last-operation': () => {
      const repo = activeRepo();
      if (repo) void undoLastOperationWithNotice(toast, repo);
    },
    'show-reflog': () => {
      const repo = activeRepo();
      if (repo) repo.reflogOpen = 'HEAD';
    },
    'focus-scope-chips': () => {
      // The current view's "Show" chips: focus the chosen one, where ←/→ move.
      const group = document.querySelector<HTMLElement>('[data-scope-chips]');
      const radio =
        group?.querySelector<HTMLElement>('[role="radio"][aria-checked="true"]') ??
        group?.querySelector<HTMLElement>('[role="radio"]');
      radio?.focus();
    },
    'toast-action': () => {
      if (!toast.runLatestAction()) toast.addToast('No notice with an action is showing.');
    },
    'copy-to-branch': () => historyAction('copy-to-branch'),
    'copy-sha': () => historyAction('copy-sha'),
    'file-history': () => {
      const repo = activeRepo();
      if (
        repo?.view === 'changes' &&
        repo.history.changesCommit &&
        repo.history.changesCommitFile &&
        !showHome
      )
        void repo.history.showFileHistory(repo.history.changesCommitFile);
      else historyAction('file-history');
    },
    'new-group': () => {
      if (showHome || !current.repo) void projectsHome?.newGroup();
    },
    'toggle-repos-layout': () => {
      if ((showHome && homePage === 'repos') || !current.repo) void projectsHome?.toggleLayout();
    },
    'move-to-group': () => {
      if (showHome || !current.repo) projectsHome?.moveSelectedToGroup();
    },
    'pick-commit-account': () => {
      const repo = activeRepo();
      if (!repo || repo.inConflict) return;
      void repo.setView('changes');
      repo.accountMenuOpen = !repo.accountMenuOpen;
    },
    stash: () => {
      const repo = activeRepo();
      if (repo && !repo.inConflict) void repo.stashSave(null, true);
    },
    'stash-staged': () => {
      const repo = activeRepo();
      if (!repo || repo.inConflict) return;
      if (!repo.status?.staged.length) {
        toast.addToast('Nothing is staged to stash.', 'info', 2500);
        return;
      }
      void repo.stashSaveWith(null, { stagedOnly: true });
    },
    'stash-keep-index': () => {
      const repo = activeRepo();
      if (repo && !repo.inConflict)
        void repo.stashSaveWith(null, { keepIndex: true, includeUntracked: true });
    },
    'stage-all': async () => {
      const repo = activeRepo();
      const files = repo?.status?.unstaged ?? [];
      if (!repo || !files.length || repo.busy) return;
      await repo.setView('changes');
      await tick();
      // The Changes list does it, keeping the keyboard on the files; with
      // the list hidden (the diff filling the window), do it directly.
      if (workspaceEl?.querySelector('[data-focus-region="changes"]')) {
        repo.requests.send('changes', 'stage-all');
      } else {
        void repo.stageAll(files.map((e) => e.path));
      }
    },
    'discard-all': async () => {
      const repo = activeRepo();
      if (!repo || repo.busy || repo.inConflict) return;
      if (!repo.status?.unstaged.length && !repo.status?.staged.length) return;
      await repo.setView('changes');
      // The Changes list asks first; show it if the diff is filling the window.
      panels.setCollapsed('changes', false);
      await tick();
      repo.requests.send('changes', 'discard-all');
    },
    'unstage-all': async () => {
      const repo = activeRepo();
      const files = repo?.status?.staged ?? [];
      if (!repo || !files.length || repo.busy) return;
      await repo.setView('changes');
      await tick();
      // The Changes list does it, keeping the keyboard on the files; with
      // the list hidden (the diff filling the window), do it directly.
      if (workspaceEl?.querySelector('[data-focus-region="changes"]')) {
        repo.requests.send('changes', 'unstage-all');
      } else {
        void repo.unstageAll(files.map((e) => e.path));
      }
    },
  };

  // ── Jumping between panels with a single key ───────────────────────────────

  /** The repo shown in the workspace (null on the Repositories page). */
  function activeRepo() {
    return current.repo && !showHome ? useRepo(current.repo.path) : null;
  }

  // ── Coming back to the window ───────────────────────────────────────────────
  // A safety net for anything the file watcher missed: refresh the open repo
  // when the window is focused or shown again (once, though both fire).
  let returnedAt = 0;
  function onReturn() {
    if (document.hidden) return;
    const now = Date.now();
    if (now - returnedAt < 1000) return;
    returnedAt = now;
    activeRepo()?.refreshOnReturn(now);
    autoFetchDue(now);
  }
  // ── Fetching in the background (Settings › Fetch automatically) ──────────
  // While the window is in front, the open repo is fetched once its last
  // fetch is older than the setting; checked every minute and on return.
  function autoFetchDue(now = Date.now()) {
    const minutes = prefs.current.autoFetchMinutes;
    const repo = activeRepo();
    if (!minutes || !repo || document.hidden || !document.hasFocus()) return;
    const last = repo.remoteOverview?.lastFetched;
    if (!repo.remoteOverview) return; // Not read yet: it says when.
    if (last && now - last * 1000 < minutes * 60_000) return;
    if (now - repo.autoFetchTriedAt < minutes * 60_000) return;
    void repo.autoFetch();
  }
  $effect(() => {
    const id = setInterval(autoFetchDue, 60_000);
    return () => clearInterval(id);
  });

  $effect(() => {
    window.addEventListener('focus', onReturn);
    document.addEventListener('visibilitychange', onReturn);
    return () => {
      window.removeEventListener('focus', onReturn);
      document.removeEventListener('visibilitychange', onReturn);
    };
  });

  // ── Repos the file watcher couldn't watch ───────────────────────────────────
  // (an inotify limit on Linux, an unusual file system): say so once, and
  // check the open repo's files every few seconds while the window is in use.
  const POLL_MS = 4000;
  const warnedUnwatched = new Set<string>();
  $effect(() => {
    const repo = current.repo ? useRepo(current.repo.path) : null;
    const reason = repo?.watchFailure;
    if (!repo || !reason) return;
    if (!warnedUnwatched.has(repo.path)) {
      warnedUnwatched.add(repo.path);
      toast.addToast(
        `Live updates are off for ${current.repo?.name ?? 'this repository'}, so Commitment checks for changes every few seconds instead (${reason}).`,
        'info',
        10000,
      );
    }
    const timer = setInterval(() => {
      if (document.hidden || !document.hasFocus()) return;
      repo.requestRefresh('files');
    }, POLL_MS);
    return () => clearInterval(timer);
  });

  /** Each view's main list, focused when you reach the view by its key. */
  const VIEW_REGION: Record<ViewMode, string> = {
    changes: 'changes',
    history: 'commits',
    branches: 'sidebar',
    stashes: 'sidebar',
    prs: 'sidebar',
    checks: 'checks',
  };

  /** Focus a panel (`data-focus-region`) once it has rendered. */
  async function focusRegion(name: string) {
    await tick();
    const region = workspaceEl?.querySelector<HTMLElement>(`[data-focus-region="${name}"]`);
    if (region) focusRegionEntry(region);
  }

  /** C / H / B / S / P: open a view and put the keyboard in its list. */
  async function showViewByKey(view: ViewMode) {
    if (!current.repo) return;
    await showView(view);
    await focusRegion(VIEW_REGION[view]);
  }

  /** C: the Changes view — or, when it's already showing, into its commit
   *  message's Summary (revealing the file list if it's collapsed). */
  async function showChangesOrSummary() {
    const repo = activeRepo();
    if (repo?.view === 'changes' && !repo.inConflict) {
      if (panels.collapsed.changes) panels.setCollapsed('changes', false);
      await tick();
      const summary = document.querySelector<HTMLInputElement>('input[data-commit-message]');
      if (summary) {
        summary.focus();
        return;
      }
    }
    await showViewByKey('changes');
  }

  /** f / d: the Changes view's file list or diff (revealing the diff if
   *  details are hidden), focused. */
  async function jumpToPanel(panel: FocusPanel) {
    if (!current.repo) return;
    if (panel === 'diff' && !panels.details) panels.setDetails(true);
    if (panel === 'files' && panels.collapsed.changes) panels.setCollapsed('changes', false);
    await showView('changes');
    await focusRegion(panel === 'files' ? 'changes' : 'diff');
  }

  /** Hand a branch action to the Branches view (it acts on the selected
   *  branch); elsewhere, push and copy-name act on the current branch. */
  function branchAction(kind: BranchRequest) {
    const repo = activeRepo();
    if (!repo || showHome) return;
    if (repo.view !== 'branches') {
      if (kind === 'push') void remoteAction('push');
      // Elsewhere: the branch you're on.
      if (kind === 'copy-name' && repo.status?.branch && !repo.status.detached) {
        void copyText(repo.status.branch, `Copied ${repo.status.branch}`);
      }
      return;
    }
    repo.requests.send('branches', kind);
  }

  /** ⌘0: check out the main branch. */
  async function switchToMain() {
    if (!current.repo || showHome) return;
    const repo = useRepo(current.repo.path);
    if (repo.busy) return;
    const main = repo.mainBranch;
    const result = await repo.switchToMain();
    if (result === 'none') toast.addToast('This repository has no main or master branch.', 'info');
    else if (result === 'already') toast.addToast(`Already on ${main}.`, 'info');
  }

  async function undoLastCommit() {
    const repo = activeRepo();
    if (!repo) return;
    await undoLastCommitWithNotice(toast, repo, repo.undoableCommit?.summary);
  }

  /** Hand a commit action to the History view (it acts on the selected
   *  commit); only while History is showing. */
  function historyAction(kind: HistoryRequest) {
    const repo = activeRepo();
    if (!repo || repo.view !== 'history' || !repo.history.selectedCommit) return;
    repo.requests.send('history', kind);
  }

  // ── Commit / push / pull from the keyboard ──────────────────────────────────

  /** ⌘⏎ / ⌘⇧⏎ commit from the Changes view (elsewhere ⌘⏎ belongs to the
   *  view, e.g. Stashes' restore). The menu's Commit opens Changes first. */
  async function openCommit(mode: 'staged' | 'all', fromMenu = false) {
    const repo = activeRepo();
    if (!repo || repo.inConflict || showHome) return;
    if (repo.view !== 'changes') {
      if (!fromMenu) return;
      await showView('changes');
      await tick();
    }
    repo.requests.send('commit', mode);
  }

  async function remoteAction(kind: 'push' | 'force-push' | 'pull') {
    const repo = activeRepo();
    if (!repo) return;
    if (!repo.remotes.length) {
      toast.addToast('This repository has no remote yet.', 'info', 3000);
      return;
    }
    const remote = repo.syncRemote;
    const branch = repo.status?.branch ?? 'HEAD';
    // Failures land in repo.error, which pops up as a toast; only success
    // needs a word here.
    try {
      if (kind === 'force-push') {
        repo.requestForcePush();
      } else if (kind === 'push') {
        await repo.push(remote);
        toast.addToast(`Pushed ${branch} to ${remote}.`, 'success', 2500);
      } else if (!repo.status?.upstream) {
        // Nothing to pull from yet: fetch so remote branches are current.
        await repo.fetch(remote);
        toast.addToast(`Fetched ${remote}. ${branch} has no upstream to pull from.`, 'info', 3000);
      } else {
        const outcome = await repo.pull(remote);
        const message = {
          upToDate: 'Already up to date.',
          fastForwarded: `Pulled ${repo.status?.upstream}.`,
          merged: `Merged ${repo.status?.upstream}.`,
          rebased: `Pulled ${repo.status?.upstream}; your commits are now on top.`,
          conflicts: 'Pull stopped on conflicts — resolve them to finish.',
        }[outcome];
        toast.addToast(message, outcome === 'conflicts' ? 'error' : 'success', 3000);
      }
    } catch {
      // Already surfaced via repo.error.
    }
  }

  // Force push asked for from a button or a toast: confirm it here.
  $effect(() => {
    const repo = activeRepo();
    const pending = repo?.forcePushPending;
    if (repo && pending) {
      forcePush = { path: repo.path, ...pending };
      repo.forcePushPending = null;
    }
  });

  async function confirmForcePush() {
    const target = forcePush;
    forcePush = null;
    if (!target) return;
    try {
      await useRepo(target.path).push(target.remote, true);
      toast.addToast(`Force pushed ${target.branch} to ${target.remote}.`, 'success', 2500);
    } catch {
      // Already surfaced via repo.error.
    }
  }

  /** Commands that leave the key alone while you're typing (⌘C copies, ⌘↑/↓
   *  move the caret) or have text selected (⌘C copies it). */
  // ⌘C copies as usual when there's text to copy; ⌘⏎ in the commit box is
  // the box's own.
  // ⌘⌥Z in a text field is the field's own (redo, in some), not the last commit.
  const TEXT_SAFE = new Set([
    'commit',
    'commit-all',
    'push',
    'force-push',
    'pull',
    'copy-sha',
    'undo-last-commit',
    'undo-last-operation',
  ]);
  function yieldToText(commandId: string): boolean {
    if (!TEXT_SAFE.has(commandId)) return false;
    if (isTextEntry(document.activeElement) || overlayOpen()) return true;
    return window.getSelection()?.isCollapsed === false;
  }

  // Horizontal panel navigation: ← / → move focus between adjacent panels
  // (views sidebar ↔ list ↔ diff / detail). Only hijacked when a
  // list item or the diff itself is focused, so segmented controls, inputs and
  // checkboxes keep their native arrow behaviour.
  function handleRegionNav(e: KeyboardEvent): boolean {
    if (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight') return false;
    if (e.metaKey || e.ctrlKey || e.altKey || e.shiftKey) return false;
    if (!workspaceEl) return false;
    const active = document.activeElement;
    if (!active || isTextEntry(active)) return false;
    if (!active.matches('[data-nav-index], [data-focus-target]')) return false;
    const dir = e.key === 'ArrowRight' ? 1 : -1;
    if (dir === 1 && openDetailsFrom(active)) {
      e.preventDefault();
      return true;
    }
    if (!moveRegionFocus(workspaceEl, active, dir)) {
      // ← from the views sidebar, the leftmost panel: the Repositories page.
      if (dir === -1 && !showHome && active.closest('[data-focus-region="views"]')) {
        e.preventDefault();
        toggleRepositories();
        return true;
      }
      return false;
    }
    e.preventDefault();
    return true;
  }

  /** The views' main lists, whose details panel (⌘I) sits to their right. */
  const LIST_REGIONS = new Set(['changes', 'commits', 'sidebar']);

  /** → from a view's main list (a branch, commit, stash, PR or file) with the
   *  details panel closed: open it, then move into it where it has somewhere
   *  to land. */
  function openDetailsFrom(active: Element): boolean {
    if (panels.details || !current.repo || showHome) return false;
    const region = active.closest<HTMLElement>('[data-focus-region]')?.dataset.focusRegion;
    if (!region || !LIST_REGIONS.has(region)) return false;
    const repo = useRepo(current.repo.path);
    if (
      repo.inConflict ||
      (repo.view === 'changes' && repo.nothingToDiff && !repo.history.changesCommit)
    )
      return false;
    panels.setDetails(true);
    void tick().then(() => {
      if (workspaceEl && document.activeElement === active) {
        moveRegionFocus(workspaceEl, active, 1);
      }
    });
    return true;
  }

  // ── Keep the keyboard working after mouse use ───────────────────────────────
  // WebKit doesn't focus a <button> when it's clicked, so clicking a list row
  // (or empty space) used to leave focus on <body>, where the arrow keys do
  // nothing. Two fixes: clicking a list row focuses it, and an arrow key
  // pressed with nothing focused returns focus to the last-used panel.

  /** Numbers each stage all / unstage all request to the Changes list. */

  /** The panel (`data-focus-region`) that most recently held focus. */
  let lastRegion: HTMLElement | null = null;

  /** Its name, for the keyboard help to highlight the keys for this panel. */
  let lastRegionName = $state<string | null>(null);

  function onWorkspaceFocusin(e: FocusEvent) {
    const region = (e.target as Element | null)?.closest<HTMLElement>('[data-focus-region]');
    if (region) {
      lastRegion = region;
      lastRegionName = region.dataset.focusRegion ?? null;
    }
  }

  function onWorkspaceClick(e: MouseEvent) {
    // Leave a fresh text selection alone (e.g. copying code from the diff).
    if (window.getSelection()?.isCollapsed === false) return;
    const row = (e.target as Element | null)?.closest<HTMLElement>('[data-nav-index]');
    if (row && row !== document.activeElement) row.focus({ preventScroll: true });
  }

  // Attached here rather than as an onclick attribute: it only moves focus to
  // the row the user clicked, which already has its own click handling.
  $effect(() => {
    const el = workspaceEl;
    if (!el) return;
    el.addEventListener('click', onWorkspaceClick);
    return () => el.removeEventListener('click', onWorkspaceClick);
  });

  const NAV_KEYS = new Set([
    'ArrowUp',
    'ArrowDown',
    'ArrowLeft',
    'ArrowRight',
    'Home',
    'End',
    'Tab',
  ]);

  /** With nothing focused, an arrow key re-enters the last-used panel. */
  function restoreFocus(e: KeyboardEvent): boolean {
    if (!NAV_KEYS.has(e.key) || e.metaKey || e.ctrlKey || e.altKey) return false;
    const active = document.activeElement;
    if (active && active !== document.body && active !== document.documentElement) return false;
    if (!workspaceEl || document.querySelector('[aria-modal="true"]')) return false;
    const regions = Array.from(workspaceEl.querySelectorAll<HTMLElement>('[data-focus-region]'));
    // Prefer the last-used panel, else the main list (changes / commits).
    const preferred = [
      lastRegion && workspaceEl.contains(lastRegion) ? lastRegion : null,
      workspaceEl.querySelector<HTMLElement>('[data-focus-region="changes"]'),
      workspaceEl.querySelector<HTMLElement>('[data-focus-region="commits"]'),
      ...regions,
    ];
    for (const region of preferred) {
      if (region && focusRegionEntry(region)) {
        e.preventDefault();
        // A panel that acts on the first arrow itself (Changes with no file
        // selected picks the first file) gets the key too.
        const entry = document.activeElement as HTMLElement | null;
        if (entry?.hasAttribute('data-arrow-entry')) {
          entry.dispatchEvent(new KeyboardEvent('keydown', { key: e.key, bubbles: true }));
        }
        return true;
      }
    }
    return false;
  }

  /** Anything modal (dialog, menu, popover) that owns the keyboard right now. */

  // ── Focus recovery ──────────────────────────────────────────────────────────
  // When the focused element disappears (a committed or discarded file's row,
  // a closed popover's trigger), focus would fall to <body>. Put it back in
  // the last-used panel instead, so the keyboard carries on working.
  function onWorkspaceFocusout(e: FocusEvent) {
    if (e.relatedTarget) return;
    const lost = e.target as HTMLElement;
    requestAnimationFrame(() => recoverFocus(lost));
  }

  /** If `lost` (what had focus) is gone and nothing has focus now, focus the
   *  last-used panel. */
  function recoverFocus(lost: Element) {
    const active = document.activeElement;
    if (active && active !== document.body) return;
    if (lost.isConnected || overlayOpen() || !workspaceEl) return;
    const region =
      lastRegion && workspaceEl.contains(lastRegion)
        ? lastRegion
        : workspaceEl.querySelector<HTMLElement>('[data-focus-region]');
    if (region) focusRegionEntry(region);
  }

  // WebKit (the macOS app) doesn't fire focusout when the focused element is
  // removed — a staged file's row, a deleted branch — so focus fell silently
  // to <body>. Watch for the focused element leaving the page instead.
  let lastFocused: Element | null = null;
  $effect(() => {
    const el = workspaceEl;
    if (!el) return;
    const track = (e: FocusEvent) => (lastFocused = e.target as Element);
    el.addEventListener('focusin', track);
    let frame = 0;
    const observer = new MutationObserver(() => {
      const lost = lastFocused;
      if (!lost || lost.isConnected || frame) return;
      frame = requestAnimationFrame(() => {
        frame = 0;
        recoverFocus(lost);
      });
    });
    observer.observe(el, { childList: true, subtree: true });
    return () => {
      el.removeEventListener('focusin', track);
      observer.disconnect();
      cancelAnimationFrame(frame);
    };
  });

  // ── Tab / ⇧Tab: panel to panel ──────────────────────────────────────────────
  // Inside the workspace, Tab moves between panels (wrapping), not through
  // every button. Text fields keep native Tab (e.g. out of the commit box).
  function handleTabNav(e: KeyboardEvent): boolean {
    if (e.key !== 'Tab' || e.metaKey || e.ctrlKey || e.altKey || e.defaultPrevented) return false;
    const active = document.activeElement;
    if (!workspaceEl || !active || !workspaceEl.contains(active)) return false;
    if (isTextEntry(active) || overlayOpen()) return false;
    if (!active.closest('[data-focus-region]')) return false;
    if (!cycleRegionFocus(workspaceEl, active, e.shiftKey ? -1 : 1)) return false;
    e.preventDefault();
    return true;
  }

  // ── Single-key actions ──────────────────────────────────────────────────────
  // GitFox / lazygit-style keys that work anywhere in the workspace while
  // you're not typing. List-specific keys (s / u / d on files) are handled by
  // the list itself, before this runs.
  async function handleSingleKey(e: KeyboardEvent): Promise<boolean> {
    if (e.defaultPrevented || e.metaKey || e.ctrlKey || e.altKey) return false;
    if (isTextEntry(document.activeElement) || overlayOpen()) return false;
    if (e.key === '?') {
      e.preventDefault();
      helpOpen = true;
      return true;
    }
    // Esc on the Repositories page goes back to the open repository.
    if (e.key === 'Escape' && showHome && current.repo) {
      e.preventDefault();
      showHome = false;
      return true;
    }
    if (!current.repo || showHome) return false;
    const jump = FOCUS_PANELS.find((p) => p.key === e.key);
    if (jump) {
      e.preventDefault();
      await jumpToPanel(jump.id);
      return true;
    }
    switch (e.key) {
      case '/': {
        e.preventDefault();
        let input = lastRegion?.querySelector<HTMLElement>('[data-region-filter]') ?? null;
        if (!input) {
          // No filter in the current panel: filter branches in the Branches view.
          await showView('branches');
          await tick();
          input = document.querySelector<HTMLElement>(
            '[data-focus-region="sidebar"] [data-region-filter]',
          );
        }
        input?.focus();
        return true;
      }
    }
    return false;
  }

  /** Single-letter commands (no ⌘/⌥) step aside while you're typing, when a
   *  dialog or menu owns the keyboard, or when the focused list already used
   *  the key (s stages in a file list, m replies on a pull request). */
  function yieldBareKey(e: KeyboardEvent): boolean {
    if (e.metaKey || e.ctrlKey || e.altKey) return false;
    return e.defaultPrevented || isTextEntry(document.activeElement) || overlayOpen();
  }

  // ── Page keys from the views sidebar (forwardSidebarKey in listNav) ───────
  function forwardFromSidebar(e: KeyboardEvent): boolean {
    if (overlayOpen() || !workspaceEl) return false;
    return forwardSidebarKey(e, workspaceEl);
  }

  function onKeydown(e: KeyboardEvent) {
    // A copy handed to the view from the sidebar: the original already went
    // through here.
    if (isForwardedKey(e)) return;
    if (restoreFocus(e)) return;
    if (handleTabNav(e)) return;
    if (handleRegionNav(e)) return;
    if (forwardFromSidebar(e)) return;
    const commandId = keybindings.resolve(e);
    // A dialog, the palette or a menu is open: its keys, not the app's.
    if (commandId && heldByOverlay(commandId)) return;
    const run =
      commandId && !yieldToText(commandId) && !yieldBareKey(e) ? actions[commandId] : undefined;
    if (run) {
      e.preventDefault();
      run();
      return;
    }
    void handleSingleKey(e);
  }
</script>

<svelte:window onkeydown={onKeydown} ondragover={onWindowDragOver} ondrop={onWindowDrop} />

<CommandPalette
  bind:open={paletteOpen}
  items={paletteItems}
  dynamic={paletteDynamicSearch}
  onrun={() => (settingsOpen = false)}
/>
<CloneDialog bind:open={cloneOpen} onCloned={handleCloned} />
<OpenRepoResolveDialog
  bind:open={resolveOpen}
  folder={resolvePath}
  parentRepo={resolveParent}
  busy={resolveBusy}
  onInit={resolveInit}
  onLink={resolveLink}
  onUseParent={resolveUseParent}
  onCancel={resolveCancel}
/>
<SettingsDialog bind:open={settingsOpen} bind:section={settingsSection} />
{#if forcePush}
  <ConfirmDialog
    title="Force push {forcePush.branch}?"
    message="This overwrites {forcePush.remote}/{forcePush.branch} with your local branch. Commits on the remote that you don't have locally will be lost."
    confirmText="Force push"
    danger
    onconfirm={confirmForcePush}
    oncancel={() => (forcePush = null)}
  />
{/if}
<KeyboardHelp
  bind:open={helpOpen}
  region={lastRegionName}
  onCustomise={() => {
    helpOpen = false;
    openSettings('keyboard');
  }}
/>

<div class="app">
  <TitleBar
    repo={current.repo && !showHome ? useRepo(current.repo.path) : null}
    repoName={current.repo?.name}
    onRepositories={toggleRepositories}
    onPalette={() => (paletteOpen = true)}
  />

  <main
    bind:this={workspaceEl}
    onfocusin={onWorkspaceFocusin}
    onfocusout={onWorkspaceFocusout}
    class="workspace"
  >
    {#if (showHome || !current.repo) && homePage === 'prs'}
      <MyPullRequestsPage
        backName={current.repo ? current.repo.name : 'Repos'}
        onBack={toggleMyPullRequests}
        onOpen={(item) => void openMyPullRequest(item)}
      />
    {:else if showHome || !current.repo}
      <!-- The Repositories page fills the window. Arrowing onto a card opens
           that repository behind the page; Enter or Open shows it. -->
      <ProjectsHome
        bind:this={projectsHome}
        backName={current.repo ? current.repo.name : null}
        onBack={current.repo ? () => (showHome = false) : undefined}
        activePath={current.repo?.path ?? null}
        onOpen={switchProject}
        onAddRepo={handleOpenRepo}
        onNewRepo={handleInitRepo}
        onClone={() => (cloneOpen = true)}
        onActivate={() => (showHome = false)}
        onMyPullRequests={toggleMyPullRequests}
      />
    {/if}
    {#if current.repo}
      {@const repo = useRepo(current.repo.path)}
      <!-- Kept mounted (just hidden) while the Repositories page shows, so the
           repo's dialogs and list state carry on. -->
      <div class="repo-region motion-rise" class:gone={showHome} inert={showHome}>
        {#if !prefs.current.hideSidebar}
          <div class="sidebar-slot" transition:panelSlide={{ edge: 'left' }}>
            <ViewsSidebar
              {repo}
              compact={panels.sidebar === 'compact'}
              onView={(v, focus) => void (focus ? showViewByKey(v) : showView(v))}
              onSettings={() => openSettings('appearance')}
              onToggleCompact={() => panels.toggleSidebar()}
            />
          </div>
        {/if}
        <div class="view-area">
          {#key current.repo.path}
            <RepoView tab={current.repo} onManageAccounts={() => openSettings('accounts')} />
          {/key}
        </div>
      </div>
    {/if}
  </main>
</div>

<style>
  .app {
    display: flex;
    flex-direction: column;
    height: 100vh;
    background: var(--app-background);
  }

  .workspace {
    flex: 1;
    overflow: hidden;
    display: flex;
    min-height: 0;
  }

  .repo-region {
    flex: 1;
    display: flex;
    min-width: 0;
    overflow: hidden;
  }
  .repo-region.gone {
    display: none;
  }

  /* The views sidebar; slides in and out when hidden or shown (⌘B cycles
     full → compact → hidden). */
  .sidebar-slot {
    display: flex;
    flex-shrink: 0;
  }

  /* The current view, edge to edge beside the sidebar. */
  .view-area {
    flex: 1;
    display: flex;
    min-width: 0;
  }
</style>
