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
  import SegmentedControl from '$lib/components/ui/SegmentedControl.svelte';
  import PanelResizer from '$lib/components/ui/PanelResizer.svelte';
  import GearIcon from '$lib/components/icons/GearIcon.svelte';
  import SidebarLeftIcon from '$lib/components/icons/SidebarLeftIcon.svelte';
  import SidebarRightIcon from '$lib/components/icons/SidebarRightIcon.svelte';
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
      <div class="view-tabs">
        <button
          class="tool-btn icon"
          class:active={panels.collapsed.sidebar}
          title={panels.collapsed.sidebar ? 'Show sidebar' : 'Hide sidebar'}
          aria-label={panels.collapsed.sidebar ? 'Show sidebar' : 'Hide sidebar'}
          aria-pressed={panels.collapsed.sidebar}
          onclick={() => panels.toggleCollapsed('sidebar')}
        >
          <SidebarLeftIcon />
        </button>
        <SegmentedControl
          value={repo.view}
          onchange={(v) => repo.setView(v as ViewMode)}
          options={[
            { value: 'changes', label: 'Changes' },
            { value: 'history', label: 'History' },
          ]}
        />
        <span class="tabs-spacer"></span>
        {#if repo.view === 'changes'}
          <button
            class="tool-btn icon"
            class:active={panels.collapsed.changes}
            title={panels.collapsed.changes ? 'Show file list' : 'Hide file list'}
            aria-label={panels.collapsed.changes ? 'Show file list' : 'Hide file list'}
            aria-pressed={panels.collapsed.changes}
            onclick={() => panels.toggleCollapsed('changes')}
          >
            <SidebarLeftIcon />
          </button>
        {/if}
        {#if repo.hasForge}
          <button
            class="tool-btn icon"
            class:active={panels.collapsed.pr}
            title={panels.collapsed.pr ? 'Show PR panel' : 'Hide PR panel'}
            aria-label={panels.collapsed.pr ? 'Show PR panel' : 'Hide PR panel'}
            aria-pressed={panels.collapsed.pr}
            onclick={() => panels.toggleCollapsed('pr')}
          >
            <SidebarRightIcon />
          </button>
        {/if}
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
          onclick={() => (repo.settingsOpen = true)}><GearIcon width={15} height={15} /></button
        >
      </div>

      {#if repo.view === 'changes'}
        <div class="split">
          <div
            class="changes-col"
            class:collapsed={panels.collapsed.changes}
            class:no-anim={panels.dragging}
          >
            <ChangesView {repo} />
            {#if !panels.collapsed.changes}
              <PanelResizer panel="changes" edge="right" label="Resize file list" />
            {/if}
          </div>
          <div class="diff-col">
            <div class="diff-toolbar">
              <SegmentedControl
                value={repo.diffView}
                onchange={(v) => (repo.diffView = v as 'unified' | 'split')}
                options={[
                  { value: 'unified', label: 'Unified' },
                  { value: 'split', label: 'Split' },
                ]}
              />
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
  .view-tabs button {
    padding: var(--spacing-1) var(--spacing-3);
    border-radius: var(--radius-sm);
    font-size: var(--font-size-sm);
    color: var(--color-text-muted);
  }

  .tabs-spacer {
    flex: 1;
  }

  .tool-btn {
    display: inline-flex;
    align-items: center;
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
  .tool-btn.icon {
    padding: var(--spacing-1);
  }
  /* Highlighted while its panel is collapsed, so the toggle reads as "off". */
  .tool-btn.icon.active {
    background: var(--color-accent-subtle);
    color: var(--color-accent);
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

  .diff-toolbar {
    display: flex;
    align-items: center;
    padding: var(--spacing-1) var(--spacing-2);
    background: var(--color-bg-secondary);
    border-bottom: 1px solid var(--color-border);
  }

  .diff-body {
    flex: 1;
    min-height: 0;
  }
</style>
