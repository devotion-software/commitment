<script lang="ts">
  import type { RepoStore } from '$lib/stores/repo.svelte';
  import PlusIcon from '$lib/components/icons/PlusIcon.svelte';

  let { repo }: { repo: RepoStore } = $props();

  let adding = $state(false);
  let url = $state('');
  let subPath = $state('');

  async function confirm() {
    if (!url.trim() || !subPath.trim()) return;
    await repo.addSubmodule(url.trim(), subPath.trim());
    url = '';
    subPath = '';
    adding = false;
  }
</script>

<div class="section-title row">
  <span>Submodules</span>
  <button
    class="icon-btn"
    title="Add submodule"
    aria-label="Add submodule"
    onclick={() => (adding = !adding)}><PlusIcon width={14} height={14} /></button
  >
</div>

{#if adding}
  <div class="add-form">
    <input class="field" placeholder="Repository URL" bind:value={url} />
    <input class="field" placeholder="Path within this repo" bind:value={subPath} />
    <div class="add-actions">
      <button class="mini" onclick={() => (adding = false)}>Cancel</button>
      <button class="mini primary" disabled={repo.busy} onclick={confirm}>Add</button>
    </div>
  </div>
{/if}

<ul class="list">
  {#each repo.submodules as sm (sm.name)}
    <li class="row-item">
      <span class="item-name" title={sm.url ?? sm.path}>
        {sm.path}
        {#if !sm.initialized}<span class="badge">uninit</span>{/if}
      </span>
      <span class="actions">
        {#if !sm.initialized}
          <button class="mini" disabled={repo.busy} onclick={() => repo.initSubmodule(sm.name)}
            >Init</button
          >
        {/if}
        <button class="mini" disabled={repo.busy} onclick={() => repo.updateSubmodule(sm.name)}
          >Update</button
        >
      </span>
    </li>
  {:else}
    <li class="empty">No submodules</li>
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
    display: flex;
    align-items: center;
    justify-content: center;
    width: 26px;
    height: 22px;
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
    display: flex;
    align-items: center;
    gap: var(--spacing-1);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-sm);
  }
  .badge {
    font-size: var(--font-size-xs);
    color: var(--color-warning);
    background: var(--color-warning-subtle);
    border-radius: var(--radius-sm);
    padding: 0 4px;
  }
  .actions {
    display: flex;
    gap: 2px;
    opacity: 0;
  }
  .row-item:hover .actions {
    opacity: 1;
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
