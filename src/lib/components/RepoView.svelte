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
  import AddRemoteDialog from './AddRemoteDialog.svelte';
  import BranchCompareDialog from './BranchCompareDialog.svelte';
  import SegmentedControl from '$lib/components/ui/SegmentedControl.svelte';
  import PanelResizer from '$lib/components/ui/PanelResizer.svelte';
  import { usePanels } from '$lib/stores/panels.svelte';
  import type { ViewMode } from '$lib/stores/repo.svelte';

  let { tab }: { tab: RepoTab } = $props();

  const panels = usePanels();

  // One store per repo path; re-derives when the active tab changes.
  const repo = $derived(useRepo(tab.path));

  // Load once when the repo is first shown. Gated on `loadedOnce` (not on
  // `status === null`) so a persistent load failure doesn't retry in a loop.
  $effect(() => {
    if (!repo.loadedOnce && !repo.loading) {
      repo.refresh();
    }
  });

  // GitHub Desktop-style per-line staging for the currently-selected file. The
  // viewer sends the full desired selection; the backend rebuilds the index.
  const diffActions = $derived.by<DiffViewerActions | null>(() => {
    const sel = repo.selection;
    if (!sel) return null;
    const file = sel.file;
    return {
      setStaged: (selections) => repo.setStagedLines(file, selections),
      discardLines: (selections) => repo.discardSelectedLines(file, selections),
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
      <div class="view-tabs">
        <SegmentedControl
          value={repo.view}
          onchange={(v) => repo.setView(v as ViewMode)}
          options={[
            { value: 'changes', label: 'Changes' },
            { value: 'history', label: 'History' },
          ]}
        />
        <span class="tabs-spacer"></span>
        {#if repo.hasForge}
          <!-- The PR panel starts hidden; this shows how many PRs are open
               and opens/closes the panel. -->
          <button
            class="pr-toggle"
            class:active={!panels.collapsed.pr}
            title={panels.collapsed.pr ? 'Show pull requests' : 'Hide pull requests'}
            aria-pressed={!panels.collapsed.pr}
            onclick={() => panels.toggleCollapsed('pr')}
          >
            Pull requests
            {#if repo.pullRequests.length > 0}
              <span class="pr-count">{repo.pullRequests.length}</span>
            {/if}
          </button>
        {/if}
      </div>

      {#if repo.view === 'changes'}
        <div class="split">
          <div
            class="changes-col"
            class:collapsed={panels.collapsed.changes}
            class:no-anim={panels.dragging}
            data-focus-region="changes"
          >
            <ChangesView {repo} />
            {#if !panels.collapsed.changes}
              <PanelResizer panel="changes" edge="right" label="Resize file list" />
            {/if}
          </div>
          <div class="diff-col" data-focus-region="diff">
            <div class="diff-body">
              <DiffViewer
                diff={repo.diff}
                view={repo.diffView}
                actions={diffActions}
                busy={repo.busy}
              />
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
<AddRemoteDialog {repo} bind:open={repo.addRemoteOpen} />
<BranchCompareDialog {repo} />

<style>
  .repo-view {
    display: flex;
    flex: 1;
    height: 100%;
    min-width: 0;
    min-height: 0;
    /* Gaps between the sidebar / center / PR floating panels. */
    gap: var(--panel-spacing);
  }

  .center {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-width: 0;
    /* Floating panel. */
    background: var(--color-bg-primary);
    border: 1px solid var(--color-border);
    border-radius: var(--panel-radius);
    opacity: var(--panel-opacity);
    overflow: hidden;
  }

  .view-tabs {
    display: flex;
    align-items: center;
    gap: var(--spacing-1);
    padding: var(--spacing-1) var(--spacing-2);
    background: var(--color-bg-secondary);
    border-bottom: 1px solid var(--color-border);
  }

  .tabs-spacer {
    flex: 1;
  }

  .pr-toggle {
    display: inline-flex;
    align-items: center;
    gap: var(--spacing-1);
    height: 24px;
    padding: 0 var(--spacing-2);
    border-radius: var(--radius-sm);
    font-size: var(--font-size-sm);
    color: var(--color-text-muted);
  }
  .pr-toggle:hover {
    background: var(--color-bg-hover);
    color: var(--color-text-primary);
  }
  .pr-toggle.active {
    color: var(--color-text-primary);
  }
  .pr-count {
    min-width: 18px;
    padding: 0 5px;
    border-radius: 9px;
    background: var(--color-accent-subtle);
    color: var(--color-accent);
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
    text-align: center;
  }

  .split {
    display: flex;
    flex: 1;
    min-height: 0;
  }

  .changes-col {
    position: relative;
    width: var(--changes-width, 320px);
    flex-shrink: 0;
    border-right: 1px solid var(--color-border);
    overflow: hidden;
    transition: width var(--transition-md) ease;
  }
  .changes-col.collapsed {
    width: 0;
    border-right-width: 0;
  }
  .changes-col.no-anim {
    transition: none;
  }

  .diff-col {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }

  .diff-body {
    flex: 1;
    min-height: 0;
  }
</style>
