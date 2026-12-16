<!--
  RemoteRepoPicker — "Your repositories": a filter over every repository your
  linked accounts can reach, grouped by owner (you, then your organisations /
  groups / workspaces). ↑/↓ in the filter move the highlight, Enter picks.
  Used by the Clone dialog and by linking a folder to a remote.
-->
<script lang="ts">
  import { tick, untrack } from 'svelte';
  import Spinner from '$lib/components/ui/Spinner.svelte';
  import LockIcon from '$lib/components/icons/LockIcon.svelte';
  import { useAccounts } from '$lib/stores/accounts.svelte';
  import {
    useRemoteRepos,
    forgeAccounts,
    type RemoteRepoItem,
  } from '$lib/stores/remoteRepos.svelte';
  import { fuzzyFilter } from '$lib/util/fuzzy';

  let {
    pickedKey = null,
    onpick,
    disabled = false,
    autofocus = false,
  }: {
    /** The repository picked, shown selected. */
    pickedKey?: string | null;
    onpick: (_item: RemoteRepoItem) => void;
    disabled?: boolean;
    autofocus?: boolean;
  } = $props();

  const accounts = useAccounts();
  const remoteRepos = useRemoteRepos();
  const listed = $derived(forgeAccounts(accounts.accounts));

  $effect(() => {
    remoteRepos.loadAll(listed);
  });

  let query = $state('');
  /** Highlighted row in the list (keyboard), as an index into `pickable`. */
  let highlight = $state(0);
  let listEl = $state<HTMLElement>();

  type Row = { kind: 'header'; label: string; key: string } | ({ kind: 'repo' } & RemoteRepoItem);

  const byAccount = $derived(remoteRepos.byAccount);
  const showAccount = $derived(listed.length > 1);
  const loadingAny = $derived(listed.some((a) => byAccount[a.id]?.loading));
  const problems = $derived(
    listed
      .filter((a) => byAccount[a.id]?.error)
      .map((a) => `${a.username} on ${a.host}: ${byAccount[a.id].error}`),
  );

  const rows = $derived.by<Row[]>(() => {
    const matched = fuzzyFilter(remoteRepos.items(listed), query.trim(), (i) => i.repo.fullName);
    // Group by account + owner, in the order each group first appears.
    const groups = new Map<string, { label: string; items: RemoteRepoItem[] }>();
    for (const i of matched) {
      const g = `${i.account.id}:${i.repo.owner}`;
      if (!groups.has(g)) {
        const who = showAccount ? ` · ${i.account.username} on ${i.account.host}` : '';
        groups.set(g, { label: `${i.repo.owner}${who}`, items: [] });
      }
      groups.get(g)!.items.push(i);
    }
    const out: Row[] = [];
    for (const [key, g] of groups) {
      out.push({ kind: 'header', label: g.label, key: `h:${key}` });
      for (const i of g.items) out.push({ kind: 'repo', ...i });
    }
    return out;
  });
  const pickable = $derived(
    rows.filter((r): r is { kind: 'repo' } & RemoteRepoItem => r.kind === 'repo'),
  );

  $effect(() => {
    // Picked from outside (a suggestion): the highlight starts there.
    const key = pickedKey;
    untrack(() => {
      const i = pickable.findIndex((p) => p.key === key);
      if (i >= 0) highlight = i;
    });
  });

  $effect(() => {
    // Keep the highlight on a row while the list changes.
    if (highlight >= pickable.length) highlight = Math.max(0, pickable.length - 1);
  });

  function pick(item: RemoteRepoItem) {
    highlight = pickable.findIndex((p) => p.key === item.key);
    onpick(item);
  }

  async function moveHighlight(dir: 1 | -1) {
    if (!pickable.length) return;
    highlight = Math.min(pickable.length - 1, Math.max(0, highlight + dir));
    await tick();
    listEl?.querySelector(`[data-repo-index="${highlight}"]`)?.scrollIntoView({ block: 'nearest' });
  }

  function onFilterKeydown(e: KeyboardEvent) {
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      void moveHighlight(e.key === 'ArrowDown' ? 1 : -1);
    } else if (e.key === 'Enter' && !(e.metaKey || e.ctrlKey)) {
      const item = pickable[highlight];
      // Already picked: leave Enter to the dialog's main button.
      if (!item || item.key === pickedKey) return;
      e.preventDefault();
      pick(item);
    }
  }
