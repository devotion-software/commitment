<script lang="ts">
  import type { RepoTab } from '$lib/types';
  import { useRepo } from '$lib/stores/repo.svelte';
  import Sidebar from './Sidebar.svelte';
  import ChangesView from './ChangesView.svelte';
  import DiffViewer from './DiffViewer.svelte';
  import HistoryView from './HistoryView.svelte';
  import StatusBar from './StatusBar.svelte';

  let { tab }: { tab: RepoTab } = $props();

  // One store per repo path; re-derives when the active tab changes.
  const repo = $derived(useRepo(tab.path));

  // Load on first mount / whenever the repo changes and has no data yet.
  $effect(() => {
    if (repo.status === null && !repo.loading) {
      repo.refresh();
    }
  });
</script>

<div class="repo-view">
  <Sidebar {repo} />
  <div class="center">
    <div class="view-tabs" role="tablist" aria-label="Repository view">
      <button
        role="tab"
        aria-selected={repo.view === 'changes'}
        class:active={repo.view === 'changes'}
        onclick={() => repo.setView('changes')}
      >
        Changes
      </button>
      <button
        role="tab"
        aria-selected={repo.view === 'history'}
        class:active={repo.view === 'history'}
        onclick={() => repo.setView('history')}
      >
        History
      </button>
    </div>

    {#if repo.view === 'changes'}
      <div class="split">
        <div class="changes-col"><ChangesView {repo} /></div>
        <div class="diff-col"><DiffViewer diff={repo.diff} /></div>
      </div>
    {:else}
      <div class="split"><HistoryView {repo} /></div>
    {/if}
    <StatusBar {repo} />
  </div>
</div>

<style>
  .repo-view {
    display: flex;
    height: 100%;
    min-height: 0;
  }

  .center {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-width: 0;
  }

  .view-tabs {
    display: flex;
    gap: var(--spacing-1);
    padding: var(--spacing-1) var(--spacing-2);
    background: var(--color-bg-secondary);
    border-bottom: 1px solid var(--color-border);
  }
  .view-tabs button {
    padding: var(--spacing-1) var(--spacing-3);
    border-radius: var(--radius-sm);
    font-size: var(--font-size-sm);
    color: var(--color-text-muted);
  }
  .view-tabs button.active {
    background: var(--color-bg-active);
    color: var(--color-text-primary);
    font-weight: var(--font-weight-medium);
  }

  .split {
    display: flex;
    flex: 1;
    min-height: 0;
  }

  .changes-col {
    width: 320px;
    min-width: 240px;
    border-right: 1px solid var(--color-border);
  }

  .diff-col {
    flex: 1;
    min-width: 0;
  }
</style>
