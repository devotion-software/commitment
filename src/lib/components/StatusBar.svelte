<script lang="ts">
  import type { RepoStore } from '$lib/stores/repo.svelte';
  import CloseIcon from '$lib/components/icons/CloseIcon.svelte';

  // Branch, upstream and sync state live in the header now. The status bar is
  // only shown when there's something that needs attention: an in-progress
  // merge/rebase with conflicts, or the last operation's error.
  let { repo }: { repo: RepoStore } = $props();
</script>

{#if repo.inConflict || repo.error}
  <div class="status-bar" role="status">
    {#if repo.inConflict}
      <span class="conflict-tag"
        >{repo.operation.kind} · {repo.operation.conflicted.length} conflicts</span
      >
    {/if}

    <span class="spacer"></span>

    {#if repo.error}
      <span class="err" title={repo.error}>{repo.error}</span>
      <button class="dismiss" aria-label="Dismiss error" onclick={() => (repo.error = null)}>
        <CloseIcon width={11} height={11} />
      </button>
    {/if}
  </div>
{/if}

<style>
  .status-bar {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    height: var(--statusbar-height);
    padding: 0 var(--spacing-2) 0 var(--spacing-3);
    background: var(--color-bg-secondary);
    border-top: 1px solid var(--color-border);
    font-size: var(--font-size-xs);
    color: var(--color-text-muted);
  }

  .spacer {
    flex: 1;
  }

  .conflict-tag {
    padding: 0 var(--spacing-2);
    border-radius: var(--radius-sm);
    background: var(--color-warning-subtle);
    color: var(--color-warning);
    text-transform: capitalize;
  }

  .err {
    min-width: 0;
    color: var(--color-danger);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .dismiss {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 18px;
    height: 18px;
    flex-shrink: 0;
    border-radius: var(--radius-sm);
    color: var(--color-text-muted);
  }
  .dismiss:hover {
    background: var(--color-bg-hover);
    color: var(--color-text-primary);
  }
</style>
