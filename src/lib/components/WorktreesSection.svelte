<script lang="ts">
  import type { RepoStore } from '$lib/stores/repo.svelte';
  import type { WorktreeInfo } from '$lib/types';
  import PlusIcon from '$lib/components/icons/PlusIcon.svelte';
  import TrashSmIcon from '$lib/components/icons/TrashSmIcon.svelte';
  import LockIcon from '$lib/components/icons/LockIcon.svelte';
  import ConfirmDialog from '$lib/components/ui/ConfirmDialog.svelte';
  import ContextMenu from '$lib/components/ui/ContextMenu.svelte';
  import CtxItem from '$lib/components/ui/CtxItem.svelte';
  import CtxSep from '$lib/components/ui/CtxSep.svelte';
  import { copyText, revealPath } from '$lib/util/os';
  import { handleListKeydown, focusListItem } from '$lib/util/listNav';

  let { repo }: { repo: RepoStore } = $props();

  let adding = $state(false);
  let name = $state('');
  let path = $state('');
  let pendingRemove = $state<string | null>(null);
  let menu = $state<{ x: number; y: number; wt: WorktreeInfo } | null>(null);

  function openMenu(e: MouseEvent, wt: WorktreeInfo) {
    e.preventDefault();
    menu = { x: e.clientX, y: e.clientY, wt };
  }

  // Arrow keys move a highlight; Enter reveals the worktree in the file manager.
  let listEl = $state<HTMLUListElement>();
  let cursor = $state(0);
  const cursorClamped = $derived(Math.min(cursor, Math.max(0, repo.worktrees.length - 1)));
  function onKeydown(e: KeyboardEvent) {
    handleListKeydown(e, {
      count: repo.worktrees.length,
      index: cursorClamped,
      select: (i) => {
        cursor = i;
        focusListItem(listEl, i);
      },
      activate: (i) => revealPath(repo.worktrees[i].path),
    });
  }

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
    onclick={() => (adding = !adding)}><PlusIcon width={14} height={14} /></button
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

<ul class="list" role="listbox" aria-label="Worktrees" bind:this={listEl} onkeydown={onKeydown}>
  {#each repo.worktrees as wt, i (wt.name)}
    <li class="row-item" oncontextmenu={(e) => openMenu(e, wt)}>
      <span
        class="item-name"
        role="option"
        aria-selected={cursorClamped === i}
        data-nav-index={i}
        tabindex={cursorClamped === i ? 0 : -1}
        title={`${wt.path} — Enter to reveal in file manager`}
      >
        <span class="wt-name">{wt.name}</span>
        {#if wt.locked}<LockIcon width={11} height={11} />{/if}
      </span>
      <button
        class="mini icon-only"
        title="Remove worktree"
        aria-label="Remove worktree"
        disabled={repo.busy}
        onclick={() => (pendingRemove = wt.name)}><TrashSmIcon width={12} height={12} /></button
      >
    </li>
  {:else}
    <li class="empty">No worktrees</li>
  {/each}
</ul>

{#if menu}
  {@const wt = menu.wt}
  <ContextMenu x={menu.x} y={menu.y} open onclose={() => (menu = null)}>
    <CtxItem
      onclick={() => {
        revealPath(wt.path);
        menu = null;
      }}>Reveal in file manager</CtxItem
    >
    <CtxItem
      onclick={() => {
        copyText(wt.path, 'Path copied');
        menu = null;
      }}>Copy path</CtxItem
    >
    <CtxSep />
    <CtxItem
      danger
      disabled={repo.busy}
      onclick={() => {
        pendingRemove = wt.name;
        menu = null;
      }}>Remove worktree</CtxItem
    >
  </ContextMenu>
{/if}

{#if pendingRemove}
  <ConfirmDialog
    title="Remove worktree"
    message={`Remove the worktree “${pendingRemove}”? This deletes its working directory and cannot be undone.`}
    confirmText="Remove"
    danger
    onconfirm={async () => {
      const n = pendingRemove;
      pendingRemove = null;
      if (n) await repo.removeWorktree(n);
    }}
    oncancel={() => (pendingRemove = null)}
  />
{/if}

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
    min-width: 0;
    color: var(--color-text-muted);
    font-size: var(--font-size-sm);
  }
  .wt-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--color-text-primary);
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
  .mini.icon-only {
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 0 var(--spacing-1);
    min-height: 20px;
  }
  .mini.icon-only:hover:not(:disabled) {
    color: var(--color-danger);
    border-color: var(--color-danger);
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
