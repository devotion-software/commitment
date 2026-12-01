<script lang="ts">
  import { onMount } from 'svelte';
  import { listen } from '@tauri-apps/api/event';
  import TabBar from '$lib/components/TabBar.svelte';
  import RepoView from '$lib/components/RepoView.svelte';
  import ProjectsHome from '$lib/components/ProjectsHome.svelte';
  import ProjectsRail from '$lib/components/ProjectsRail.svelte';
  import CloneDialog from '$lib/components/CloneDialog.svelte';
  import OpenRepoResolveDialog from '$lib/components/OpenRepoResolveDialog.svelte';
  import CommandPalette from '$lib/components/CommandPalette.svelte';
  import RepoHeader from '$lib/components/header/RepoHeader.svelte';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import SettingsDialog from '$lib/components/SettingsDialog.svelte';
  import { useTabs } from '$lib/stores/tabs.svelte';
  import { useProjects } from '$lib/stores/projects.svelte';
  import { useTheme } from '$lib/stores/theme.svelte';
  import { useKeybindings } from '$lib/stores/keybindings.svelte';
  import { usePreferences } from '$lib/stores/preferences.svelte';
  import { usePanels } from '$lib/stores/panels.svelte';
  import { displayChord } from '$lib/keybindings/keymap';
  import { disposeRepo, refreshRepoIfOpen, useRepo } from '$lib/stores/repo.svelte';
  import {
    openRepoDialog,
    openRepo,
    initRepo,
    closeRepo,
    findParentRepo,
  } from '$lib/commands/repo';
  import { loadSession, saveSession } from '$lib/commands/config';
  import { searchCommits, listTreeFiles } from '$lib/commands/git';
  import { checkForUpdates } from '$lib/commands/updater';
  import { buildItems } from '$lib/palette/registry';
  import { moveRegionFocus, isTextEntry } from '$lib/util/listNav';
  import { useToast } from '$lib/stores/toast.svelte';
  import GearIcon from '$lib/components/icons/GearIcon.svelte';
  import type { AppError } from '$lib/types';

  const tabs = useTabs();
  const projects = useProjects();
  const theme = useTheme();
  const keybindings = useKeybindings();
  const prefs = usePreferences();
  const panels = usePanels();
  const toast = useToast();

  type SettingsSection = 'general' | 'appearance' | 'keyboard' | 'accounts' | 'about';

  let paletteOpen = $state(false);
  let cloneOpen = $state(false);
  let settingsOpen = $state(false);
  // "Not a repository" resolution flow (shown when Open Repo picks a non-repo folder).
  let resolveOpen = $state(false);
  let resolvePath = $state('');
  let resolveParent = $state<string | null>(null);
  let resolveBusy = $state(false);
  let settingsSection = $state<SettingsSection>('general');
  let restored = $state(false);
  /** When true, show the projects home screen even if a repo tab is active. */
  let showHome = $state(false);
  /** The workspace element — spans the projects rail + repo panels for ←/→ nav. */
  let workspaceEl = $state<HTMLElement>();

  function openSettings(section: SettingsSection = 'general') {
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

  /**
   * Open a repo path and reveal it. In single-repo mode (tabs disabled) this
   * replaces whatever was open; with tabs enabled it adds/focuses a tab.
   */
  function openProject(path: string) {
    if (!prefs.current.showTabs) {
      for (const t of [...tabs.tabs]) {
        if (t.path !== path) handleCloseTab(t.id);
      }
    }
    tabs.open(path);
    showHome = false;
  }

  async function handleOpenRepo() {
    const picked = await openRepoDialog();
    if (!picked) return;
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
        toast.addToast((e as AppError)?.message ?? String(e), 'error');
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
      toast.addToast((e as AppError)?.message ?? String(e), 'error');
    } finally {
      resolveBusy = false;
    }
  }

  function resolveInit() {
    finishOpen(() => initRepo(resolvePath), 'Initialized empty Git repository.');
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
      toast.addToast((e as AppError)?.message ?? String(e), 'error');
    }
  }

  /** Reveal a freshly cloned repository and add it to the projects list. */
  function handleCloned(canonical: string) {
    openProject(canonical);
    projects.load();
    toast.addToast('Repository cloned.', 'success');
  }

  function handleCloseTab(id: string) {
    const tab = tabs.tabs.find((t) => t.id === id);
    tabs.close(id);
    if (tab) {
      disposeRepo(tab.path);
      closeRepo(tab.path).catch(() => {});
    }
  }

  function paletteItems() {
    const active = tabs.active;
    return buildItems({
      tabs,
      repo: active ? useRepo(active.path) : null,
      onOpenRepo: handleOpenRepo,
      onToggleTheme: () => theme.cycle(),
      onTogglePanel: (key) => panels.toggleCollapsed(key),
      onOpenSettings: () => openSettings('general'),
      onManageAccounts: () => openSettings('accounts'),
      onEditKeybindings: () => openSettings('keyboard'),
      chordFor: (id) => displayChord(keybindings.chordFor(id)),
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
  async function paletteDynamicSearch(query: string) {
    const active = tabs.active;
    if (!active) return [];
    const repo = useRepo(active.path);
    const q = query.toLowerCase();
    const [commits, files] = await Promise.all([
      searchCommits(active.path, query, 15).catch(() => []),
      listTreeFiles(active.path, 5000).catch(() => []),
    ]);
    const commitItems = commits.map((c) => ({
      id: `commit:${c.oid}`,
      title: c.summary,
      subtitle: `${c.shortOid} · ${c.author}`,
      group: 'Commits',
      run: () => {
        repo.setView('history');
        repo.selectCommit(c.oid);
      },
    }));
    const fileItems = files
      .filter((f) => f.toLowerCase().includes(q))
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
  onMount(() => {
    let unlistenChanged: (() => void) | undefined;
    let unlistenMenu: (() => void) | undefined;
    let unlistenActivity: (() => void) | undefined;

    (async () => {
      // Load user keybinding overrides before wiring the keymap.
      await keybindings.load();
      // Load app preferences before restoring repos, so per-repo defaults
      // (view, diff layout) are already in effect as tabs are created.
      await prefs.load();
      // Load user custom themes (best-effort).
      theme.loadCustomThemes();
      // Load the saved-projects list for the home screen and quick-switch rail.
      projects.load();
      // Restore the previous session: re-register each repo in the backend
      // (which also starts its file watcher), dropping any that no longer exist.
      if (prefs.current.restoreSession) {
        try {
          const session = await loadSession();
          const valid: { path: string; name: string }[] = [];
          for (const t of session.tabs) {
            try {
              const canonical = await openRepo(t.path);
              valid.push({ path: canonical, name: t.name });
            } catch {
              // Repo moved/deleted since last run — skip it.
            }
          }
          tabs.restore(valid, session.activePath);
        } catch {
          // No session or backend unavailable — start empty.
        }
      }
      restored = true;

      // Optional startup update check.
      if (prefs.current.autoUpdateCheck) autoCheckUpdates();

      unlistenChanged = await listen<string>('repo-changed', (e) => {
        refreshRepoIfOpen(e.payload);
      });
      unlistenActivity = await listen<string>('forge-activity', (e) => {
        // Background monitoring saw PR/CI activity — refresh that repo's PRs.
        const tab = tabs.tabs.find((t) => t.path === e.payload);
        if (tab) useRepo(tab.path).loadPullRequests();
      });
      unlistenMenu = await listen<string>('menu', (e) => {
        const active = tabs.active;
        const repo = active ? useRepo(active.path) : null;
        switch (e.payload) {
          // App menu.
          case 'settings':
            openSettings('general');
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
          case 'init-repo':
            handleInitRepo();
            break;
          case 'clone-repo':
            cloneOpen = true;
            break;
          // Repository menu — no-ops when no repo is open.
          case 'add-remote':
            if (repo) repo.addRemoteOpen = true;
            break;
          case 'fetch':
            repo?.fetch();
            break;
          case 'pull':
            repo?.pull();
            break;
          case 'push':
            repo?.push();
            break;
          case 'stash':
            repo?.stashSave(null, true);
            break;
          case 'stash-pop':
            repo?.stashPop(0);
            break;
          case 'bisect':
            if (repo) repo.bisectDialogOpen = true;
            break;
          case 'repo-settings':
            if (repo) repo.settingsOpen = true;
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
          case 'refresh':
          case 'switch-branch':
          case 'toggle-sidebar':
          case 'toggle-file-list':
          case 'toggle-pr-panel':
          case 'toggle-diff-layout':
          case 'show-changes':
          case 'show-history':
            actions[e.payload]?.();
            break;
        }
      });
    })();

    return () => {
      unlistenChanged?.();
      unlistenMenu?.();
      unlistenActivity?.();
    };
  });

  // Name the window after the open repository (Mission Control, the Window
  // menu and ⌘` all show it), falling back to the app name on the home screen.
  $effect(() => {
    const title = tabs.active && !showHome ? `${tabs.active.name} — Commitment` : 'Commitment';
    getCurrentWindow()
      .setTitle(title)
      .catch(() => {});
  });

  // Persist the session whenever tabs change (after the initial restore).
  $effect(() => {
    const snapshot = tabs.snapshot();
    if (!restored) return;
    saveSession(snapshot).catch(() => {});
  });

  // Action handlers keyed by command id — the keymap resolves an event to a
  // command id, and this map runs it. Bindings themselves are user-remappable.
  const actions: Record<string, () => void> = {
    'command-palette': () => (paletteOpen = !paletteOpen),
    'open-repo': handleOpenRepo,
    'open-settings': () => openSettings('general'),
    'manage-accounts': () => openSettings('accounts'),
    'cycle-theme': () => theme.cycle(),
    'next-tab': () => tabs.selectRelative(1),
    'prev-tab': () => tabs.selectRelative(-1),
    'close-tab': () => {
      if (tabs.activeId) handleCloseTab(tabs.activeId);
    },
    'show-changes': () => tabs.active && useRepo(tabs.active.path).setView('changes'),
    'show-history': () => tabs.active && useRepo(tabs.active.path).setView('history'),
    refresh: () => tabs.active && useRepo(tabs.active.path).refresh(),
    'switch-branch': () => {
      if (!tabs.active || showHome) return;
      const repo = useRepo(tabs.active.path);
      repo.branchPickerOpen = !repo.branchPickerOpen;
    },
    'toggle-sidebar': () => panels.toggleCollapsed('sidebar'),
    'toggle-file-list': () => panels.toggleCollapsed('changes'),
    'toggle-pr-panel': () => panels.toggleCollapsed('pr'),
    'toggle-diff-layout': () => {
      if (!tabs.active) return;
      const repo = useRepo(tabs.active.path);
      repo.diffView = repo.diffView === 'unified' ? 'split' : 'unified';
    },
    'stage-all': () => {
      if (!tabs.active) return;
      const repo = useRepo(tabs.active.path);
      repo.setView('changes');
      repo.toggleStageAll();
    },
  };

  // Horizontal panel navigation: ← / → move focus between adjacent panels
  // (projects rail ↔ sidebar ↔ list ↔ diff ↔ PR panel). Only hijacked when a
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
    if (!moveRegionFocus(workspaceEl, active, dir)) return false;
    e.preventDefault();
    return true;
  }

  function onKeydown(e: KeyboardEvent) {
    if (handleRegionNav(e)) return;
    const commandId = keybindings.resolve(e);
    if (!commandId) return;
    const run = actions[commandId];
    if (!run) return;
    e.preventDefault();
    run();
  }
</script>

<svelte:window onkeydown={onKeydown} />

<CommandPalette bind:open={paletteOpen} items={paletteItems} dynamic={paletteDynamicSearch} />
<CloneDialog bind:open={cloneOpen} onCloned={handleCloned} />
<OpenRepoResolveDialog
  bind:open={resolveOpen}
  folder={resolvePath}
  parentRepo={resolveParent}
  busy={resolveBusy}
  onInit={resolveInit}
  onUseParent={resolveUseParent}
  onCancel={resolveCancel}
/>
<SettingsDialog bind:open={settingsOpen} bind:section={settingsSection} />

<div class="app">
  <div class="titlebar" data-tauri-drag-region>
    {#if tabs.active && !showHome}
      <RepoHeader tab={tabs.active} onOpenProject={openProject} onHome={() => (showHome = true)} />
    {:else}
      <span class="title" data-tauri-drag-region>Commitment</span>
    {/if}
    <div class="titlebar-actions">
      <button
        class="ghost-btn"
        title="Settings"
        aria-label="Settings"
        onclick={() => openSettings('general')}
      >
        <GearIcon width={16} height={16} />
      </button>
    </div>
  </div>

  {#if prefs.current.showTabs}
    <TabBar {tabs} onOpenRepo={handleOpenRepo} onCloseTab={handleCloseTab} />
  {/if}

  <main
    bind:this={workspaceEl}
    class="workspace"
    style="--rail-width: {panels.widths.rail}px; --sidebar-width: {panels.widths
      .sidebar}px; --changes-width: {panels.widths.changes}px; --right-sidebar-width: {panels.widths
      .pr}px;"
  >
    {#if showHome || !tabs.active}
      <ProjectsHome
        onOpen={openProject}
        onAddRepo={handleOpenRepo}
        onNewRepo={handleInitRepo}
        onClone={() => (cloneOpen = true)}
      />
    {:else}
      <ProjectsRail
        activePath={tabs.active.path}
        onOpen={openProject}
        onHome={() => (showHome = true)}
      />
      <div class="repo-region">
        {#key tabs.active.id}
          <RepoView tab={tabs.active} />
        {/key}
      </div>
    {/if}
  </main>
</div>

<style>
  .app {
    display: flex;
    flex-direction: column;
    height: 100vh;
    /* The backdrop shows through the gaps around every floating panel — the
       header included. */
    background: var(--app-background);
  }

  .titlebar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--spacing-2);
    height: var(--titlebar-height);
    /* Leave room for the macOS traffic lights (positioned at x=30 in
       tauri.conf.json): 68px for the buttons plus the usual 16px inset. */
    padding: 0 var(--spacing-3) 0 84px;
    background: var(--color-bg-primary);
    /* Floating panel: gap on top/left/right; the workspace's top padding
       supplies the gap below, so no bottom margin. */
    margin: var(--panel-spacing) var(--panel-spacing) 0;
    border: 1px solid var(--color-border);
    border-radius: var(--panel-radius);
    -webkit-backdrop-filter: var(--glass-blur);
    backdrop-filter: var(--glass-blur);
    opacity: var(--panel-opacity);
    overflow: hidden;
    -webkit-user-select: none;
    user-select: none;
  }

  .title {
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-semibold);
    color: var(--color-text-muted);
    letter-spacing: 0.02em;
  }

  .titlebar-actions {
    display: flex;
    align-items: center;
    gap: var(--spacing-1);
  }

  .ghost-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 26px;
    height: 26px;
    border-radius: var(--radius-sm);
    color: var(--color-text-muted);
  }
  .ghost-btn:hover {
    background: var(--color-bg-hover);
    color: var(--color-text-primary);
  }

  .workspace {
    flex: 1;
    overflow: hidden;
    display: flex;
    min-height: 0;
    /* Floating-panel layout: gaps between panels over the app backdrop. */
    gap: var(--panel-spacing);
    padding: var(--panel-spacing);
    background: var(--app-background);
  }

  .repo-region {
    flex: 1;
    display: flex;
    min-width: 0;
    overflow: hidden;
  }
</style>
