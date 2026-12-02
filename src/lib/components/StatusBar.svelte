<script lang="ts">
  import type { RepoStore } from '$lib/stores/repo.svelte';
  import { useToast } from '$lib/stores/toast.svelte';

  // Branch, upstream and sync state live in the header. The status bar is
  // only shown during an in-progress merge/rebase with conflicts. The last
  // operation's error pops up as a toast instead.
  let { repo }: { repo: RepoStore } = $props();

  const toast = useToast();

  // Each new error (the store clears it when the next action starts, so a
  // repeat of the same message still shows) becomes an error toast.
  let shown: string | null = null;
  $effect(() => {
    const err = repo.error;
    if (err && err !== shown) toast.addToast(err, 'error', 8000);
    shown = err;
  });
</script>

{#if repo.inConflict}
  <div class="status-bar" role="status">
    <span class="conflict-tag"
      >{repo.operation.kind} · {repo.operation.conflicted.length} conflicts</span
    >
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

  .conflict-tag {
    padding: 0 var(--spacing-2);
    border-radius: var(--radius-sm);
    background: var(--color-warning-subtle);
    color: var(--color-warning);
    text-transform: capitalize;
  }
</style>
