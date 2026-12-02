<script lang="ts">
  import type { RepoTab } from '$lib/types';
  import { useRepo } from '$lib/stores/repo.svelte';
  import ChangesView from './ChangesView.svelte';
  import DiffViewer from './DiffViewer.svelte';
  import type { DiffViewerActions } from '$lib/types';
  import HistoryView from './HistoryView.svelte';
  import ConflictView from './ConflictView.svelte';
  import StatusBar from './StatusBar.svelte';
  import Sidebar from './Sidebar.svelte';
  import PrPanel from './PrPanel.svelte';
  import BisectBar from './BisectBar.svelte';
  import RepoSettingsDialog from './RepoSettingsDialog.svelte';
  import BisectDialog from './BisectDialog.svelte';
  import AddRemoteDialog from './AddRemoteDialog.svelte';
  import BranchCompareDialog from './BranchCompareDialog.svelte';
  import CommitDialog from './CommitDialog.svelte';
  import PanelResizer from '$lib/components/ui/PanelResizer.svelte';
  import { usePanels } from '$lib/stores/panels.svelte';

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

  // History needs the commit graph, however the view was reached (⌘2, the
  // sidebar, or a repository opening on History by default).
  $effect(() => {
    if (repo.view === 'history' && repo.loadedOnce && repo.graph === null && !repo.graphLoading) {
      repo.loadGraph();
    }
  });

  // ⌘I: the details panel on the right of the view (the diff in Changes).
  const showDiff = $derived(panels.details);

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

<!-- The current view (⌘1–⌘5) fills the area right of the views sidebar. -->
<div class="repo-view">
  <div class="center">
    <BisectBar {repo} />
    {#if repo.inConflict}
      <div class="split"><ConflictView {repo} /></div>
    {:else if repo.view === 'changes'}
      <div class="split">
        <div
          class="changes-col"
          class:collapsed={showDiff && panels.collapsed.changes}
          class:fill={!showDiff}
          class:no-anim={panels.dragging}
          data-focus-region="changes"
        >
          <ChangesView {repo} />
          {#if showDiff && !panels.collapsed.changes}
            <PanelResizer panel="changes" edge="right" label="Resize file list" />
          {/if}
        </div>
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
    {:else if repo.view === 'history'}
      <div class="split"><HistoryView {repo} /></div>
    {:else if repo.view === 'branches'}
      <div class="split"><Sidebar {repo} detailed section="branches" /></div>
    {:else if repo.view === 'stashes'}
      <div class="split"><Sidebar {repo} section="stashes" /></div>
    {:else if repo.view === 'prs'}
      <div class="split" data-focus-region="pr">
        {#if repo.hasForge}
          <PrPanel {repo} />
        {:else}
          <p class="empty-view">
            No pull requests here: this repository has no GitHub, GitLab or Bitbucket remote.
          </p>
        {/if}
      </div>
    {/if}
    <!-- Conflicts and the last error show in a slim strip at the foot of the
         view (only while there is one). -->
    <StatusBar {repo} />
  </div>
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
  }

  .empty-view {
    padding: var(--spacing-4);
    font-size: var(--font-size-sm);
    color: var(--color-text-faint);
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
  /* Details hidden: the file list takes the whole width. */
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
