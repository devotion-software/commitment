<script lang="ts">
  import TabBar from '$lib/components/TabBar.svelte';
  import RepoView from '$lib/components/RepoView.svelte';
  import { useTabs } from '$lib/stores/tabs.svelte';
  import { useTheme } from '$lib/stores/theme.svelte';
  import { disposeRepo } from '$lib/stores/repo.svelte';
  import { openRepoDialog, openRepo, closeRepo } from '$lib/commands/repo';
  import type { AppError } from '$lib/types';

  const tabs = useTabs();
  const theme = useTheme();

  let openError = $state<string | null>(null);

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

  function handleCloseTab(id: string) {
    const tab = tabs.tabs.find((t) => t.id === id);
    tabs.close(id);
    if (tab) {
      disposeRepo(tab.path);
      closeRepo(tab.path).catch(() => {});
    }
  }

  function onKeydown(e: KeyboardEvent) {
    const mod = e.metaKey || e.ctrlKey;
    if (mod && e.key === 'o') {
      e.preventDefault();
      handleOpenRepo();
    } else if (mod && e.altKey && e.key === 'ArrowRight') {
      e.preventDefault();
      tabs.selectRelative(1);
    } else if (mod && e.altKey && e.key === 'ArrowLeft') {
      e.preventDefault();
      tabs.selectRelative(-1);
    } else if (mod && e.key === 'w' && tabs.activeId) {
      e.preventDefault();
      handleCloseTab(tabs.activeId);
    }
  }
</script>

<svelte:window onkeydown={onKeydown} />

<div class="app">
  <div class="titlebar" data-tauri-drag-region>
    <span class="title" data-tauri-drag-region>Commitment</span>
    <div class="titlebar-actions">
      <button
        class="ghost-btn"
        title="Cycle theme (current: {theme.current})"
        aria-label="Cycle theme"
        onclick={() => theme.cycle()}
      >
        ◑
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

  <main class="workspace">
    {#if tabs.active}
      {#key tabs.active.id}
        <RepoView tab={tabs.active} />
      {/key}
    {:else}
      <section class="empty-state">
        <h1>Commitment</h1>
        <p>A keyboard-first Git client.</p>
        <button class="primary-btn" onclick={handleOpenRepo}>Open a repository…</button>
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
    gap: var(--spacing-1);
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
