<script lang="ts">
  import { panelSlide } from '$lib/util/motion';
  import type { RepoTab } from '$lib/types';
  import { useRepo } from '$lib/stores/repo.svelte';
  import ChangesView from './ChangesView.svelte';
  import ChecksView from './ChecksView.svelte';
  import DiffViewer from './DiffViewer.svelte';
  import CommitPeek from './changes/CommitPeek.svelte';
  import type { DiffViewerActions } from '$lib/types';
  import HistoryView from './HistoryView.svelte';
  import ConflictView from './ConflictView.svelte';
  import StatusBar from './StatusBar.svelte';
  import StashesView from './StashesView.svelte';
  import BranchesView from './BranchesView.svelte';
  import PullRequestsView from './PullRequestsView.svelte';
  import BisectBar from './BisectBar.svelte';
  import RepoSettingsDialog from './RepoSettingsDialog.svelte';
  import BisectDialog from './BisectDialog.svelte';
  import AddRemoteDialog from './AddRemoteDialog.svelte';
  import PublishRepoDialog from './PublishRepoDialog.svelte';
  import NewPullRequestDialog from './NewPullRequestDialog.svelte';
  import BranchCompareDialog from './BranchCompareDialog.svelte';
  import BlameDialog from './BlameDialog.svelte';
  import ReflogDialog from './ReflogDialog.svelte';
  import PanelResizer from '$lib/components/ui/PanelResizer.svelte';
  import { usePanels } from '$lib/stores/panels.svelte';
  import { useOpenWith } from '$lib/stores/openWith.svelte';
  import { useKeybindings } from '$lib/stores/keybindings.svelte';
  import NoForge from './NoForge.svelte';

  let {
    tab,
    onManageAccounts,
  }: {
    tab: RepoTab;
    /** Open Settings › Accounts (the commit composer's account menu). */
    onManageAccounts?: () => void;
  } = $props();

  const panels = usePanels();
  const openWith = useOpenWith();
  const kb = useKeybindings();

  // One store per repo path; re-derives when the active tab changes.
  const repo = $derived(useRepo(tab.path));

  // Load once when the repo is first shown. Gated on `loadedOnce` (not on
  // `status === null`) so a persistent load failure doesn't retry in a loop.
  $effect(() => {
    if (!repo.loadedOnce && !repo.loading) {
      repo.refresh();
    }
  });

  // History needs the commit graph, however the view was reached (H, the
  // sidebar, or a repository opening on History by default). Not again after
  // a failure: History shows it with Try again (or the next refresh retries).
  $effect(() => {
    if (
      repo.view === 'history' &&
      repo.loadedOnce &&
      repo.history.graph === null &&
      !repo.history.graphLoading &&
      !repo.history.graphError
    ) {
      repo.history.loadGraph();
    }
  });

  // ⌘I: the details panel on the right of the view (the diff in Changes).
  // With no files changed there's nothing to diff, so it stays hidden (the
  // ⌘I setting is kept and it returns once a file changes).
  const showDiff = $derived(
    panels.details && (!repo.nothingToDiff || !!repo.history.changesCommit),
  );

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

