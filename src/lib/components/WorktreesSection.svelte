<!--
  WorktreesSection — the repository's worktrees: the main checkout and each
  linked one, with the branch checked out there, its uncommitted changes and
  where it lives. Open one in this window, reveal or copy its folder, lock it,
  or remove it (asking first, and saying what would be lost). A worktree whose
  folder was deleted can be forgotten.
-->
<script lang="ts">
  import type { RepoStore } from '$lib/stores/repo.svelte';
  import type { WorktreeInfo } from '$lib/types';
  import SidebarSection from '$lib/components/ui/SidebarSection.svelte';
  import LockIcon from '$lib/components/icons/LockIcon.svelte';
  import ConfirmDialog from '$lib/components/ui/ConfirmDialog.svelte';
  import ContextMenu from '$lib/components/ui/ContextMenu.svelte';
  import CtxItem from '$lib/components/ui/CtxItem.svelte';
  import CtxSep from '$lib/components/ui/CtxSep.svelte';
  import { copyText, revealPath } from '$lib/util/os';
  import { handleListKeydown, focusListItem } from '$lib/util/listNav';
  import { useOpenRepo } from '$lib/stores/openRepoContext';
  import { useToast } from '$lib/stores/toast.svelte';
  import { plural } from '$lib/util/wording';

  let { repo }: { repo: RepoStore } = $props();
  const openRepo = useOpenRepo();
  const toast = useToast();

  let pendingRemove = $state<WorktreeInfo | null>(null);
  let menu = $state<{ x: number; y: number; wt: WorktreeInfo } | null>(null);

  function openMenu(e: MouseEvent, wt: WorktreeInfo) {
    e.preventDefault();
    menu = { x: e.clientX, y: e.clientY, wt };
  }

  const canOpen = (wt: WorktreeInfo) => !!openRepo && !wt.current && !wt.missing;
  const canRemove = (wt: WorktreeInfo) => !wt.main && !wt.current;

  function open(wt: WorktreeInfo) {
    if (canOpen(wt)) void openRepo?.(wt.path);
  }

  // ↑/↓ move; Enter opens the worktree here (or reveals it, without the page).
  let listEl = $state<HTMLUListElement>();
  let cursor = $state(0);
  const cursorClamped = $derived(Math.min(cursor, Math.max(0, repo.worktrees.length - 1)));
  function onKeydown(e: KeyboardEvent) {
    const wt = repo.worktrees[cursorClamped];
    if (
      wt &&
      (e.key === 'Backspace' || e.key === 'Delete') &&
      (e.metaKey || e.ctrlKey) &&
      canRemove(wt)
    ) {
      e.preventDefault();
      pendingRemove = wt;
      return;
    }
    handleListKeydown(e, {
      count: repo.worktrees.length,
      index: cursorClamped,
      select: (i) => {
        cursor = i;
        focusListItem(listEl, i);
      },
      activate: (i) => {
        const w = repo.worktrees[i];
        if (canOpen(w)) open(w);
        else if (!w.missing) revealPath(w.path);
      },
    });
  }

  function stateText(wt: WorktreeInfo): string {
    if (wt.missing) return 'Folder missing';
    if (wt.changes === null) return '';
    return wt.changes ? `${plural(wt.changes, 'uncommitted file')}` : 'No changes';
  }

  async function setLocked(wt: WorktreeInfo, locked: boolean) {
    menu = null;
    try {
      await repo.setWorktreeLocked(wt.name, locked);
      toast.addToast(
        locked
          ? `Locked ${wt.name}: git won't prune it, even if its folder is away (e.g. on a removable drive).`
          : `Unlocked ${wt.name}.`,
        'success',
        3500,
      );
    } catch {
      // Shown by the store.
    }
  }

  function removeMessage(wt: WorktreeInfo): string {
    if (wt.missing)
      return `Its folder (${wt.path}) is gone. This forgets it, so its branch can be checked out elsewhere.`;
    const parts = [`Deletes the folder ${wt.path}.`];
    if (wt.changes)
      parts.push(
        `It has ${plural(wt.changes, 'uncommitted file')} — they'll be lost. Commit or stash them there first to keep them.`,
      );
    else if (wt.changes === null)
      parts.push(
        'Its changes couldn’t be checked, so anything not committed there will be lost. Look there first to be sure.',
      );
    if (wt.locked) parts.push(`It's locked${wt.lockReason ? ` (${wt.lockReason})` : ''}.`);
    if (wt.branch) parts.push(`The branch ${wt.branch} and its commits are kept.`);
    return parts.join(' ');
  }

  async function remove(wt: WorktreeInfo) {
    pendingRemove = null;
    try {
      // Confirmed with the changes / lock spelled out, so force it.
      await repo.removeWorktree(wt.name, true);
      toast.addToast(
        wt.missing ? `Forgot ${wt.name}.` : `Removed the worktree ${wt.name}.`,
        'success',
        2500,
      );
    } catch {
      // Shown by the store.
    }
  }
</script>

