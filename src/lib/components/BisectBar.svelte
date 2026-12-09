<script lang="ts">
  import type { RepoStore } from '$lib/stores/repo.svelte';

  let { repo }: { repo: RepoStore } = $props();

  const bisect = $derived(repo.bisect);
</script>

{#if bisect.inProgress || bisect.firstBad}
  <div class="bisect-bar" role="status">
    {#if bisect.firstBad}
      <span class="label done">First bad commit:</span>
      <span class="mono">{bisect.firstBad.slice(0, 10)}</span>
      {#if bisect.possiblyFirstBad.length}
        <span class="remaining"
          >or {bisect.possiblyFirstBad.length === 1 ? 'the skipped' : 'one of the skipped'}
          {#each bisect.possiblyFirstBad as oid, i}{i ? ', ' : ''}<span class="mono"
              >{oid.slice(0, 10)}</span
            >{/each}</span
        >
      {/if}
      <span class="spacer"></span>
      <button class="btn" disabled={repo.busy} onclick={() => repo.bisectReset()}>Finish</button>
    {:else}
      <span class="label">Bisecting</span>
      {#if bisect.current}<span class="mono">{bisect.current.slice(0, 10)}</span>{/if}
      <span class="remaining">~{bisect.remaining} left</span>
      <span class="spacer"></span>
      <button class="btn good" disabled={repo.busy} onclick={() => repo.bisectMark('good')}
        >Good</button
      >
      <button class="btn bad" disabled={repo.busy} onclick={() => repo.bisectMark('bad')}
        >Bad</button
      >
      <button class="btn" disabled={repo.busy} onclick={() => repo.bisectMark('skip')}>Skip</button>
      <button class="btn" disabled={repo.busy} onclick={() => repo.bisectReset()}>Abort</button>
    {/if}
  </div>
{/if}

<style>
  .bisect-bar {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    padding: var(--spacing-1) var(--spacing-3);
    background: var(--color-warning-subtle);
    border-bottom: 1px solid var(--color-border);
    font-size: var(--font-size-sm);
  }
  .label {
    font-weight: var(--font-weight-semibold);
    color: var(--color-warning);
  }
  .label.done {
    color: var(--color-success);
  }
  .mono {
    font-family: var(--font-family-mono);
  }
  .remaining {
    color: var(--color-text-muted);
    font-size: var(--font-size-xs);
  }
  .spacer {
    flex: 1;
  }
  .btn {
    padding: 1px var(--spacing-3);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-sm);
    background: var(--color-bg-primary);
    font-size: var(--font-size-xs);
    color: var(--color-text-secondary);
  }
  .btn:hover:not(:disabled) {
    background: var(--color-bg-hover);
    color: var(--color-text-primary);
  }
  .btn.good:hover:not(:disabled) {
    border-color: var(--color-success);
    color: var(--color-success);
  }
  .btn.bad:hover:not(:disabled) {
    border-color: var(--color-danger);
    color: var(--color-danger);
  }
  .btn:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }
</style>
