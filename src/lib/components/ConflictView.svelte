<script lang="ts">
  import type { RepoStore } from '$lib/stores/repo.svelte';
  import MergeEditor from './MergeEditor.svelte';
  import WarningIcon from '$lib/components/icons/WarningIcon.svelte';
  import { useToast } from '$lib/stores/toast.svelte';
  import PanelResizer from '$lib/components/ui/PanelResizer.svelte';
  import { usePanels } from '$lib/stores/panels.svelte';
  import { rebasedToast } from '$lib/util/afterRebase';

  const toast = useToast();
  const panels = usePanels();

  let { repo }: { repo: RepoStore } = $props();

  const conflicted = $derived(repo.operation.conflicted);
  /** A rebase of ours, paused on this commit. */
  const rebase = $derived(repo.operation.rebase ?? null);

  async function continueOp() {
    const was = rebase;
    try {
      await repo.continueOperation();
    } catch {
      return; // Shown by the store.
    }
    const now = repo.operation.rebase;
    if (was && now)
      toast.addToast(
        now.editing
          ? `Stopped to edit ${now.commit} “${now.summary}” (step ${now.step} of ${now.steps}): change its files, then Continue.`
          : `Rebase paused again on ${now.commit} “${now.summary}” (step ${now.step} of ${now.steps}).`,
        now.editing ? 'info' : 'warning',
        6000,
      );
    else if (was) rebasedToast(toast, repo, `Rebased ${was.branch} onto ${was.onto}.`);
  }
  async function abortOp() {
    const was = rebase;
    try {
      await repo.abortOperation();
    } catch {
      return;
    }
    if (was) toast.addToast(`Rebase aborted: ${was.branch} is as it was.`, 'info', 3500);
  }
  const allResolved = $derived(conflicted.length === 0);

  const opLabel: Record<string, string> = {
    merge: 'Merge',
    cherrypick: 'Cherry-pick',
    revert: 'Revert',
    rebase: 'Rebase',
  };

  // Auto-open the first conflict if none is selected. Track the last path we
  // attempted so a load that fails (leaving activeConflict null) doesn't retry
  // in a loop; a genuinely new conflict path still triggers a fresh open.
  let lastOpened = $state<string | null>(null);
  $effect(() => {
    const first = conflicted[0];
    if (!repo.activeConflict && first && first !== lastOpened) {
      lastOpened = first;
      repo.openConflict(first);
    }
  });
</script>

<div class="conflict-view">
  <div class="banner">
    <span class="label">
      {#if rebase}
        Rebasing {rebase.branch} onto {rebase.onto}
      {:else}
        {opLabel[repo.operation.kind] ?? 'Operation'} in progress
      {/if}
    </span>
    {#if rebase}
      <span
        class="count"
        title={rebase.editing
          ? 'The commit you stopped to edit: its changes are in your files'
          : 'The commit being replayed when it conflicted'}
      >
        {rebase.editing ? 'Editing' : 'Step'}
        {rebase.editing ? `step ${rebase.step}` : rebase.step} of {rebase.steps}:
        <span class="mono">{rebase.commit}</span>
        {rebase.summary}
      </span>
    {/if}
    {#if rebase?.editing && allResolved}
      <span class="ok">Change its files in any app, then Continue</span>
    {:else if allResolved}
      <span class="ok">All conflicts resolved</span>
    {:else}
      <span class="count">{conflicted.length} file{conflicted.length === 1 ? '' : 's'} left</span>
    {/if}
    <span class="spacer"></span>
    <button
      class="btn primary"
      disabled={!allResolved || repo.busy}
      title={rebase?.editing
        ? 'Commit the files as they are now (everything changed is included) and replay the rest'
        : rebase
          ? 'Commit the resolved files and replay the rest'
          : ''}
      onclick={continueOp}
    >
      Continue
    </button>
    <button
      class="btn"
      disabled={repo.busy}
      title={rebase ? `Stop the rebase and put ${rebase.branch} back as it was` : ''}
      onclick={abortOp}>Abort</button
    >
  </div>

  <div class="body">
    <div
      class="files-col"
      class:no-anim={panels.dragging}
      style:width="{panels.widths.conflicts}px"
    >
      <ul class="files" aria-label="Conflicted files">
        {#each conflicted as f (f)}
          <li>
            <button
              class="file"
              class:active={repo.activeConflict?.path === f}
              onclick={() => repo.openConflict(f)}
            >
              <span class="glyph"><WarningIcon width={13} height={13} /></span>
              <span class="file-name" title={f}>{f}</span>
            </button>
          </li>
        {:else}
          <li class="empty">No remaining conflicts</li>
        {/each}
      </ul>
      <PanelResizer panel="conflicts" edge="right" label="Resize conflicted files list" />
    </div>

    <div class="editor">
      {#if repo.activeConflict}
        {#key repo.activeConflict.path}
          <MergeEditor {repo} file={repo.activeConflict} />
        {/key}
      {:else}
        <div class="placeholder">
          {#if rebase?.editing && allResolved}
            The commit’s changes are in your files. Change them in your editor, then click
            <em>Continue</em> to commit them and replay the rest.
          {:else if allResolved}
            All files resolved — click <em>Continue</em> to finish.
          {:else}
            Select a conflicted file to resolve it.
          {/if}
        </div>
      {/if}
    </div>
  </div>
</div>

<style>
  .conflict-view {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-width: 0;
    height: 100%;
    min-height: 0;
  }
  .banner {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--spacing-3);
    padding: var(--spacing-2) var(--spacing-3);
    background: var(--color-warning-subtle);
    border-bottom: 1px solid var(--color-border);
  }
  .label {
    font-weight: var(--font-weight-semibold);
    color: var(--color-warning);
    font-size: var(--font-size-sm);
  }
  .mono {
    font-family: var(--font-family-mono);
  }
  .count {
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .ok {
    font-size: var(--font-size-sm);
    color: var(--color-success);
  }
  .spacer {
    flex: 1;
  }
  .btn {
    padding: var(--spacing-1) var(--spacing-3);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-sm);
    background: var(--color-bg-primary);
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .btn:hover:not(:disabled) {
    background: var(--color-bg-hover);
    color: var(--color-text-primary);
  }
  .btn.primary {
    background: var(--color-accent);
    color: var(--color-text-on-accent);
    border-color: transparent;
  }
  .btn.primary:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }
  .body {
    flex: 1;
    display: flex;
    min-height: 0;
  }
  .files-col {
    position: relative;
    flex: none;
    max-width: 50%;
    border-right: 1px solid var(--color-border);
    background: var(--color-bg-secondary);
  }
  .files {
    height: 100%;
    margin: 0;
    padding: 0;
    list-style: none;
    overflow-y: auto;
  }
  .file {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    width: 100%;
    height: var(--row-height);
    padding: 0 var(--spacing-3);
    text-align: left;
  }
  .file:hover {
    background: var(--list-row-hover);
  }
  .file.active {
    background: var(--list-row-selected);
  }
  .glyph {
    display: inline-flex;
    align-items: center;
    color: var(--color-warning);
  }
  .file-name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-sm);
  }
  .empty {
    padding: var(--spacing-3);
    color: var(--color-text-disabled);
    font-size: var(--font-size-sm);
  }
  .editor {
    flex: 1;
    min-width: 0;
    min-height: 0;
    overflow: hidden;
  }
  .placeholder {
    padding: var(--spacing-6);
    color: var(--color-text-muted);
  }
</style>
