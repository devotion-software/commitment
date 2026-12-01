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
  import StatusRow from '$lib/components/StatusRow.svelte';
  import SettingsDialog from '$lib/components/SettingsDialog.svelte';
  import { useTabs } from '$lib/stores/tabs.svelte';
  import { useProjects } from '$lib/stores/projects.svelte';
  import { useTheme } from '$lib/stores/theme.svelte';
  import { useKeybindings } from '$lib/stores/keybindings.svelte';
  import { usePreferences } from '$lib/stores/preferences.svelte';
  import { usePanels, FOCUS_PANELS, type FocusPanel } from '$lib/stores/panels.svelte';
  import ConfirmDialog from '$lib/components/ui/ConfirmDialog.svelte';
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
  import {
    moveRegionFocus,
    cycleRegionFocus,
    isTextEntry,
    focusRegionEntry,
  } from '$lib/util/listNav';
  import { trackInputMode } from '$lib/keyboard/inputMode';
  import KeyboardHelp from '$lib/components/KeyboardHelp.svelte';
  import { tick } from 'svelte';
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
  let helpOpen = $state(false);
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
  /** Force push waiting on confirmation: the repo path, branch and remote. */
  let forcePush = $state<{ path: string; branch: string; remote: string } | null>(null);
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
      onTogglePanel: (key) =>
        key === 'pr'
          ? panels.toggleRightTab('prs')
          : key === 'rail'
            ? panels.cycleRailMode()
            : panels.toggleCollapsed(key),
      onOpenSettings: () => openSettings('general'),
      onManageAccounts: () => openSettings('accounts'),
      onEditKeybindings: () => openSettings('keyboard'),
      onShowKeyHelp: () => (helpOpen = true),
      chordFor: (id) => keybindings.chordFor(id) ?? '',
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
  onMount(() => trackInputMode());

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
          case 'toggle-projects':
          case 'toggle-sidebar':
          case 'toggle-file-list':
          case 'toggle-pr-panel':
          case 'toggle-diff-layout':
          case 'show-changes':
          case 'show-history':
          case 'toggle-single-panel':
          case 'commit':
          case 'commit-all':
          case 'force-push':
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

  // Note: the native window title is deliberately left as "Commitment". On macOS
  // setting it re-lays-out the titlebar and resets the custom traffic-light
  // position (tao only re-applies it on a later redraw). The open repository is
  // shown in the in-app header instead.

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
    'show-history': () => {
      if (tabs.active && !showHome) void jumpToPanel('history');
    },
    refresh: () => tabs.active && useRepo(tabs.active.path).refresh(),
    'switch-branch': () => {
      if (!tabs.active || showHome) return;
      const repo = useRepo(tabs.active.path);
      repo.branchPickerOpen = !repo.branchPickerOpen;
    },
    'toggle-projects': () => panels.cycleRailMode(),
    'toggle-sidebar': () => panels.toggleCollapsed('sidebar'),
    'toggle-file-list': () => panels.toggleCollapsed('changes'),
    'toggle-pr-panel': () => panels.toggleRightTab('prs'),
    'toggle-diff-layout': () => {
      if (!tabs.active) return;
      const repo = useRepo(tabs.active.path);
      repo.diffView = repo.diffView === 'unified' ? 'split' : 'unified';
    },
    'toggle-single-panel': toggleSinglePanel,
    commit: () => openCommit('staged'),
    'commit-all': () => openCommit('all'),
    push: () => void remoteAction('push'),
    'force-push': () => void remoteAction('force-push'),
    pull: () => void remoteAction('pull'),
    'stage-all': () => {
      if (!tabs.active) return;
      const repo = useRepo(tabs.active.path);
      repo.setView('changes');
      repo.toggleStageAll();
    },
  };

  // ── Panels: single panel mode + jumping between them ─────────────────────────

  /** The repo shown in the workspace (null on the projects home screen). */
  function activeRepo() {
    return tabs.active && !showHome ? useRepo(tabs.active.path) : null;
  }

  const PANEL_REGION: Record<FocusPanel, string> = {
    projects: 'rail',
    branches: 'sidebar',
    files: 'changes',
    diff: 'diff',
    split: 'changes',
    history: 'commits',
    prs: 'pr',
  };

  /** Focus the panel's list (or the diff) once it has rendered. */
  async function focusPanel(panel: FocusPanel) {
    await tick();
    const region = workspaceEl?.querySelector<HTMLElement>(
      `[data-focus-region="${PANEL_REGION[panel]}"]`,
    );
    if (region) focusRegionEntry(region);
  }

  /**
   * p / b / f / d / s / r: jump to a panel. In single panel mode it replaces
   * the visible panel; otherwise it's revealed (if hidden) and focused.
   */
  async function jumpToPanel(panel: FocusPanel) {
    const repo = tabs.active ? useRepo(tabs.active.path) : null;
    if (!repo) return;
    if (panel === 'prs' && !repo.hasForge) {
      toast.addToast(
        'No pull requests here: this repository has no GitHub, GitLab or Bitbucket remote.',
        'info',
        3000,
      );
      return;
    }
    showHome = false;
    if (panel === 'files' || panel === 'diff' || panel === 'split') {
      if (repo.view !== 'changes') await repo.setView('changes');
    } else if (panel === 'history') {
      if (repo.view !== 'history') await repo.setView('history');
    }
    panels.showPanel(panel);
    await focusPanel(panel);
  }

  /** Entering single panel mode keeps you in the panel you were using. */
  function toggleSinglePanel() {
    if (!panels.singlePanel) {
      const fromRegion: Record<string, FocusPanel> = {
        rail: 'projects',
        sidebar: 'branches',
        pr: 'prs',
        diff: 'diff',
        commits: 'history',
        detail: 'history',
      };
      const viewPanel = activeRepo()?.view === 'history' ? 'history' : 'split';
      panels.panel = (lastRegionName && fromRegion[lastRegionName]) || viewPanel;
    }
    panels.toggleSinglePanel();
    void focusPanel(panels.panel);
  }

  // ── Commit / push / pull from the keyboard ──────────────────────────────────

  function openCommit(mode: 'staged' | 'all') {
    const repo = activeRepo();
    if (!repo || repo.inConflict) return;
    repo.commitDialog = mode;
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
    // Failures land in repo.error, which the status bar shows; only success
    // needs a word here.
    try {
      if (kind === 'force-push') {
        forcePush = { path: repo.path, branch, remote };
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
          conflicts: 'Pull stopped on conflicts — resolve them to finish the merge.',
        }[outcome];
        toast.addToast(message, outcome === 'conflicts' ? 'error' : 'success', 3000);
      }
    } catch {
      // Already surfaced via repo.error.
    }
  }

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
  const TEXT_SAFE = new Set(['commit', 'commit-all', 'push', 'force-push', 'pull']);
  function yieldToText(commandId: string): boolean {
    if (!TEXT_SAFE.has(commandId)) return false;
    if (isTextEntry(document.activeElement) || overlayOpen()) return true;
    return window.getSelection()?.isCollapsed === false;
  }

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

  // ── Keep the keyboard working after mouse use ───────────────────────────────
  // WebKit doesn't focus a <button> when it's clicked, so clicking a list row
  // (or empty space) used to leave focus on <body>, where the arrow keys do
  // nothing. Two fixes: clicking a list row focuses it, and an arrow key
  // pressed with nothing focused returns focus to the last-used panel.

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
        return true;
      }
    }
    return false;
  }

  /** Anything modal (dialog, menu, popover) that owns the keyboard right now. */
  function overlayOpen(): boolean {
    return !!document.querySelector('[aria-modal="true"], .ctx-menu, .picker');
  }

  // ── Focus recovery ──────────────────────────────────────────────────────────
  // When the focused element disappears (a committed or discarded file's row,
  // a closed popover's trigger), focus would fall to <body>. Put it back in
  // the last-used panel instead, so the keyboard carries on working.
  function onWorkspaceFocusout(e: FocusEvent) {
    if (e.relatedTarget) return;
    const lost = e.target as HTMLElement;
    requestAnimationFrame(() => {
      const active = document.activeElement;
      if (active && active !== document.body) return;
      if (lost.isConnected || overlayOpen() || !workspaceEl) return;
      const region =
        lastRegion && workspaceEl.contains(lastRegion)
          ? lastRegion
          : workspaceEl.querySelector<HTMLElement>('[data-focus-region]');
      if (region) focusRegionEntry(region);
    });
  }

  // ── Tab / ⇧Tab: panel to panel ──────────────────────────────────────────────
  // Inside the workspace, Tab moves between panels (wrapping), not through
  // every button. Text fields keep native Tab (e.g. out of the commit box).
  function handleTabNav(e: KeyboardEvent): boolean {
    if (e.key !== 'Tab' || e.metaKey || e.ctrlKey || e.altKey) return false;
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
    const active = tabs.active && !showHome ? tabs.active : null;
    if (!active) return false;
    const repo = useRepo(active.path);
    const jump = FOCUS_PANELS.find((p) => p.key === e.key);
    if (jump) {
      e.preventDefault();
      await jumpToPanel(jump.id);
      return true;
    }
    switch (e.key) {
      case 'c': {
        e.preventDefault();
        await repo.setView('changes');
        // The commit box is in the file list; bring it up in single panel mode.
        if (panels.singlePanel && panels.panel !== 'files' && panels.panel !== 'split') {
          panels.showPanel('split');
        }
        await tick();
        document.querySelector<HTMLElement>('[data-commit-message]')?.focus();
        return true;
      }
      case '/': {
        e.preventDefault();
        let input = lastRegion?.querySelector<HTMLElement>('[data-region-filter]') ?? null;
        if (!input) {
          // No filter in the current panel: filter branches in the side panel.
          panels.setRightTab('branches');
          panels.setCollapsed('sidebar', false);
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

  function onKeydown(e: KeyboardEvent) {
    if (restoreFocus(e)) return;
    if (handleTabNav(e)) return;
    if (handleRegionNav(e)) return;
    const commandId = keybindings.resolve(e);
    const run = commandId && !yieldToText(commandId) ? actions[commandId] : undefined;
    if (run) {
      e.preventDefault();
      run();
      return;
    }
    void handleSingleKey(e);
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
  <div class="titlebar" data-tauri-drag-region>
    {#if tabs.active && !showHome}
      <RepoHeader
        tab={tabs.active}
        onOpenProject={openProject}
        onHome={() => (panels.singlePanel ? void jumpToPanel('projects') : (showHome = true))}
      />
    {:else}
      <span class="title" data-tauri-drag-region>Commitment</span>
    {/if}
    <div class="titlebar-actions">
      {#if panels.singlePanel && tabs.active && !showHome}
        {@const hasForge = useRepo(tabs.active.path).hasForge}
        <div class="panel-switch" role="group" aria-label="Panel">
          {#each FOCUS_PANELS.filter((p) => p.id !== 'prs' || hasForge) as p (p.id)}
            <button
              class="panel-btn"
              class:active={panels.panel === p.id}
              aria-pressed={panels.panel === p.id}
              title="{p.label} ({p.key.toUpperCase()})"
              onclick={() => jumpToPanel(p.id)}
            >
              <span class="panel-key">{p.key.toUpperCase()}</span>
              {#if panels.panel === p.id}<span class="panel-label">{p.label}</span>{/if}
            </button>
          {/each}
        </div>
      {/if}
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
    onfocusin={onWorkspaceFocusin}
    onfocusout={onWorkspaceFocusout}
    class="workspace"
    style="--rail-width: {panels.widths.rail}px; --sidebar-width: {panels.widths
      .sidebar}px; --changes-width: {panels.widths.changes}px;"
  >
    {#if showHome || !tabs.active}
      <ProjectsHome
        onOpen={openProject}
        onAddRepo={handleOpenRepo}
        onNewRepo={handleInitRepo}
        onClone={() => (cloneOpen = true)}
      />
    {:else}
      {@const single = panels.singlePanel ? panels.panel : null}
      {#if single === 'projects'}
        <!-- Single panel mode: the full Projects page (folders, its buttons),
             with a detail card per project. -->
        <ProjectsHome
          detailed
          activePath={tabs.active.path}
          onOpen={openProject}
          onAddRepo={handleOpenRepo}
          onNewRepo={handleInitRepo}
          onClone={() => (cloneOpen = true)}
          onActivate={() => jumpToPanel('split')}
        />
      {:else if !single}
        <ProjectsRail
          activePath={tabs.active.path}
          onOpen={openProject}
          onHome={() => (showHome = true)}
        />
      {/if}
      <!-- Kept mounted (just hidden) while the projects panel fills the
           window, so the repo's dialogs and list state carry on. -->
      <div class="repo-region" class:gone={single === 'projects'} inert={single === 'projects'}>
        {#key tabs.active.id}
          <RepoView tab={tabs.active} />
        {/key}
      </div>
    {/if}
  </main>

  <StatusRow
    repo={tabs.active && !showHome ? useRepo(tabs.active.path) : null}
    projectCount={projects.projects.length}
  />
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

  .panel-switch {
    display: flex;
    align-items: center;
    gap: 2px;
    margin-right: var(--spacing-2);
  }
  .panel-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 24px;
    padding: 0 6px;
    border-radius: var(--radius-sm);
    font-size: var(--font-size-xs);
    color: var(--color-text-muted);
  }
  .panel-btn:hover {
    background: var(--color-bg-hover);
    color: var(--color-text-primary);
  }
  .panel-btn.active {
    background: var(--color-bg-active);
    color: var(--color-text-primary);
  }
  .panel-key {
    font-family: var(--font-family-mono);
    font-weight: var(--font-weight-semibold);
  }
  .panel-label {
    font-weight: var(--font-weight-medium);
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
  .repo-region.gone {
    display: none;
  }
</style>
