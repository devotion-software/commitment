<script lang="ts">
  import type { RepoTab } from '$lib/types';
  import { useRepo } from '$lib/stores/repo.svelte';
  import ChangesView from './ChangesView.svelte';
  import DiffViewer from './DiffViewer.svelte';
  import type { DiffViewerActions } from '$lib/types';
  import HistoryView from './HistoryView.svelte';
  import ConflictView from './ConflictView.svelte';
  import StatusBar from './StatusBar.svelte';
  import RightPanel from './RightPanel.svelte';
  import BisectBar from './BisectBar.svelte';
  import RepoSettingsDialog from './RepoSettingsDialog.svelte';
  import BisectDialog from './BisectDialog.svelte';
  import AddRemoteDialog from './AddRemoteDialog.svelte';
  import BranchCompareDialog from './BranchCompareDialog.svelte';
  import CommitDialog from './CommitDialog.svelte';
  import PanelResizer from '$lib/components/ui/PanelResizer.svelte';
  import { usePanels } from '$lib/stores/panels.svelte';
  import { usePreferences } from '$lib/stores/preferences.svelte';
  import { focusRegionEntry } from '$lib/util/listNav';
  import { tick, untrack } from 'svelte';

  let { tab }: { tab: RepoTab } = $props();

  const panels = usePanels();
  const prefs = usePreferences();

  // One store per repo path; re-derives when the active tab changes.
  const repo = $derived(useRepo(tab.path));

  // Load once when the repo is first shown. Gated on `loadedOnce` (not on
  // `status === null`) so a persistent load failure doesn't retry in a loop.
  $effect(() => {
    if (!repo.loadedOnce && !repo.loading) {
      repo.refresh();
    }
  });

  // Single panel mode: one of the jumpable panels fills the workspace. The
  // repo-level panels (projects) are handled by the page; here we decide which
  // of the center columns / right panel show.
  const single = $derived(panels.singlePanel ? panels.panel : null);
  const showCenter = $derived(!single || ['files', 'diff', 'split', 'history'].includes(single));
  const showFiles = $derived(!single || single !== 'diff');
  const showDiff = $derived(!single || single !== 'files');
  const showRight = $derived(!single || single === 'branches' || single === 'prs');
  const rightTab = $derived(single === 'branches' || single === 'prs' ? single : null);

  // Single panel mode: History is its own panel, so switching the view by
  // other means (the header's Changes / History control, ⌘1 / ⌘2, the palette)
  // moves to the matching panel. Only the view is tracked here.
  // On first show (app start, or switching to this tab) the remembered panel
  // wins instead: a History panel brings up this repo's history.
  let syncedOnce = false;
  $effect(() => {
    const view = repo.view;
    untrack(() => {
      const first = !syncedOnce;
      syncedOnce = true;
      if (!panels.singlePanel) return;
      if (first && panels.panel === 'history' && view !== 'history') {
        repo.setView('history');
      } else if (view === 'history' && ['files', 'diff', 'split'].includes(panels.panel)) {
        panels.showPanel('history');
      } else if (view === 'changes' && panels.panel === 'history') {
        panels.showPanel('split');
      }
    });
  });

  // Single panel mode, file list only: choosing a file opens its diff.
  let viewEl = $state<HTMLDivElement>();
  async function openFileDiff() {
    panels.showPanel('diff');
    await tick();
    const region = viewEl?.querySelector<HTMLElement>('[data-focus-region="diff"]');
    if (region) focusRegionEntry(region);
  }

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

<!-- Changes/history sit in the middle; the tabbed right panel (branches, pull
     requests) is on the right, so the main work area is centred. -->
<div class="repo-view" bind:this={viewEl}>
  {#if showCenter}
    <div class="center">
      <BisectBar {repo} />
      {#if repo.inConflict}
        <div class="split"><ConflictView {repo} /></div>
      {:else if repo.view === 'changes'}
        <div class="split">
          {#if showFiles}
            <div
              class="changes-col"
              class:collapsed={!single && panels.collapsed.changes}
              class:fill={single === 'files'}
              class:no-anim={panels.dragging}
              data-focus-region="changes"
            >
              <ChangesView {repo} onOpenFile={single === 'files' ? openFileDiff : undefined} />
              {#if !single && !panels.collapsed.changes}
                <PanelResizer panel="changes" edge="right" label="Resize file list" />
              {/if}
            </div>
          {/if}
          {#if showDiff}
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
          {/if}
        </div>
      {:else}
        <div class="split"><HistoryView {repo} /></div>
      {/if}
      {#if !prefs.current.showStatusBar}
        <!-- With the bottom status bar hidden, conflicts and errors still need
           somewhere to show: a slim strip at the foot of the center panel. -->
        <StatusBar {repo} />
      {/if}
    </div>
  {/if}
  {#if showRight}
    <RightPanel {repo} fill={rightTab} />
  {/if}
</div>

<RepoSettingsDialog {repo} bind:open={repo.settingsOpen} />
<BisectDialog {repo} bind:open={repo.bisectDialogOpen} />
<AddRemoteDialog {repo} bind:open={repo.addRemoteOpen} />
<BranchCompareDialog {repo} />
<CommitDialog {repo} />

<style>
  .repo-view {
    display: flex;
    flex: 1;
    height: 100%;
    min-width: 0;
    min-height: 0;
    /* Gap between the center and right floating panels. */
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
    -webkit-backdrop-filter: var(--glass-blur);
    backdrop-filter: var(--glass-blur);
    opacity: var(--panel-opacity);
    overflow: hidden;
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
    overflow: hidden;
    /* Divides the file list from the diff. */
    border-right: 1px solid var(--color-border);
    transition: width var(--transition-panel);
  }
  .changes-col.collapsed {
    width: 0;
    border-right-width: 0;
  }
  /* Single panel mode, file list only: it takes the whole width. */
  .changes-col.fill {
    flex: 1;
    width: auto;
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