<!-- The current view (C H B S P) fills the area right of the views sidebar. -->
<div class="repo-view">
  <div class="center">
    <BisectBar {repo} />
    {#if repo.resolving}
      <div class="split"><ConflictView {repo} /></div>
    {:else if repo.view === 'changes'}
      <!-- The cards fill the middle; the diff is the details panel on the
           right (⌘I). Toggle File List hides the cards so the diff fills. -->
      {@const diffFills = showDiff && panels.collapsed.changes}
      <div class="split motion-rise" style="--diff-width: {panels.widths.diff}px">
        {#if !diffFills}
          <div class="changes-col" data-focus-region="changes">
            <ChangesView {repo} {onManageAccounts} />
          </div>
        {/if}
        {#if showDiff}
          <div
            class="diff-col"
            transition:panelSlide
            class:fill={diffFills}
            class:no-anim={panels.dragging}
            data-focus-region="diff"
          >
            {#if !diffFills}
              <PanelResizer panel="diff" edge="left" label="Resize diff panel" />
            {/if}
            <div class="diff-body">
              {#if repo.history.changesCommit && !repo.selection}
                <CommitPeek
                  {repo}
                  oid={repo.history.changesCommit}
                  onClose={() => panels.setDetails(false)}
                />
              {:else}
                <DiffViewer
                  diff={repo.diff}
                  repoPath={tab.path}
                  view={repo.diffView}
                  actions={diffActions}
                  busy={repo.busy}
                  onClose={() => panels.setDetails(false)}
                  onOpen={repo.selection
                    ? () => void repo.openInExternalEditor(repo.selection!.file)
                    : undefined}
                  openLabel={repo.selection ? openWith.label(repo.selection.file) : 'Open'}
                  openChord={kb.chordFor('open-file')}
                />
              {/if}
            </div>
          </div>
        {/if}
      </div>
    {:else if repo.view === 'history'}
      <div class="split motion-rise"><HistoryView {repo} /></div>
    {:else if repo.view === 'branches'}
      <div class="split motion-rise"><BranchesView {repo} /></div>
    {:else if repo.view === 'stashes'}
      <div class="split motion-rise"><StashesView {repo} /></div>
    {:else if repo.view === 'checks'}
      <div class="split motion-rise" data-focus-region="checks">
        {#if repo.hasForge}
          <ChecksView {repo} {onManageAccounts} />
        {:else}
          <NoForge {repo} what="checks" hosts="GitHub or GitLab" />
        {/if}
      </div>
    {:else if repo.view === 'prs'}
      <div class="split motion-rise" data-focus-region="pr">
        {#if repo.hasForge}
          <PullRequestsView {repo} {onManageAccounts} />
        {:else}
          <NoForge {repo} what="pull requests" hosts="GitHub, GitLab or Bitbucket" />
        {/if}
      </div>
    {/if}
    <!-- Conflicts show in a slim strip at the foot of the view (only while
         there are some); errors pop up as toasts. -->
    <StatusBar {repo} {onManageAccounts} />
  </div>
</div>

<RepoSettingsDialog {repo} bind:open={repo.settingsOpen} />
<BisectDialog {repo} bind:open={repo.bisectDialogOpen} />
<AddRemoteDialog {repo} bind:open={repo.addRemoteOpen} />
<PublishRepoDialog {repo} bind:open={repo.publishOpen} {onManageAccounts} />
<NewPullRequestDialog {repo} />
<BranchCompareDialog {repo} />
<BlameDialog {repo} />
<ReflogDialog {repo} />

<style>
  .repo-view {
    display: flex;
    flex: 1;
    height: 100%;
    min-width: 0;
    min-height: 0;
  }

  .center {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-width: 0;
    /* No panel around the view (SPEC §2): the cards sit straight on the
       window background and the details panel runs the full height. Left
       unpainted, so the Glassmorphism themes' aurora shows through (the flat
       themes' window background is their solid colour anyway). */
    background: transparent;
    overflow: hidden;
  }

  .split {
    display: flex;
    flex: 1;
    min-height: 0;
  }

  .changes-col {
    flex: 1;
    min-width: 0;
    overflow: hidden;
  }

  /* The diff panel (SPEC §3.4): resizable from its left edge, always leaving
     the cards some room; it fills the view when the cards are hidden. */
  .diff-col {
    position: relative;
    display: flex;
    flex-direction: column;
    flex-shrink: 0;
    width: var(--diff-width, 620px);
    /* Leave the cards a usable width (their buttons and file rows). */
    max-width: calc(100% - 440px);
    min-width: 0;
    background: var(--color-bg-tertiary);
    border-left: 1px solid var(--color-border);
    transition: width var(--transition-panel);
  }
  .diff-col.fill {
    flex: 1;
    width: auto;
    max-width: none;
    border-left-width: 0;
  }
  .diff-col.no-anim {
    transition: none;
  }

  .diff-body {
    flex: 1;
    min-height: 0;
  }
</style>
