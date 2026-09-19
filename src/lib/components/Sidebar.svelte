<script lang="ts">
  import type { RepoStore } from '$lib/stores/repo.svelte';
  import type { BranchInfo } from '$lib/types';
  import WorktreesSection from './WorktreesSection.svelte';
  import SubmodulesSection from './SubmodulesSection.svelte';
  import PlusIcon from '$lib/components/icons/PlusIcon.svelte';
  import DownloadIcon from '$lib/components/icons/DownloadIcon.svelte';
  import CloseIcon from '$lib/components/icons/CloseIcon.svelte';
  import PinIcon from '$lib/components/icons/PinIcon.svelte';
  import ConfirmDialog from '$lib/components/ui/ConfirmDialog.svelte';
  import ContextMenu from '$lib/components/ui/ContextMenu.svelte';
  import CtxItem from '$lib/components/ui/CtxItem.svelte';
  import CtxSep from '$lib/components/ui/CtxSep.svelte';
  import PanelResizer from '$lib/components/ui/PanelResizer.svelte';
  import { usePanels } from '$lib/stores/panels.svelte';
  import { copyText } from '$lib/util/os';
  import { handleListKeydown, focusListItem } from '$lib/util/listNav';

  let { repo }: { repo: RepoStore } = $props();

  const panels = usePanels();

  let filter = $state('');
  // Roving cursors for arrow-key navigation of each sidebar list.
  let branchEl = $state<HTMLUListElement>();
  let branchCursor = $state(0);
  let remoteEl = $state<HTMLUListElement>();
  let remoteCursor = $state(0);
  let stashEl = $state<HTMLUListElement>();
  let stashCursor = $state(0);
  let creating = $state(false);
  let newBranchName = $state('');
  let pendingStashDrop = $state<{ index: number; message: string } | null>(null);
  let pendingBranchDelete = $state<string | null>(null);

  // Inline branch rename.
  let renaming = $state<string | null>(null);
  let renameValue = $state('');

  function startRename(shorthand: string) {
    renaming = shorthand;
    renameValue = shorthand;
  }
  async function confirmRename() {
    const from = renaming;
    const to = renameValue.trim();
    renaming = null;
    if (from && to && to !== from) await repo.renameBranch(from, to);
  }

  // Context-menu state (one menu at a time).
  let branchMenu = $state<{ x: number; y: number; branch: BranchInfo } | null>(null);
  let stashMenu = $state<{ x: number; y: number; index: number; message: string } | null>(null);

  function openBranchMenu(e: MouseEvent, branch: BranchInfo) {
    e.preventDefault();
    stashMenu = null;
    branchMenu = { x: e.clientX, y: e.clientY, branch };
  }
  function openStashMenu(e: MouseEvent, index: number, message: string) {
    e.preventDefault();
    branchMenu = null;
    stashMenu = { x: e.clientX, y: e.clientY, index, message };
  }

  // Pinned branches float to the top; ties keep the backend's alphabetical order
  // (Array.sort is stable).
  const localBranches = $derived(
    repo.branches
      .filter((b) => !b.isRemote)
      .filter((b) => b.shorthand.toLowerCase().includes(filter.toLowerCase()))
      .sort((a, b) => Number(repo.isPinned(b)) - Number(repo.isPinned(a))),
  );
  const remoteBranches = $derived(
    repo.branches
      .filter((b) => b.isRemote)
      .filter((b) => b.shorthand.toLowerCase().includes(filter.toLowerCase()))
      .sort((a, b) => Number(repo.isPinned(b)) - Number(repo.isPinned(a))),
  );
  const hasRemote = $derived(repo.remotes.length > 0);

  // Arrow keys move a highlight through the local branches; Enter checks out.
  const branchCursorClamped = $derived(
    Math.min(branchCursor, Math.max(0, localBranches.length - 1)),
  );
  function onBranchKeydown(e: KeyboardEvent) {
    handleListKeydown(e, {
      count: localBranches.length,
      index: branchCursorClamped,
      select: (i) => {
        branchCursor = i;
        focusListItem(branchEl, i);
      },
      activate: (i) => repo.checkout(localBranches[i].shorthand),
    });
  }

  // Remote branches: arrows move the highlight; Enter compares with current.
  const remoteCursorClamped = $derived(
    Math.min(remoteCursor, Math.max(0, remoteBranches.length - 1)),
  );
  function onRemoteKeydown(e: KeyboardEvent) {
    handleListKeydown(e, {
      count: remoteBranches.length,
      index: remoteCursorClamped,
      select: (i) => {
        remoteCursor = i;
        focusListItem(remoteEl, i);
      },
      activate: (i) => repo.compareWith(remoteBranches[i].shorthand),
    });
  }

  // Stashes: arrows move the highlight; Enter applies the stash.
  const stashCursorClamped = $derived(Math.min(stashCursor, Math.max(0, repo.stashes.length - 1)));
  function onStashKeydown(e: KeyboardEvent) {
    handleListKeydown(e, {
      count: repo.stashes.length,
      index: stashCursorClamped,
      select: (i) => {
        stashCursor = i;
        focusListItem(stashEl, i);
      },
      activate: (i) => repo.stashApply(repo.stashes[i].index),
    });
  }

  async function confirmCreate() {
    const name = newBranchName.trim();
    if (!name) return;
    await repo.createBranch(name);
    newBranchName = '';
    creating = false;
  }
