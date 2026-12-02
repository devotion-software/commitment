<script lang="ts">
  import type { RepoStore } from '$lib/stores/repo.svelte';
  import type { BranchInfo } from '$lib/types';
  import WorktreesSection from './WorktreesSection.svelte';
  import SubmodulesSection from './SubmodulesSection.svelte';
  import PlusIcon from '$lib/components/icons/PlusIcon.svelte';
  import PinIcon from '$lib/components/icons/PinIcon.svelte';
  import ConfirmDialog from '$lib/components/ui/ConfirmDialog.svelte';
  import ContextMenu from '$lib/components/ui/ContextMenu.svelte';
  import CtxItem from '$lib/components/ui/CtxItem.svelte';
  import CtxSep from '$lib/components/ui/CtxSep.svelte';
  import SidebarSection from '$lib/components/ui/SidebarSection.svelte';
  import { copyText } from '$lib/util/os';
  import { handleListKeydown, focusListItem } from '$lib/util/listNav';
  import { relTime, fullTime } from '$lib/util/time';
  import type { BranchStats } from '$lib/types';

  let {
    repo,
    detailed = false,
    section = 'branches',
  }: {
    repo: RepoStore;
    /** Full-size branch view: each local branch shows its stats in columns. */
    detailed?: boolean;
    /** Which lists to show: branches (local, remote, worktrees, submodules)
     *  for the Branches view, or the stashes for the Stashes view. */
    section?: 'branches' | 'stashes';
  } = $props();

  // Stats load the first time the detailed view shows; the repo store keeps
  // them fresh on every refresh after that.
  $effect(() => {
    if (detailed && repo.branchStats === null) repo.loadBranchStats();
  });
  const statsByName = $derived(new Map((repo.branchStats ?? []).map((st) => [st.name, st])));
  const statsBase = $derived(repo.branchStats?.find((st) => st.base)?.base ?? null);

  const isMerged = (st: BranchStats) => st.mergeState === 'merged' || st.mergeState === 'squashed';

  function remoteText(st: BranchStats): string {
    if (st.upstreamGone) return isMerged(st) ? 'Gone · merged' : 'Gone · not merged';
    if (!st.upstream) return 'Local only';
    const parts = [];
    if (st.ahead) parts.push(`↑${st.ahead}`);
    if (st.behind) parts.push(`↓${st.behind}`);
    return parts.length ? parts.join(' ') : 'In sync';
  }

  function remoteTitle(st: BranchStats): string | undefined {
    if (!st.upstreamGone) return st.upstream ?? undefined;
    return isMerged(st)
      ? `The remote branch was deleted, and everything on it is already in ${st.mergedInto}.`
      : `The remote branch was deleted, but this branch has changes that aren't in ${st.base ?? 'the base branch'}.`;
  }

  function baseTitle(st: BranchStats): string | undefined {
    const counts = `${st.baseAhead ?? 0} ahead, ${st.baseBehind ?? 0} behind ${st.base}`;
    if (st.mergeState === 'merged') return `Merged into ${st.mergedInto} (${counts})`;
    if (st.mergeState === 'squashed')
      return `All changes are already in ${st.mergedInto} — squash or rebase merged (${counts})`;
    if (st.mergeState === 'notMerged') return `Not merged: ${counts}`;
    return undefined;
  }

  function baseText(st: BranchStats): string {
    if (st.base === st.name) return 'Base';
    if (st.mergeState === 'merged') return 'Merged';
    if (st.mergeState === 'squashed') return 'Squash-merged';
    if (st.baseAhead === null) return '—';
    if (!st.baseAhead && !st.baseBehind) return 'Even';
    const parts = [];
    if (st.baseAhead) parts.push(`↑${st.baseAhead}`);
    if (st.baseBehind) parts.push(`↓${st.baseBehind}`);
    return parts.join(' ');
  }

  function authorsText(st: BranchStats): string {
    if (!st.authors.length) return '—';
    const shown = st.authors.slice(0, 2).map((a) => `${a.name} (${a.commits})`);
    const more = st.authors.length - shown.length;
    return shown.join(', ') + (more > 0 ? ` +${more}` : '');
  }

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
  // The "+" menu: one entry point for creating branches, stashes, worktrees
  // and submodules, so their section headers don't each need an add button.
  let addMenu = $state<{ x: number; y: number } | null>(null);
  let addingWorktree = $state(false);
  let addingSubmodule = $state(false);

  function openAddMenu(e: MouseEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    branchMenu = null;
    stashMenu = null;
    addMenu = { x: r.left, y: r.bottom + 4 };
  }

  function openBranchMenu(e: MouseEvent, branch: BranchInfo) {
    e.preventDefault();
    stashMenu = null;
    addMenu = null;
    branchMenu = { x: e.clientX, y: e.clientY, branch };
  }
  function openStashMenu(e: MouseEvent, index: number, message: string) {
    e.preventDefault();
    branchMenu = null;
    addMenu = null;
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

<div class="sidebar" class:detailed data-focus-region="sidebar">
  {#if section === 'branches'}
    <div class="filter-row">
      <input
        class="filter"
        placeholder="Filter branches (/)"
        aria-label="Filter branches"
        data-region-filter
        bind:value={filter}
        onkeydown={(e) => {
          if (e.key === 'Escape') {
            // Clear the filter and step back to the branch list.
            e.preventDefault();
            filter = '';
            focusListItem(branchEl, 0);
          } else if (e.key === 'ArrowDown' || e.key === 'Enter') {
            // Straight from the filter into the (filtered) list.
            e.preventDefault();
            focusListItem(branchEl, 0);
          }
        }}
      />
      <button
        class="icon-btn"
        title="New…"
        aria-label="New branch, stash, worktree or submodule"
        aria-haspopup="menu"
        onclick={openAddMenu}><PlusIcon width={14} height={14} /></button
      >
    </div>
  {/if}

  {#if creating && section === 'branches'}
    <div class="new-branch">
      <!-- svelte-ignore a11y_autofocus -->
      <input
        class="filter"
        autofocus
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
    {#if section === 'branches'}
      <SidebarSection id="local" title="Branches" count={localBranches.length}>
        {#if detailed}
          <div class="cols col-head" aria-hidden="true">
            <span>Branch</span>
            <span>Last commit</span>
            <span>Commits by</span>
            <span>Remote</span>
            <span title="Commits ahead (↑) of / behind (↓) the base branch"
              >vs {statsBase ?? 'base'}</span
            >
            <span>Changes</span>
            <span>Stashes</span>
            <span title="From the local reflog: when the branch was created or first fetched here"
              >Created</span
            >
          </div>
        {/if}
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
                  {#if detailed}
                    {@const st = statsByName.get(b.shorthand)}
                    <span class="cols">
                      <span class="cell name-cell">
                        <span class="dot" class:on={b.isHead}></span>
                        <span class="branch-name">{b.shorthand}</span>
                      </span>
                      {#if st}
                        <span class="cell commit-cell">
                          <span class="ellipsis">{st.lastCommitSummary ?? '—'}</span>
                          {#if st.lastCommitTime !== null}
                            <span class="sub" title={fullTime(st.lastCommitTime)}
                              >{st.lastCommitAuthor ?? 'Unknown'} · {relTime(
                                st.lastCommitTime,
                              )}</span
                            >
                          {/if}
                        </span>
                        <span
                          class="cell ellipsis muted"
                          title={st.authors.map((a) => `${a.name}: ${a.commits}`).join('\n') ||
                            undefined}>{authorsText(st)}</span
                        >
                        <span
                          class="cell ellipsis"
                          class:warn={st.upstreamGone && !isMerged(st)}
                          class:ok={st.upstreamGone && isMerged(st)}
                          class:muted={!st.upstream && !st.upstreamGone}
                          title={remoteTitle(st)}>{remoteText(st)}</span
                        >
                        <span
                          class="cell"
                          class:ok={isMerged(st)}
                          class:muted={!isMerged(st)}
                          title={baseTitle(st)}>{baseText(st)}</span
                        >
                        <span
                          class="cell"
                          class:warn={st.dirty}
                          class:muted={!st.dirty}
                          title={st.checkedOutAt ? `Checked out at ${st.checkedOutAt}` : undefined}
                          >{st.dirty === null ? '—' : st.dirty ? 'Uncommitted' : 'Clean'}</span
                        >
                        <span class="cell muted">{st.stashes || '—'}</span>
                        <span
                          class="cell muted"
                          title={st.createdTime !== null ? fullTime(st.createdTime) : undefined}
                          >{st.createdTime !== null ? relTime(st.createdTime) : '—'}</span
                        >
                      {:else}
                        <span class="cell muted loading">Loading…</span>
                      {/if}
                    </span>
                  {:else}
                    <span class="dot" class:on={b.isHead}></span>
                    <span class="branch-name">{b.shorthand}</span>
                  {/if}
                </button>
                <button
                  class="branch-action pin-action"
                  class:pinned={repo.isPinned(b)}
                  title={repo.isPinned(b) ? `Unpin ${b.shorthand}` : `Pin ${b.shorthand}`}
                  aria-label={repo.isPinned(b) ? `Unpin ${b.shorthand}` : `Pin ${b.shorthand}`}
                  onclick={() => repo.togglePin(b)}
                  ><PinIcon filled={repo.isPinned(b)} width={12} height={12} /></button
                >
              {/if}
            </li>
          {:else}
            <li class="empty">{filter ? 'No matching branches' : 'No branches'}</li>
          {/each}
        </ul>
      </SidebarSection>

      {#if remoteBranches.length > 0}
        <SidebarSection id="remote" title="Remote" count={remoteBranches.length}>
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
                  <span class="dot"></span>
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
        </SidebarSection>
      {/if}
    {/if}
    {#if section === 'stashes'}
      {#if repo.stashes.length === 0}
        <p class="empty-view">No stashes. Stash your changes to put them aside for later.</p>
      {/if}
    {/if}
    {#if section === 'stashes' && repo.stashes.length > 0}
      <SidebarSection id="stashes" title="Stashes" count={repo.stashes.length}>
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
                title={`${s.message} — Enter to apply, right-click for more`}>{s.message}</span
              >
            </li>
          {/each}
        </ul>
      </SidebarSection>
    {/if}

    {#if section === 'branches'}
      <WorktreesSection {repo} bind:adding={addingWorktree} />
      <SubmodulesSection {repo} bind:adding={addingSubmodule} />
    {/if}
  </div>
</div>

{#if addMenu}
  <ContextMenu x={addMenu.x} y={addMenu.y} open onclose={() => (addMenu = null)}>
    <CtxItem
      onclick={() => {
        creating = true;
        addMenu = null;
      }}>New branch…</CtxItem
    >
    <CtxItem
      disabled={repo.busy}
      onclick={() => {
        repo.stashSave(null, true);
        addMenu = null;
      }}>Stash all changes</CtxItem
    >
    <CtxSep />
    <CtxItem
      onclick={() => {
        addingWorktree = true;
        addMenu = null;
      }}>Add worktree…</CtxItem
    >
    <CtxItem
      onclick={() => {
        addingSubmodule = true;
        addMenu = null;
      }}>Add submodule…</CtxItem
    >
  </ContextMenu>
{/if}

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
  /* The Branches and Stashes views' content (the view area provides the
     shell). */
  .empty-view {
    padding: var(--spacing-4);
    font-size: var(--font-size-sm);
    color: var(--color-text-faint);
  }
  .sidebar {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-height: 0;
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
    font-size: var(--font-size-md);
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
  .branch-row:hover .branch-action,
  .branch-row:focus-within .branch-action {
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
    /* Grows when a long name wraps: the full branch name is always shown. */
    min-height: var(--row-height);
    padding: 3px var(--spacing-3);
    text-align: left;
    font-size: var(--font-size-md);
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
    flex-shrink: 0;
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
  /* Branch names never truncate — they wrap (at any character, since names
     like feature/very-long-thing have few spaces). Stash messages still do. */
  .branch .branch-name {
    overflow: visible;
    white-space: normal;
    overflow-wrap: anywhere;
  }

  /* ── Detailed branch table (the Branches view) ── */
  .detailed .scroll {
    overflow-x: auto;
  }
  .detailed .branch-list,
  .detailed .col-head {
    min-width: 960px;
  }
  .cols {
    display: grid;
    grid-template-columns:
      minmax(150px, 1.3fr) minmax(220px, 2.4fr) minmax(130px, 1.3fr) minmax(130px, 1fr)
      110px 100px 64px 84px;
    gap: var(--spacing-3);
    align-items: center;
    flex: 1;
    min-width: 0;
  }
  .col-head {
    /* Lines up with the rows: same left padding, room for the pin button. */
    padding: var(--spacing-1) calc(22px + var(--spacing-1) + var(--spacing-3)) var(--spacing-1)
      var(--spacing-3);
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
    color: var(--color-text-muted);
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }
  .detailed .branch {
    min-height: 44px;
    padding-top: var(--spacing-1);
    padding-bottom: var(--spacing-1);
  }
  .cell {
    min-width: 0;
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-normal);
    color: var(--color-text-primary);
  }
  .name-cell {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    font-size: var(--font-size-md);
  }
  .branch.head .name-cell {
    font-weight: var(--font-weight-semibold);
    color: var(--color-accent);
  }
  .commit-cell {
    display: flex;
    flex-direction: column;
    gap: 1px;
  }
  .ellipsis,
  .sub {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .sub {
    font-size: var(--font-size-xs);
    color: var(--color-text-muted);
  }
  .cell.muted {
    color: var(--color-text-muted);
  }
  .cell.warn {
    color: var(--color-warning);
  }
  .cell.ok {
    color: var(--color-success);
  }
  .loading {
    grid-column: 2 / -1;
  }

  .empty {
    padding: var(--spacing-2) var(--spacing-3);
    color: var(--color-text-disabled);
    font-size: var(--font-size-sm);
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
    font-size: var(--font-size-md);
  }
</style>
