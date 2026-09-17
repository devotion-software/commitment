<script lang="ts">
  import { onMount } from 'svelte';
  import { listen } from '@tauri-apps/api/event';
  import TabBar from '$lib/components/TabBar.svelte';
  import RepoView from '$lib/components/RepoView.svelte';
  import CommandPalette from '$lib/components/CommandPalette.svelte';
  import AccountsDialog from '$lib/components/AccountsDialog.svelte';
  import KeybindingsDialog from '$lib/components/KeybindingsDialog.svelte';
  import { useTabs } from '$lib/stores/tabs.svelte';
  import { useTheme } from '$lib/stores/theme.svelte';
  import { useKeybindings } from '$lib/stores/keybindings.svelte';
  import { displayChord } from '$lib/keybindings/keymap';
  import { disposeRepo, refreshRepoIfOpen, useRepo } from '$lib/stores/repo.svelte';
  import { openRepoDialog, openRepo, initRepo, closeRepo } from '$lib/commands/repo';
  import { loadSession, saveSession } from '$lib/commands/config';
  import { searchCommits, listTreeFiles } from '$lib/commands/git';
  import { checkForUpdates } from '$lib/commands/updater';
  import { buildItems } from '$lib/palette/registry';
  import type { AppError } from '$lib/types';

  const tabs = useTabs();
  const theme = useTheme();
  const keybindings = useKeybindings();

  let openError = $state<string | null>(null);
  let paletteOpen = $state(false);
  let accountsOpen = $state(false);
  let keybindingsOpen = $state(false);
  let restored = $state(false);
  let updateBanner = $state<string | null>(null);
  let updateInstall = $state<(() => Promise<void>) | null>(null);

  async function handleCheckUpdates() {
    updateBanner = 'Checking for updates…';
    updateInstall = null;
    const result = await checkForUpdates();
    if (result.status === 'upToDate') updateBanner = 'You are on the latest version.';
    else if (result.status === 'error') updateBanner = `Update check failed: ${result.message}`;
    else {
      updateBanner = `Version ${result.version} is available.`;
      updateInstall = result.install;
    }
  }

  async function handleOpenRepo() {
    openError = null;
    const picked = await openRepoDialog();
    if (!picked) return;
    try {
      // Validate + canonicalise via the backend before opening a tab.
      const canonical = await openRepo(picked);
      tabs.open(canonical);
    } catch (e) {
      openError = (e as AppError)?.message ?? String(e);
    }
  }

  async function handleInitRepo() {
    openError = null;
    const picked = await openRepoDialog();
    if (!picked) return;
    try {
      const canonical = await initRepo(picked);
      tabs.open(canonical);
    } catch (e) {
      openError = (e as AppError)?.message ?? String(e);
    }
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
      onManageAccounts: () => (accountsOpen = true),
      onEditKeybindings: () => (keybindingsOpen = true),
      chordFor: (id) => displayChord(keybindings.chordFor(id)),
    });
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
      // Load user custom themes (best-effort).
      theme.loadCustomThemes();
      // Restore the previous session: re-register each repo in the backend
      // (which also starts its file watcher), dropping any that no longer exist.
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
      restored = true;

      unlistenChanged = await listen<string>('repo-changed', (e) => {
        refreshRepoIfOpen(e.payload);
      });
      unlistenActivity = await listen<string>('forge-activity', (e) => {
        // Background monitoring saw PR/CI activity — refresh that repo's PRs.
        const tab = tabs.tabs.find((t) => t.path === e.payload);
        if (tab) useRepo(tab.path).loadPullRequests();
      });
      unlistenMenu = await listen<string>('menu', (e) => {
        if (e.payload === 'open-repo') handleOpenRepo();
        else if (e.payload === 'init-repo') handleInitRepo();
        else if (e.payload === 'command-palette') paletteOpen = true;
        else if (e.payload === 'settings') accountsOpen = true;
        else if (e.payload === 'check-updates') handleCheckUpdates();
      });
    })();

    return () => {
      unlistenChanged?.();
      unlistenMenu?.();
      unlistenActivity?.();
    };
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
    'manage-accounts': () => (accountsOpen = true),
    'cycle-theme': () => theme.cycle(),
    'next-tab': () => tabs.selectRelative(1),
    'prev-tab': () => tabs.selectRelative(-1),
    'close-tab': () => {
      if (tabs.activeId) handleCloseTab(tabs.activeId);
    },
    'show-changes': () => tabs.active && useRepo(tabs.active.path).setView('changes'),
    'show-history': () => tabs.active && useRepo(tabs.active.path).setView('history'),
    refresh: () => tabs.active && useRepo(tabs.active.path).refresh(),
  };

  function onKeydown(e: KeyboardEvent) {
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
<AccountsDialog bind:open={accountsOpen} />
<KeybindingsDialog bind:open={keybindingsOpen} />

<div class="app">
  <div class="titlebar" data-tauri-drag-region>
    <span class="title" data-tauri-drag-region>Commitment</span>
    <div class="titlebar-actions">
      <select
        class="theme-select"
        aria-label="Theme"
        value={theme.current}
        onchange={(e) => theme.set(e.currentTarget.value)}
      >
        <optgroup label="Built-in">
          {#each theme.builtins as name (name)}
            <option value={name}>{name}</option>
          {/each}
        </optgroup>
        {#if theme.customThemes.length > 0}
          <optgroup label="Custom">
            {#each theme.customThemes as t (t.name)}
              <option value={t.name}>{t.name}</option>
            {/each}
          </optgroup>
        {/if}
      </select>
      <button
        class="ghost-btn"
        title="Keyboard shortcuts"
        aria-label="Keyboard shortcuts"
        onclick={() => (keybindingsOpen = true)}
      >
        ⌨
      </button>
      <button
        class="ghost-btn"
        title="Accounts & SSH keys"
        aria-label="Accounts and SSH keys"
        onclick={() => (accountsOpen = true)}
      >
        ⚿
      </button>
    </div>
  </div>

  <TabBar {tabs} onOpenRepo={handleOpenRepo} onCloseTab={handleCloseTab} />

  {#if openError}
    <div class="banner" role="alert">
      {openError}
      <button class="banner-close" aria-label="Dismiss" onclick={() => (openError = null)}>×</button
      >
    </div>
  {/if}

  {#if updateBanner}
    <div class="banner update" role="status">
      {updateBanner}
      {#if updateInstall}
        <button class="update-install" onclick={() => updateInstall?.()}
          >Install &amp; restart</button
        >
      {/if}
      <button class="banner-close" aria-label="Dismiss" onclick={() => (updateBanner = null)}
        >×</button
      >
    </div>
  {/if}

  <main class="workspace">
    {#if tabs.active}
      {#key tabs.active.id}
        <RepoView tab={tabs.active} />
      {/key}
    {:else}
      <section class="empty-state">
        <h1>Commitment</h1>
        <p>A keyboard-first Git client.</p>
        <div class="empty-actions">
          <button class="primary-btn" onclick={handleOpenRepo}>Open a repository…</button>
          <button class="ghost-btn-lg" onclick={handleInitRepo}>Create a new repository…</button>
        </div>
        <p class="kbd-hint">
          <kbd>⌘O</kbd> to open · <kbd>⌘⌥←/→</kbd> to switch · <kbd>⌘W</kbd> to close
        </p>
      </section>
    {/if}
  </main>
</div>

<style>
  .app {
    display: flex;
    flex-direction: column;
    height: 100vh;
    background: var(--color-bg-opaque);
  }

  .titlebar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    height: var(--titlebar-height);
    padding: 0 var(--spacing-3) 0 88px; /* leave room for macOS traffic lights */
    background: var(--color-bg-secondary);
    border-bottom: 1px solid var(--color-border);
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

  .theme-select {
    height: 24px;
    padding: 0 var(--spacing-1);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-sm);
    background: var(--color-bg-primary);
    color: var(--color-text-secondary);
    font-size: var(--font-size-xs);
    text-transform: capitalize;
  }
  .theme-select:focus {
    outline: none;
    border-color: var(--color-accent);
  }

  .ghost-btn {
    width: 26px;
    height: 26px;
    border-radius: var(--radius-sm);
    color: var(--color-text-muted);
  }
  .ghost-btn:hover {
    background: var(--color-bg-hover);
    color: var(--color-text-primary);
  }

  .banner {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    padding: var(--spacing-2) var(--spacing-3);
    background: var(--color-danger-subtle);
    color: var(--color-danger);
    font-size: var(--font-size-sm);
  }
  .banner.update {
    background: var(--color-accent-subtle);
    color: var(--color-accent);
  }
  .update-install {
    margin-left: auto;
    padding: 1px var(--spacing-3);
    background: var(--color-accent);
    color: var(--color-text-on-accent);
    border-radius: var(--radius-sm);
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-medium);
  }
  .banner.update .banner-close {
    margin-left: var(--spacing-1);
  }
  .banner-close {
    margin-left: auto;
    color: inherit;
  }

  .workspace {
    flex: 1;
    overflow: hidden;
    display: flex;
    min-height: 0;
  }

  .empty-state {
    margin: auto;
    text-align: center;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--spacing-3);
    padding: var(--spacing-8);
  }

  .empty-state h1 {
    font-size: 28px;
  }

  .empty-state p {
    color: var(--color-text-muted);
  }

  .primary-btn {
    padding: var(--spacing-2) var(--spacing-5);
    background: var(--color-accent);
    color: var(--color-text-on-accent);
    border-radius: var(--radius-md);
    font-weight: var(--font-weight-medium);
    transition: background var(--transition-fast);
  }
  .primary-btn:hover {
    background: var(--color-accent-hover);
  }
  .empty-actions {
    display: flex;
    gap: var(--spacing-2);
  }
  .ghost-btn-lg {
    padding: var(--spacing-2) var(--spacing-5);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-md);
    color: var(--color-text-secondary);
    font-weight: var(--font-weight-medium);
  }
  .ghost-btn-lg:hover {
    background: var(--color-bg-hover);
    color: var(--color-text-primary);
  }

  .kbd-hint {
    font-size: var(--font-size-sm);
  }

  kbd {
    padding: 1px 5px;
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-sm);
    background: var(--color-bg-tertiary);
    font-size: var(--font-size-xs);
  }
</style>
