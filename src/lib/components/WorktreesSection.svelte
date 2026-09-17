<script lang="ts">
  import type { RepoStore } from '$lib/stores/repo.svelte';

  let { repo }: { repo: RepoStore } = $props();

  let adding = $state(false);
  let name = $state('');
  let path = $state('');

  async function confirm() {
    if (!name.trim() || !path.trim()) return;
    await repo.addWorktree(name.trim(), path.trim());
    name = '';
    path = '';
    adding = false;
  }
</script>

<div class="section-title row">
  <span>Worktrees</span>
  <button
    class="icon-btn"
    title="Add worktree"
    aria-label="Add worktree"
    onclick={() => (adding = !adding)}>＋</button
  >
</div>

{#if adding}
  <div class="add-form">
    <input class="field" placeholder="Name (branch)" bind:value={name} />
    <input class="field" placeholder="Path for the new worktree" bind:value={path} />
    <div class="add-actions">
      <button class="mini" onclick={() => (adding = false)}>Cancel</button>
      <button class="mini primary" disabled={repo.busy} onclick={confirm}>Add</button>
    </div>
  </div>
{/if}

<ul class="list">
  {#each repo.worktrees as wt (wt.name)}
    <li class="row-item">
      <span class="item-name" title={wt.path}>{wt.name}{wt.locked ? ' 🔒' : ''}</span>
      <button
        class="mini"
        title="Remove worktree"
        disabled={repo.busy}
        onclick={() => repo.removeWorktree(wt.name)}>✕</button
      >
    </li>
  {:else}
    <li class="empty">No worktrees</li>
  {/each}
</ul>

<style>
  .section-title {
    padding: var(--spacing-2) var(--spacing-3) var(--spacing-1);
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--color-text-muted);
  }
  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  .icon-btn {
    width: 26px;
    border-radius: var(--radius-sm);
    color: var(--color-text-muted);
  }
  .icon-btn:hover {
    background: var(--color-bg-hover);
    color: var(--color-text-primary);
  }
  .add-form {
    display: flex;
    flex-direction: column;
    gap: var(--spacing-1);
    padding: 0 var(--spacing-2) var(--spacing-2);
  }
  .field {
    padding: var(--spacing-1) var(--spacing-2);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-sm);
    background: var(--color-bg-primary);
    font-size: var(--font-size-sm);
    -webkit-user-select: text;
    user-select: text;
  }
  .field:focus {
    outline: none;
    border-color: var(--color-accent);
  }
  .add-actions {
    display: flex;
    justify-content: flex-end;
    gap: var(--spacing-1);
  }
  .list {
    list-style: none;
  }
  .row-item {
    display: flex;
    align-items: center;
    gap: var(--spacing-1);
    padding: 0 var(--spacing-2) 0 var(--spacing-3);
    min-height: var(--row-height);
  }
  .item-name {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-sm);
  }
  .empty {
    padding: var(--spacing-2) var(--spacing-3);
    color: var(--color-text-disabled);
    font-size: var(--font-size-sm);
  }
  .mini {
    padding: 0 var(--spacing-2);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-sm);
    background: var(--color-bg-primary);
    font-size: var(--font-size-xs);
    color: var(--color-text-secondary);
  }
  .mini:hover:not(:disabled) {
    background: var(--color-bg-hover);
    color: var(--color-text-primary);
  }
  .mini.primary {
    background: var(--color-accent);
    color: var(--color-text-on-accent);
    border-color: transparent;
  }
  .mini:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }
</style>