</script>

<aside
  class="sidebar"
  class:collapsed={panels.collapsed.sidebar}
  class:no-anim={panels.dragging}
  data-focus-region="sidebar"
>
  <div class="filter-row">
    <input class="filter" placeholder="Filter branches" bind:value={filter} />
    <button
      class="icon-btn"
      title="New branch"
      aria-label="New branch"
      onclick={() => (creating = !creating)}><PlusIcon width={14} height={14} /></button
    >
  </div>

  {#if creating}
    <div class="new-branch">
      <input
        class="filter"
        placeholder="New branch name"
        bind:value={newBranchName}
        onkeydown={(e) => {
          if (e.key === 'Enter') confirmCreate();
          if (e.key === 'Escape') creating = false;
        }}
      />
    </div>
  {/if}

  <div class="scroll">
    <div class="section-title">Local</div>
    <ul
      class="branch-list"
      role="listbox"
      aria-label="Local branches"
      bind:this={branchEl}
      onkeydown={onBranchKeydown}
    >
      {#each localBranches as b, i (b.name)}
        <li class="branch-row" oncontextmenu={(e) => openBranchMenu(e, b)}>
          {#if renaming === b.shorthand}
            <!-- svelte-ignore a11y_autofocus -->
            <input
              class="filter rename-input"
              autofocus
              bind:value={renameValue}
              onblur={confirmRename}
              onkeydown={(e) => {
                if (e.key === 'Enter') confirmRename();
                if (e.key === 'Escape') renaming = null;
              }}
            />
          {:else}
            <button
              class="branch"
              class:head={b.isHead}
              disabled={repo.busy}
              role="option"
              aria-selected={branchCursorClamped === i}
              data-nav-index={i}
              tabindex={branchCursorClamped === i ? 0 : -1}
              ondblclick={() => repo.checkout(b.shorthand)}
              title={`Double-click (or Enter) to checkout ${b.shorthand}`}
            >
              <span class="dot" class:on={b.isHead}></span>
              <span class="branch-name">{b.shorthand}</span>
            </button>
            <button
              class="branch-action pin-action"
              class:pinned={repo.isPinned(b)}
              title={repo.isPinned(b) ? `Unpin ${b.shorthand}` : `Pin ${b.shorthand}`}
              aria-label={repo.isPinned(b) ? `Unpin ${b.shorthand}` : `Pin ${b.shorthand}`}
              onclick={() => repo.togglePin(b)}
              ><PinIcon filled={repo.isPinned(b)} width={12} height={12} /></button
            >
            {#if !b.isHead}
              <button
                class="branch-action"
                title={`Compare ${b.shorthand} with current branch`}
                aria-label={`Compare ${b.shorthand} with current branch`}
                onclick={() => repo.compareWith(b.shorthand)}>⇄</button
              >
            {/if}
          {/if}
        </li>
      {:else}
        <li class="empty">No branches</li>
      {/each}
    </ul>

    {#if remoteBranches.length > 0}
      <div class="section-title">Remote</div>
      <ul
        class="branch-list"
        role="listbox"
        aria-label="Remote branches"
        bind:this={remoteEl}
        onkeydown={onRemoteKeydown}
      >
        {#each remoteBranches as b, i (b.name)}
          <li class="branch-row" oncontextmenu={(e) => openBranchMenu(e, b)}>
            <span
              class="branch remote"
              role="option"
              aria-selected={remoteCursorClamped === i}
              data-nav-index={i}
              tabindex={remoteCursorClamped === i ? 0 : -1}
              title={`Enter to compare ${b.shorthand} with current branch`}
            >
              <span class="branch-name">{b.shorthand}</span>
            </span>
            <button
              class="branch-action pin-action"
              class:pinned={repo.isPinned(b)}
              title={repo.isPinned(b) ? `Unpin ${b.shorthand}` : `Pin ${b.shorthand}`}
              aria-label={repo.isPinned(b) ? `Unpin ${b.shorthand}` : `Pin ${b.shorthand}`}
              onclick={() => repo.togglePin(b)}
              ><PinIcon filled={repo.isPinned(b)} width={12} height={12} /></button
            >
          </li>
        {/each}
      </ul>
    {/if}

    <div class="section-title stash-title">
      <span>Stashes</span>
      <button
        class="icon-btn"
        title="Stash all changes"
        aria-label="Stash all changes"
        disabled={repo.busy}
        onclick={() => repo.stashSave(null, true)}><DownloadIcon width={13} height={13} /></button
      >
    </div>
    <ul
      class="branch-list"
      role="listbox"
      aria-label="Stashes"
      bind:this={stashEl}
      onkeydown={onStashKeydown}
    >
      {#each repo.stashes as s, i (s.oid)}
        <li class="stash-row" oncontextmenu={(e) => openStashMenu(e, s.index, s.message)}>
          <span
            class="branch-name stash-msg"
            role="option"
            aria-selected={stashCursorClamped === i}
            data-nav-index={i}
            tabindex={stashCursorClamped === i ? 0 : -1}
            title={`${s.message} — Enter to apply`}>{s.message}</span
          >
          <span class="stash-actions">
            <button
              class="mini"
              title="Apply"
              disabled={repo.busy}
              onclick={() => repo.stashApply(s.index)}>Apply</button
            >
            <button
              class="mini"
              title="Pop"
              disabled={repo.busy}
              onclick={() => repo.stashPop(s.index)}>Pop</button
            >
            <button
              class="mini icon-only"
              title="Drop"
              aria-label="Drop stash"
              disabled={repo.busy}
              onclick={() => (pendingStashDrop = { index: s.index, message: s.message })}
              ><CloseIcon width={11} height={11} /></button
            >
          </span>
        </li>
      {:else}
        <li class="empty">No stashes</li>
      {/each}
    </ul>

    <WorktreesSection {repo} />
    <SubmodulesSection {repo} />
  </div>

  <div class="sync-bar">
    {#if hasRemote}
      <button class="sync-btn" disabled={repo.busy} onclick={() => repo.fetch()}>Fetch</button>
      <button class="sync-btn" disabled={repo.busy} onclick={() => repo.pull()}>Pull</button>
      <button class="sync-btn" disabled={repo.busy} onclick={() => repo.push()}>Push</button>
    {:else}
      <button
        class="sync-btn link-remote"
        disabled={repo.busy}
        title="Link this repository to a remote on GitHub, GitLab, etc."
        onclick={() => (repo.addRemoteOpen = true)}>Link to remote…</button
      >
    {/if}
  </div>
  {#if !panels.collapsed.sidebar}
    <PanelResizer panel="sidebar" edge="right" label="Resize sidebar" />
  {/if}
</aside>

{#if branchMenu}
  {@const b = branchMenu.branch}
  <ContextMenu x={branchMenu.x} y={branchMenu.y} open onclose={() => (branchMenu = null)}>
    <CtxItem
      onclick={() => {
        repo.togglePin(b);
        branchMenu = null;
      }}>{repo.isPinned(b) ? 'Unpin branch' : 'Pin branch'}</CtxItem
    >
    <CtxSep />
    {#if !b.isRemote}
      <CtxItem
        disabled={b.isHead || repo.busy}
        onclick={() => {
          repo.checkout(b.shorthand);
          branchMenu = null;
        }}>Checkout</CtxItem
      >
    {/if}
    {#if !b.isHead}
      <CtxItem
        onclick={() => {
          repo.compareWith(b.shorthand);
          branchMenu = null;
        }}>Compare with current…</CtxItem
      >
    {/if}
    {#if !b.isRemote}
      <CtxItem
        disabled={repo.busy}
        onclick={() => {
          startRename(b.shorthand);
          branchMenu = null;
        }}>Rename branch…</CtxItem
      >
    {/if}
    <CtxSep />
    <CtxItem
      onclick={() => {
        copyText(b.shorthand, 'Branch name copied');
        branchMenu = null;
      }}>Copy branch name</CtxItem
    >
    {#if !b.isRemote}
      <CtxSep />
      <CtxItem
        danger
        disabled={b.isHead || repo.busy}
        onclick={() => {
          pendingBranchDelete = b.shorthand;
          branchMenu = null;
        }}>Delete branch</CtxItem
      >
    {/if}
  </ContextMenu>
{/if}

{#if stashMenu}
  <ContextMenu x={stashMenu.x} y={stashMenu.y} open onclose={() => (stashMenu = null)}>
    <CtxItem
      disabled={repo.busy}
      onclick={() => {
        repo.stashApply(stashMenu!.index);
        stashMenu = null;
      }}>Apply</CtxItem
    >
    <CtxItem
      disabled={repo.busy}
      onclick={() => {
        repo.stashPop(stashMenu!.index);
        stashMenu = null;
      }}>Pop</CtxItem
    >
    <CtxSep />
    <CtxItem
      danger
      disabled={repo.busy}
      onclick={() => {
        pendingStashDrop = { index: stashMenu!.index, message: stashMenu!.message };
        stashMenu = null;
      }}>Drop</CtxItem
    >
  </ContextMenu>
{/if}

{#if pendingBranchDelete}
  <ConfirmDialog
    title="Delete branch"
    message={`Delete the branch “${pendingBranchDelete}”? This cannot be undone.`}
    confirmText="Delete"
    danger
    onconfirm={async () => {
      const name = pendingBranchDelete;
      pendingBranchDelete = null;
      if (name) await repo.deleteBranch(name);
    }}
    oncancel={() => (pendingBranchDelete = null)}
  />
{/if}

{#if pendingStashDrop}
  <ConfirmDialog
    title="Drop stash"
    message={`Drop the stash “${pendingStashDrop.message}”? This permanently discards it and cannot be undone.`}
    confirmText="Drop"
    danger
    onconfirm={async () => {
      const idx = pendingStashDrop?.index;
      pendingStashDrop = null;
      if (idx !== undefined) await repo.stashDrop(idx);
    }}
    oncancel={() => (pendingStashDrop = null)}
  />
{/if}

<style>
  .sidebar {
    position: relative;
    display: flex;
    flex-direction: column;
    width: var(--sidebar-width);
    flex-shrink: 0;
    background: var(--color-bg-secondary);
    border: 1px solid var(--color-border);
    border-radius: var(--panel-radius);
    opacity: var(--panel-opacity);
    overflow: hidden;
    transition:
      width var(--transition-md) ease,
      margin var(--transition-md) ease;
  }
  /* Collapse to zero width; the negative margin absorbs the now-empty flex gap
     so neighbouring panels slide flush. */
  .sidebar.collapsed {
    width: 0;
    border-width: 0;
    margin-right: calc(-1 * var(--panel-spacing));
  }
  /* Suppress the transition while a resize drag is tracking the pointer. */
  .sidebar.no-anim {
    transition: none;
  }

  .filter-row {
    display: flex;
    gap: var(--spacing-1);
    padding: var(--spacing-2);
  }

  .filter {
    flex: 1;
    padding: var(--spacing-1) var(--spacing-2);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-sm);
    background: var(--color-bg-primary);
    font-size: var(--font-size-sm);
    -webkit-user-select: text;
    user-select: text;
  }
  .filter:focus {
    outline: none;
    border-color: var(--color-accent);
  }

  .icon-btn {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 26px;
    height: 24px;
    border-radius: var(--radius-sm);
    color: var(--color-text-muted);
  }
  .icon-btn:hover {
    background: var(--color-bg-hover);
    color: var(--color-text-primary);
  }

  .new-branch {
    padding: 0 var(--spacing-2) var(--spacing-2);
  }

  .rename-input {
    margin: 0 var(--spacing-2);
    height: var(--row-height);
  }

  .section-title {
    padding: var(--spacing-2) var(--spacing-3) var(--spacing-1);
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--color-text-muted);
  }

  .scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
  }

  .branch-list {
    list-style: none;
  }

  .branch-row {
    display: flex;
    align-items: center;
  }
  .branch-row:hover {
    background: var(--list-row-hover);
  }
  .branch-action {
    opacity: 0;
    width: 22px;
    height: 22px;
    margin-right: var(--spacing-1);
    border-radius: var(--radius-sm);
    color: var(--color-text-muted);
    flex-shrink: 0;
  }
  .branch-row:hover .branch-action {
    opacity: 1;
  }
  .branch-action:hover {
    background: var(--color-bg-active);
    color: var(--color-text-primary);
  }
  .pin-action {
    display: flex;
    align-items: center;
    justify-content: center;
  }
  /* A pinned branch keeps its pin visible even when the row isn't hovered. */
  .pin-action.pinned {
    opacity: 1;
    color: var(--color-accent);
  }

  .branch {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    flex: 1;
    min-width: 0;
    height: var(--row-height);
    padding: 0 var(--spacing-3);
    text-align: left;
    font-size: var(--font-size-sm);
  }
  .branch:hover:not(:disabled) {
    background: var(--list-row-hover);
  }
  .branch.head {
    font-weight: var(--font-weight-semibold);
    color: var(--color-accent);
  }
  .branch.remote {
    color: var(--color-text-muted);
    cursor: default;
  }

  .dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: transparent;
  }
  .dot.on {
    background: var(--color-success);
  }

  .branch-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .empty {
    padding: var(--spacing-2) var(--spacing-3);
    color: var(--color-text-disabled);
    font-size: var(--font-size-sm);
  }

  .stash-title {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  .stash-row {
    display: flex;
    align-items: center;
    gap: var(--spacing-1);
    padding: 0 var(--spacing-2) 0 var(--spacing-3);
    min-height: var(--row-height);
  }
  .stash-msg {
    flex: 1;
    font-size: var(--font-size-sm);
  }
  .stash-actions {
    display: flex;
    gap: 2px;
    opacity: 0;
  }
  .stash-row:hover .stash-actions {
    opacity: 1;
  }
  .mini {
    padding: 0 var(--spacing-1);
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
  .mini:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }

  .sync-bar {
    display: flex;
    gap: var(--spacing-1);
    margin-top: auto;
    padding: var(--spacing-2);
    border-top: 1px solid var(--color-border);
  }

  .sync-btn {
    flex: 1;
    padding: var(--spacing-1);
    border-radius: var(--radius-sm);
    background: var(--color-bg-primary);
    border: 1px solid var(--color-border);
    font-size: var(--font-size-sm);
  }
  .sync-btn:hover:not(:disabled) {
    background: var(--color-bg-hover);
  }
  .sync-btn:disabled {
    color: var(--color-text-disabled);
    cursor: not-allowed;
  }
  .link-remote {
    color: var(--color-accent);
    border-color: var(--color-accent);
  }
  .link-remote:hover:not(:disabled) {
    background: var(--color-accent);
    color: var(--color-text-on-accent);
  }
</style>
