<script lang="ts">
  import { fuzzyFilter } from '$lib/util/fuzzy';
  import type { RepoStore } from '$lib/stores/repo.svelte';
  import CheckIcon from '$lib/components/icons/CheckIcon.svelte';
  import PlusIcon from '$lib/components/icons/PlusIcon.svelte';
  import { portal } from '$lib/actions/portal';
  import { restoreFocus } from '$lib/actions/restoreFocus';

  interface Props {
    repo: RepoStore;
    /** Element the popover hangs beneath. */
    anchor: HTMLElement | undefined;
    open: boolean;
    onclose: () => void;
  }

  let { repo, anchor, open, onclose }: Props = $props();

  let query = $state('');
  let cursor = $state(0);
  let popEl = $state<HTMLDivElement>();
  let listEl = $state<HTMLUListElement>();
  let inputEl = $state<HTMLInputElement>();
  let top = $state(0);
  let left = $state(0);

  type Row = { kind: 'branch'; name: string; isHead: boolean } | { kind: 'create'; name: string };

  // Local branches, pinned first (matching the sidebar), filtered by the query.
  // When the query names a branch that doesn't exist, offer to create it — the
  // GitHub Desktop flow of "type a name, press Enter".
  const rows = $derived.by<Row[]>(() => {
    const q = query.trim().toLowerCase();
    const pinnedFirst = repo.branches
      .filter((b) => !b.isRemote)
      .sort((a, b) => Number(repo.isPinned(b)) - Number(repo.isPinned(a)));
    // Fuzzy: best matches first while typing.
    const branches = fuzzyFilter(pinnedFirst, q, (b) => b.shorthand);
    const out: Row[] = branches.map((b) => ({
      kind: 'branch',
      name: b.shorthand,
      isHead: b.isHead,
    }));
    const typed = query.trim();
    if (typed && !branches.some((b) => b.shorthand === typed)) {
      out.push({ kind: 'create', name: typed });
    }
    return out;
  });

  const cursorClamped = $derived(Math.min(cursor, Math.max(0, rows.length - 1)));

  // Reset and position each time the picker opens.
  $effect(() => {
    if (!open) return;
    query = '';
    cursor = 0;
    if (anchor) {
      const r = anchor.getBoundingClientRect();
      top = r.bottom + 6;
      left = Math.max(8, Math.min(r.left, window.innerWidth - 320 - 8));
    }
    function onMousedown(e: MouseEvent) {
      const t = e.target as Node;
      if (!popEl?.contains(t) && !anchor?.contains(t)) onclose();
    }
    document.addEventListener('mousedown', onMousedown, true);
    return () => document.removeEventListener('mousedown', onMousedown, true);
  });

  // Focus the filter whenever the picker opens. `autofocus` alone isn't
  // enough: the popover is portalled (moved after it's created) and the key
  // that opened it can leave focus to the page, so focus once it's in place,
  // and again next frame in case something took it back.
  $effect(() => {
    if (!open || !inputEl) return;
    const input = inputEl;
    input.focus();
    const frame = requestAnimationFrame(() => {
      if (document.activeElement !== input) input.focus();
    });
    return () => cancelAnimationFrame(frame);
  });

  // Keep the highlighted row in view while arrowing through a long list.
  $effect(() => {
    const el = listEl?.children[cursorClamped] as HTMLElement | undefined;
    el?.scrollIntoView?.({ block: 'nearest' });
  });

  async function activate(row: Row) {
    onclose();
    if (row.kind === 'create') await repo.createBranch(row.name, true);
    else if (!row.isHead) await repo.checkout(row.name);
  }

  function onKeydown(e: KeyboardEvent) {
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      cursor = rows.length ? (cursorClamped + 1) % rows.length : 0;
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      cursor = rows.length ? (cursorClamped - 1 + rows.length) % rows.length : 0;
    } else if (e.key === 'Enter') {
      e.preventDefault();
      const row = rows[cursorClamped];
      if (row) activate(row);
    } else if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      onclose();
    }
  }
</script>

{#if open}
  <div
    bind:this={popEl}
    class="picker"
    style:top="{top}px"
    style:left="{left}px"
    use:portal
    use:restoreFocus
  >
    <input
      bind:this={inputEl}
      class="search"
      placeholder="Switch or create branch…"
      aria-label="Filter branches"
      aria-controls="branch-picker-list"
      aria-activedescendant={rows.length ? `branch-picker-${cursorClamped}` : undefined}
      bind:value={query}
      oninput={() => (cursor = 0)}
      onkeydown={onKeydown}
    />
    <ul id="branch-picker-list" class="list" role="listbox" bind:this={listEl}>
      {#each rows as row, i (row.kind + row.name)}
        <li
          id="branch-picker-{i}"
          class="row"
          class:active={i === cursorClamped}
          class:create={row.kind === 'create'}
          role="option"
          aria-selected={i === cursorClamped}
          onmousemove={() => (cursor = i)}
          onmousedown={(e) => {
            e.preventDefault();
            activate(row);
          }}
        >
          {#if row.kind === 'create'}
            <span class="icon"><PlusIcon width={12} height={12} /></span>
            <span class="name">Create branch “{row.name}”</span>
          {:else}
            <span class="icon">
              {#if row.isHead}<CheckIcon width={12} height={12} />{/if}
            </span>
            <span class="name" class:head={row.isHead}>{row.name}</span>
          {/if}
        </li>
      {:else}
        <li class="empty">No branches</li>
      {/each}
    </ul>
  </div>
{/if}

<style>
  .picker {
    position: fixed;
    z-index: 600;
    width: 320px;
    display: flex;
    flex-direction: column;
    background: var(--color-bg-overlay);
    -webkit-backdrop-filter: var(--glass-blur);
    backdrop-filter: var(--glass-blur);
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-md);
    box-shadow: var(--shadow-md);
    overflow: hidden;
  }

  .search {
    margin: var(--spacing-2);
    padding: var(--spacing-1) var(--spacing-2);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-sm);
    background: var(--color-bg-primary);
    font-size: var(--font-size-md);
    -webkit-user-select: text;
    user-select: text;
  }
  .search:focus {
    outline: none;
    border-color: var(--color-accent);
  }

  .list {
    list-style: none;
    max-height: 320px;
    overflow-y: auto;
    padding: 0 var(--spacing-1) var(--spacing-1);
  }

  .row {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    min-height: var(--row-height);
    padding: 3px var(--spacing-2);
    border-radius: var(--radius-sm);
    font-size: var(--font-size-md);
    cursor: pointer;
  }
  .row.active {
    background: var(--color-accent-subtle);
  }
  .row.create {
    color: var(--color-accent);
  }

  .icon {
    display: inline-flex;
    width: 12px;
    flex-shrink: 0;
    color: var(--color-accent);
  }

  /* Full branch names, wrapped when long. */
  .name {
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .name.head {
    font-weight: var(--font-weight-semibold);
  }

  .empty {
    padding: var(--spacing-2);
    color: var(--color-text-disabled);
    font-size: var(--font-size-sm);
  }
</style>
