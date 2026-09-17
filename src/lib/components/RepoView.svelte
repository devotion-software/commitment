<script lang="ts">
  import type { RepoTab } from '$lib/types';
  import { useRepo } from '$lib/stores/repo.svelte';
  import Sidebar from './Sidebar.svelte';
  import ChangesView from './ChangesView.svelte';
  import DiffViewer from './DiffViewer.svelte';
  import type { DiffViewerActions } from '$lib/types';
  import HistoryView from './HistoryView.svelte';
  import ConflictView from './ConflictView.svelte';
  import StatusBar from './StatusBar.svelte';
  import BisectBar from './BisectBar.svelte';
  import PrPanel from './PrPanel.svelte';
  import RepoSettingsDialog from './RepoSettingsDialog.svelte';
  import BisectDialog from './BisectDialog.svelte';
  import BranchCompareDialog from './BranchCompareDialog.svelte';

  let { tab }: { tab: RepoTab } = $props();

  // One store per repo path; re-derives when the active tab changes.
  const repo = $derived(useRepo(tab.path));

  // Load once when the repo is first shown. Gated on `loadedOnce` (not on
  // `status === null`) so a persistent load failure doesn't retry in a loop.
  $effect(() => {
    if (!repo.loadedOnce && !repo.loading) {
      repo.refresh();
    }
  });

  // Build the hunk/line actions for the currently-selected file & side.
  const diffActions = $derived.by<DiffViewerActions | null>(() => {
    const sel = repo.selection;
    if (!sel) return null;
    const file = sel.file;
    if (sel.staged) {
      return {
        side: 'staged',
        onHunk: (h) => repo.unstageHunk(file, h),
        onLines: (h, lines) => repo.unstageLines(file, h, lines),
      };
    }
    return {
      side: 'unstaged',
      onHunk: (h) => repo.stageHunk(file, h),
      onLines: (h, lines) => repo.stageLines(file, h, lines),
      onDiscardHunk: (h) => repo.discardHunk(file, h),
      onDiscardLines: (h, lines) => repo.discardLines(file, h, lines),
    };
  });
</script>

<div class="repo-view">
  <Sidebar {repo} />
  <div class="center">
    <BisectBar {repo} />
    {#if repo.inConflict}
      <div class="split"><ConflictView {repo} /></div>
    {:else}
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
        <span class="tabs-spacer"></span>
        <button
          class="tool-btn"
          title="Start bisect"
          disabled={repo.bisect.inProgress}
          onclick={() => (repo.bisectDialogOpen = true)}>Bisect</button
        >
        <button
          class="tool-btn"
          title="Repository settings (signing, LFS)"
          aria-label="Repository settings"
          onclick={() => (repo.settingsOpen = true)}>⚙</button
        >
      </div>

      {#if repo.view === 'changes'}
        <div class="split">
          <div class="changes-col"><ChangesView {repo} /></div>
          <div class="diff-col">
            <div class="diff-toolbar">
              <div class="mode-toggle" role="group" aria-label="Diff layout">
                <button
                  class:active={repo.diffView === 'unified'}
                  onclick={() => (repo.diffView = 'unified')}>Unified</button
                >
                <button
                  class:active={repo.diffView === 'split'}
                  onclick={() => (repo.diffView = 'split')}>Split</button
                >
              </div>
            </div>
            <div class="diff-body">
              <DiffViewer diff={repo.diff} view={repo.diffView} actions={diffActions} />
            </div>
          </div>
        </div>
      {:else}
        <div class="split"><HistoryView {repo} /></div>
      {/if}
    {/if}
    <StatusBar {repo} />
  </div>
  {#if repo.hasForge}
    <PrPanel {repo} />
  {/if}
</div>

<RepoSettingsDialog {repo} bind:open={repo.settingsOpen} />
<BisectDialog {repo} bind:open={repo.bisectDialogOpen} />
<BranchCompareDialog {repo} />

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

  .tabs-spacer {
    flex: 1;
  }

  .tool-btn {
    padding: var(--spacing-1) var(--spacing-2);
    border-radius: var(--radius-sm);
    font-size: var(--font-size-sm);
    color: var(--color-text-muted);
  }
  .tool-btn:hover:not(:disabled) {
    background: var(--color-bg-hover);
    color: var(--color-text-primary);
  }
  .tool-btn:disabled {
    opacity: 0.4;
    cursor: not-allowed;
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
    display: flex;
    flex-direction: column;
  }

  .diff-toolbar {
    display: flex;
    align-items: center;
    padding: var(--spacing-1) var(--spacing-2);
    background: var(--color-bg-secondary);
    border-bottom: 1px solid var(--color-border);
  }

  .mode-toggle {
    display: flex;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-sm);
    overflow: hidden;
  }
  .mode-toggle button {
    padding: 1px var(--spacing-2);
    font-size: var(--font-size-xs);
    color: var(--color-text-muted);
  }
  .mode-toggle button.active {
    background: var(--color-accent);
    color: var(--color-text-on-accent);
  }

  .diff-body {
    flex: 1;
    min-height: 0;
  }
</style>