</script>

{#if listed.length}
  <div class="field">
    <span class="field-label">Your repositories</span>
    <!-- svelte-ignore a11y_autofocus -->
    <input
      {autofocus}
      class="input"
      placeholder="Filter by name or owner"
      aria-label="Filter your repositories"
      bind:value={query}
      {disabled}
      oninput={() => (highlight = 0)}
      onkeydown={onFilterKeydown}
    />
    <div class="repo-list" role="listbox" aria-label="Your repositories" bind:this={listEl}>
      {#each rows as row (row.key)}
        {#if row.kind === 'header'}
          <div class="group" role="presentation">{row.label}</div>
        {:else}
          {@const index = pickable.indexOf(row)}
          <button
            class="repo"
            role="option"
            tabindex="-1"
            data-repo-index={index}
            aria-selected={pickedKey === row.key}
            class:picked={pickedKey === row.key}
            class:highlight={index === highlight}
            title={row.repo.description ?? row.repo.fullName}
            {disabled}
            onclick={() => pick(row)}
          >
            <span class="repo-name">{row.repo.name}</span>
            {#if row.repo.private}<span class="lock" title="Private"
                ><LockIcon width={11} height={11} /></span
              >{/if}
            {#if row.repo.description}<span class="repo-desc">{row.repo.description}</span>{/if}
          </button>
        {/if}
      {:else}
        <p class="list-note">
          {#if loadingAny}
            <Spinner size={12} /> Finding your repositories…
          {:else if query.trim()}
            No repositories match “{query.trim()}”.
          {:else}
            No repositories found.
          {/if}
        </p>
      {/each}
      {#if loadingAny && rows.length}
        <p class="list-note"><Spinner size={12} /> Finding more…</p>
      {/if}
    </div>
    {#each problems as p (p)}
      <p class="list-problem">Couldn't list {p}</p>
    {/each}
  </div>
{/if}

<style>
  .field {
    display: flex;
    flex-direction: column;
    gap: var(--spacing-1);
  }
  .field-label {
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
    color: var(--color-text-secondary);
  }
  .input {
    width: 100%;
    height: var(--control-height);
    padding: 0 var(--spacing-3);
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-md);
    background: var(--color-bg-input);
    color: var(--color-text-primary);
    font-size: var(--font-size-sm);
  }
  .input:focus {
    outline: none;
    border-color: var(--color-accent);
  }
  .repo-list {
    height: 220px;
    overflow-y: auto;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-md);
    background: var(--color-bg-input);
    padding: 2px 0;
  }
  .group {
    position: sticky;
    top: 0;
    padding: 6px var(--spacing-3) 2px;
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
    color: var(--color-text-muted);
    background: var(--color-bg-overlay);
  }
  .repo {
    display: flex;
    align-items: baseline;
    gap: var(--spacing-2);
    width: 100%;
    padding: 4px var(--spacing-3) 4px var(--spacing-4);
    text-align: left;
    font-size: var(--font-size-sm);
    color: var(--color-text-primary);
    min-width: 0;
  }
  .repo:hover {
    background: var(--color-bg-hover);
  }
  .repo.highlight {
    background: var(--color-bg-hover);
  }
  .repo.picked {
    background: var(--color-accent-subtle);
  }
  .repo-name {
    flex-shrink: 0;
    font-weight: var(--font-weight-medium);
  }
  .lock {
    flex-shrink: 0;
    color: var(--color-text-muted);
    align-self: center;
    display: inline-flex;
  }
  .repo-desc {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--color-text-muted);
    font-size: var(--font-size-xs);
  }
  .list-note {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    padding: var(--spacing-2) var(--spacing-3);
    font-size: var(--font-size-sm);
    color: var(--color-text-muted);
  }
  .list-problem {
    font-size: var(--font-size-xs);
    color: var(--color-warning, var(--color-text-muted));
  }
</style>
