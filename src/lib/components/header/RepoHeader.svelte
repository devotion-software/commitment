<script lang="ts">
  import type { RepoTab } from '$lib/types';
  import { useRepo } from '$lib/stores/repo.svelte';
  import type { ViewMode } from '$lib/stores/repo.svelte';
  import { useProjects } from '$lib/stores/projects.svelte';
  import { usePanels } from '$lib/stores/panels.svelte';
  import SegmentedControl from '$lib/components/ui/SegmentedControl.svelte';
  import ContextMenu from '$lib/components/ui/ContextMenu.svelte';
  import CtxItem from '$lib/components/ui/CtxItem.svelte';
  import CtxSep from '$lib/components/ui/CtxSep.svelte';
  import SmallChevronIcon from '$lib/components/icons/SmallChevronIcon.svelte';
  import BranchPicker from './BranchPicker.svelte';
  import { useKeybindings } from '$lib/stores/keybindings.svelte';
  import { displayChord } from '$lib/keybindings/keymap';
  import SyncButton from './SyncButton.svelte';

  interface Props {
    tab: RepoTab;
    onOpenProject: (_path: string) => void;
    onHome: () => void;
  }

  let { tab, onOpenProject, onHome }: Props = $props();

  const repo = $derived(useRepo(tab.path));
  const projects = useProjects();
  const panels = usePanels();
  const kb = useKeybindings();
  /** " (⇧⌘B)" style suffix for a tooltip, from the user's current binding. */
  const keyHint = (id: string, extra?: string) => {
    const keys = [extra, displayChord(kb.chordFor(id))].filter(Boolean).join(' or ');
    return keys ? ` (${keys})` : '';
  };

  let repoMenu = $state<{ x: number; y: number } | null>(null);
  let repoBtn = $state<HTMLButtonElement>();
  let branchBtn = $state<HTMLButtonElement>();

  const prsShown = $derived(!panels.collapsed.sidebar && panels.rightTab === 'prs');

  const branchLabel = $derived(
    repo.status?.branch ?? (repo.status?.detached ? 'Detached HEAD' : 'No branch'),
  );

  function openRepoMenu() {
    if (!repoBtn) return;
    const r = repoBtn.getBoundingClientRect();
    repoMenu = { x: r.left, y: r.bottom + 6 };
  }
</script>

<div class="repo-header" data-tauri-drag-region>
  <button
    bind:this={repoBtn}
    class="crumb repo"
    title={tab.path}
    aria-haspopup="menu"
    onclick={openRepoMenu}
  >
    <span class="crumb-text">{tab.name}</span>
    <SmallChevronIcon />
  </button>

  <span class="sep" aria-hidden="true" data-tauri-drag-region>/</span>

  <button
    bind:this={branchBtn}
    class="crumb branch"
    title={`Switch branch${keyHint('switch-branch', 'B')}`}
    aria-haspopup="listbox"
    aria-expanded={repo.branchPickerOpen}
    disabled={repo.busy && !repo.branchPickerOpen}
    onclick={() => (repo.branchPickerOpen = !repo.branchPickerOpen)}
  >
    <span class="crumb-text">{branchLabel}</span>
    <SmallChevronIcon />
  </button>

  {#if !repo.inConflict}
    <div class="views">
      <SegmentedControl
        value={repo.view}
        onchange={(v) => repo.setView(v as ViewMode)}
        options={[
          { value: 'changes', label: 'Changes' },
          { value: 'history', label: 'History' },
        ]}
      />
    </div>
  {/if}

  <span class="spacer" data-tauri-drag-region></span>

  {#if repo.hasForge}
    <!-- Shows how many PRs are open; opens the right panel on its Pull
         requests tab (or hides it if that's already showing). -->
    <button
      class="hdr-btn"
      class:active={prsShown}
      title={`${prsShown ? 'Hide' : 'Show'} pull requests${keyHint('toggle-pr-panel')}`}
      aria-pressed={prsShown}
      onclick={() => panels.toggleRightTab('prs')}
    >
      Pull requests
      {#if repo.pullRequests.length > 0}
        <span class="pr-count">{repo.pullRequests.length}</span>
      {/if}
    </button>
  {/if}

  <SyncButton {repo} />
</div>

<BranchPicker
  {repo}
  anchor={branchBtn}
  open={repo.branchPickerOpen}
  onclose={() => (repo.branchPickerOpen = false)}
/>

{#if repoMenu}
  <ContextMenu x={repoMenu.x} y={repoMenu.y} open minWidth={220} onclose={() => (repoMenu = null)}>
    {#each projects.sections as section (section.group ? section.group.id : 'ungrouped')}
      {#each section.projects as p (p.path)}
        <CtxItem
          disabled={p.path === tab.path}
          onclick={() => {
            repoMenu = null;
            onOpenProject(p.path);
          }}>{p.name}</CtxItem
        >
      {/each}
    {/each}
    <CtxSep />
    <CtxItem
      onclick={() => {
        repoMenu = null;
        onHome();
      }}>All projects…</CtxItem
    >
    <CtxItem
      onclick={() => {
        repoMenu = null;
        repo.settingsOpen = true;
      }}>Repository settings…</CtxItem
    >
  </ContextMenu>
{/if}

<style>
  .repo-header {
    display: flex;
    align-items: center;
    gap: var(--spacing-1);
    flex: 1;
    min-width: 0;
    height: 100%;
  }

  .crumb {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    height: 26px;
    padding: 0 var(--spacing-2);
    border-radius: var(--radius-sm);
    font-size: var(--font-size-md);
    color: var(--color-text-primary);
  }
  .crumb:hover:not(:disabled) {
    background: var(--color-bg-hover);
  }
  .crumb :global(svg) {
    flex-shrink: 0;
    color: var(--color-text-muted);
  }
  .crumb.repo {
    font-weight: var(--font-weight-semibold);
    max-width: 220px;
  }
  /* The branch name is always shown in full; the repo name shrinks instead. */
  .crumb.branch {
    flex-shrink: 0;
    color: var(--color-text-secondary);
  }
  .crumb.branch .crumb-text {
    overflow: visible;
  }
  .crumb-text {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .sep {
    color: var(--color-text-disabled);
    font-size: var(--font-size-md);
  }

  .views {
    margin-left: var(--spacing-3);
  }

  .spacer {
    flex: 1;
    align-self: stretch;
  }

  .hdr-btn {
    display: inline-flex;
    align-items: center;
    gap: var(--spacing-1);
    height: 26px;
    padding: 0 var(--spacing-2);
    border-radius: var(--radius-sm);
    font-size: var(--font-size-sm);
    color: var(--color-text-muted);
  }
  .hdr-btn:hover {
    background: var(--color-bg-hover);
    color: var(--color-text-primary);
  }
  .hdr-btn.active {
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
</style>
