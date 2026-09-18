<script lang="ts">
  import type { RepoStore } from '$lib/stores/repo.svelte';
  import MergeEditor from './MergeEditor.svelte';
  import WarningIcon from '$lib/components/icons/WarningIcon.svelte';

  let { repo }: { repo: RepoStore } = $props();

  const conflicted = $derived(repo.operation.conflicted);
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
      {opLabel[repo.operation.kind] ?? 'Operation'} in progress
    </span>
    {#if allResolved}
      <span class="ok">All conflicts resolved</span>
    {:else}
      <span class="count">{conflicted.length} file{conflicted.length === 1 ? '' : 's'} left</span>
    {/if}
    <span class="spacer"></span>
    <button
      class="btn primary"
      disabled={!allResolved || repo.busy}
      onclick={() => repo.continueOperation()}
    >
      Continue
    </button>
    <button class="btn" disabled={repo.busy} onclick={() => repo.abortOperation()}>Abort</button>
  </div>

  <div class="body">
    <ul class="files">
      {#each conflicted as f (f)}
        <li>
          <button
            class="file"
            class:active={repo.activeConflict?.path === f}
            onclick={() => repo.openConflict(f)}
          >
            <span class="glyph"><WarningIcon width={13} height={13} /></span>
            <span class="file-name">{f}</span>
          </button>
        </li>
      {:else}
        <li class="empty">No remaining conflicts</li>
      {/each}
    </ul>

    <div class="editor">
      {#if repo.activeConflict}
        {#key repo.activeConflict.path}
          <MergeEditor {repo} file={repo.activeConflict} />
        {/key}
      {:else}
        <div class="placeholder">
          {#if allResolved}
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
    height: 100%;
    min-height: 0;
  }
  .banner {
    display: flex;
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
  .files {
    width: 260px;
    min-width: 200px;
    list-style: none;
    overflow-y: auto;
    border-right: 1px solid var(--color-border);
    background: var(--color-bg-secondary);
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
  }
  .placeholder {
    padding: var(--spacing-6);
    color: var(--color-text-muted);
  }
</style>