{#if repo.worktrees.length > 0}
  <SidebarSection id="worktrees" title="Worktrees" count={repo.worktrees.length}>
    <ul class="list" role="listbox" aria-label="Worktrees" bind:this={listEl} onkeydown={onKeydown}>
      {#each repo.worktrees as wt, i (wt.path)}
        <li
          class="row-item"
          class:missing={wt.missing}
          oncontextmenu={(e) => openMenu(e, wt)}
          ondblclick={() => open(wt)}
        >
          <span
            class="item"
            role="option"
            aria-selected={cursorClamped === i}
            data-nav-index={i}
            tabindex={cursorClamped === i ? 0 : -1}
            title={canOpen(wt) ? `${wt.path} — Enter to open it here` : wt.path}
            onclick={() => (cursor = i)}
            onkeydown={() => {}}
          >
            <span class="line1">
              <span class="wt-branch mono">
                {wt.branch ?? (wt.missing ? wt.name : `detached at ${wt.head ?? '?'}`)}
              </span>
              {#if wt.current}<span class="badge current">This window</span>{/if}
              {#if wt.main}<span class="badge">Main</span>{/if}
              {#if wt.locked}
                <span class="badge" title={wt.lockReason ?? 'Locked'}>
                  <LockIcon width={10} height={10} /> Locked
                </span>
              {/if}
              <span class="state" class:warn={!!wt.changes} class:danger={wt.missing}
                >{stateText(wt)}</span
              >
            </span>
            <span class="path mono">{wt.path}</span>
          </span>
          <span class="row-actions">
            {#if canOpen(wt)}
              <button class="mini" disabled={repo.busy} onclick={() => open(wt)}>Open</button>
            {/if}
            {#if wt.missing}
              <button class="mini" disabled={repo.busy} onclick={() => (pendingRemove = wt)}
                >Forget</button
              >
            {:else if canRemove(wt)}
              <button
                class="mini danger"
                disabled={repo.busy}
                aria-label="Remove worktree {wt.name}"
                onclick={() => (pendingRemove = wt)}>Remove</button
              >
            {/if}
          </span>
        </li>
      {/each}
    </ul>
  </SidebarSection>
{/if}

{#if menu}
  {@const wt = menu.wt}
  <ContextMenu x={menu.x} y={menu.y} open onclose={() => (menu = null)}>
    {#if canOpen(wt)}
      <CtxItem
        shortcut="Enter"
        onclick={() => {
          open(wt);
          menu = null;
        }}>Open in this window</CtxItem
      >
    {/if}
    {#if !wt.missing}
      <CtxItem
        onclick={() => {
          revealPath(wt.path);
          menu = null;
        }}>Reveal in file manager</CtxItem
      >
    {/if}
    <CtxItem
      onclick={() => {
        copyText(wt.path, 'Path copied');
        menu = null;
      }}>Copy path</CtxItem
    >
    {#if !wt.main}
      <CtxSep />
      {#if wt.locked}
        <CtxItem disabled={repo.busy} onclick={() => setLocked(wt, false)}>Unlock</CtxItem>
      {:else}
        <CtxItem disabled={repo.busy} onclick={() => setLocked(wt, true)}>Lock</CtxItem>
      {/if}
    {/if}
    {#if canRemove(wt)}
      <CtxItem
        danger
        disabled={repo.busy}
        shortcut="Mod+Backspace"
        onclick={() => {
          pendingRemove = wt;
          menu = null;
        }}>{wt.missing ? 'Forget worktree' : 'Remove worktree…'}</CtxItem
      >
    {/if}
  </ContextMenu>
{/if}

{#if pendingRemove}
  {@const wt = pendingRemove}
  <ConfirmDialog
    title={wt.missing ? `Forget ${wt.name}?` : `Remove the worktree ${wt.name}?`}
    message={removeMessage(wt)}
    confirmText={wt.missing ? 'Forget' : wt.changes ? 'Remove anyway' : 'Remove'}
    danger={!wt.missing}
    onconfirm={() => remove(wt)}
    oncancel={() => (pendingRemove = null)}
  />
{/if}

<style>
  .list {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .row-item {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    padding: var(--spacing-1) var(--spacing-2) var(--spacing-1) var(--spacing-3);
    min-height: var(--row-height);
  }
  .item {
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
    padding: 2px 0;
    outline: none;
  }
  .line1 {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: var(--spacing-2);
  }
  .wt-branch {
    color: var(--color-text-primary);
    font-size: var(--font-size-sm);
    white-space: normal;
    overflow-wrap: anywhere;
  }
  .missing .wt-branch {
    color: var(--color-text-tertiary);
    text-decoration: line-through;
  }
  .path {
    font-size: var(--font-size-xs);
    color: var(--color-text-tertiary);
    overflow-wrap: anywhere;
  }
  .mono {
    font-family: var(--font-family-mono);
  }
  .badge {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    padding: 0 6px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--color-border);
    font-size: var(--font-size-xs);
    color: var(--color-text-secondary);
    white-space: nowrap;
  }
  .badge.current {
    border-color: var(--color-accent);
    color: var(--color-accent);
  }
  .state {
    font-size: var(--font-size-xs);
    color: var(--color-text-tertiary);
    white-space: nowrap;
  }
  .state.warn {
    color: var(--color-warning);
  }
  .state.danger {
    color: var(--color-danger);
  }
  .row-actions {
    display: flex;
    gap: var(--spacing-1);
    opacity: 0;
    flex-shrink: 0;
  }
  .row-item:hover .row-actions,
  .row-item:focus-within .row-actions,
  .row-item.missing .row-actions {
    opacity: 1;
  }
  .mini {
    padding: 1px var(--spacing-2);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-sm);
    background: var(--color-bg-primary);
    font-size: var(--font-size-xs);
    color: var(--color-text-secondary);
    cursor: pointer;
  }
  .mini:hover:not(:disabled) {
    background: var(--color-bg-hover);
    color: var(--color-text-primary);
  }
  .mini.danger:hover:not(:disabled) {
    color: var(--color-danger);
    border-color: var(--color-danger);
  }
  .mini:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }
</style>
