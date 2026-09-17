<script lang="ts">
  import type { RepoStore } from '$lib/stores/repo.svelte';

  let { repo }: { repo: RepoStore } = $props();

  const cmp = $derived(repo.comparison);
</script>

{#if cmp}
  <div
    class="overlay"
    role="button"
    tabindex="-1"
    aria-label="Close comparison"
    onclick={() => repo.closeComparison()}
    onkeydown={(e) => e.key === 'Escape' && repo.closeComparison()}
  >
    <div
      class="dialog"
      role="dialog"
      tabindex="-1"
      aria-label="Branch comparison"
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => e.stopPropagation()}
    >
      <header class="dialog-header">
        <h2>Compare</h2>
        <span class="pair mono">{cmp.compare} → {cmp.base}</span>
        <button class="close" aria-label="Close" onclick={() => repo.closeComparison()}>×</button>
      </header>
      <div class="counts">
        <span class="ahead">↑ {cmp.ahead} ahead</span>
        <span class="behind">↓ {cmp.behind} behind</span>
        <span class="hint">(relative to {cmp.base})</span>
      </div>
      <div class="commits">
        <div class="commits-head">Commits in {cmp.compare} not in {cmp.base}</div>
        {#each cmp.aheadCommits as c (c.oid)}
          <div class="commit">
            <span class="short mono">{c.shortOid}</span>
            <span class="summary">{c.summary}</span>
            <span class="author">{c.author}</span>
          </div>
        {:else}
          <div class="empty">No unique commits — {cmp.compare} is not ahead of {cmp.base}.</div>
        {/each}
      </div>
    </div>
  </div>
{/if}

<style>
  .overlay {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.35);
    display: flex;
    justify-content: center;
    align-items: flex-start;
    padding-top: 10vh;
    z-index: 1000;
  }
  .dialog {
    width: min(600px, 92vw);
    max-height: 78vh;
    display: flex;
    flex-direction: column;
    background: var(--color-bg-overlay);
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-overlay);
    overflow: hidden;
  }
  .dialog-header {
    display: flex;
    align-items: center;
    gap: var(--spacing-3);
    padding: var(--spacing-3) var(--spacing-4);
    border-bottom: 1px solid var(--color-border);
  }
  .dialog-header h2 {
    font-size: var(--font-size-lg);
  }
  .pair {
    color: var(--color-text-muted);
    font-size: var(--font-size-sm);
  }
  .close {
    margin-left: auto;
    color: var(--color-text-muted);
    font-size: 18px;
  }
  .counts {
    display: flex;
    gap: var(--spacing-3);
    align-items: center;
    padding: var(--spacing-2) var(--spacing-4);
    border-bottom: 1px solid var(--color-border);
    font-size: var(--font-size-sm);
  }
  .ahead {
    color: var(--color-success);
    font-weight: var(--font-weight-medium);
  }
  .behind {
    color: var(--color-warning);
    font-weight: var(--font-weight-medium);
  }
  .hint {
    color: var(--color-text-muted);
    font-size: var(--font-size-xs);
  }
  .commits {
    overflow-y: auto;
    padding: var(--spacing-2) var(--spacing-4) var(--spacing-4);
  }
  .commits-head {
    font-size: var(--font-size-xs);
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--color-text-muted);
    margin: var(--spacing-2) 0;
  }
  .commit {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    padding: 2px 0;
    font-size: var(--font-size-sm);
  }
  .short {
    color: var(--color-text-muted);
    font-size: var(--font-size-xs);
  }
  .summary {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .author {
    color: var(--color-text-muted);
    font-size: var(--font-size-xs);
  }
  .empty {
    color: var(--color-text-disabled);
    font-size: var(--font-size-sm);
    padding: var(--spacing-2) 0;
  }
  .mono {
    font-family: var(--font-family-mono);
  }
</style>
