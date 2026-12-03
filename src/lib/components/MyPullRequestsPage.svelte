<!--
  My pull requests: your open pull requests across every saved repository,
  with their checks, and the ones waiting for your review. Fills the window
  like the Repos page; Enter opens one in its repository's Pull requests view.
-->
<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { open as openShell } from '@tauri-apps/plugin-shell';
  import type { MyPullRequest } from '$lib/types';
  import { useMyPrs } from '$lib/stores/myPrs.svelte';
  import { checksSummary } from '$lib/util/checks';
  import { handleListKeydown } from '$lib/util/listNav';
  import { relTime } from '$lib/util/time';
  import Kbd from '$lib/components/ui/Kbd.svelte';
  import ErrorMessage from '$lib/components/ErrorMessage.svelte';

  let {
    backName = null,
    onBack,
    onOpen,
  }: {
    /** The open repository's name, for "Back to …". */
    backName?: string | null;
    onBack?: () => void;
    /** Open a pull request in its repository. */
    onOpen: (_item: MyPullRequest) => void;
  } = $props();

  const store = useMyPrs();

  const items = $derived(store.data?.items ?? []);
  const groups = $derived(
    [
      {
        id: 'author',
        label: 'Yours',
        items: items.filter((i) => i.role === 'author'),
      },
      {
        id: 'reviewer',
        label: 'Waiting for your review',
        items: items.filter((i) => i.role === 'reviewer'),
      },
    ].filter((g) => g.items.length),
  );
  /** Rows in display order, for the arrow keys. */
  const ordered = $derived(groups.flatMap((g) => g.items));
  const keyOf = (i: MyPullRequest) => `${i.repoPath}#${i.pr.number}`;
  const indexOf = $derived(new Map(ordered.map((it, i) => [keyOf(it), i])));

  let selected = $state(0);
  const at = $derived(Math.min(selected, Math.max(0, ordered.length - 1)));
  let listEl = $state<HTMLElement>();

  function selectAt(i: number) {
    selected = i;
    listEl?.querySelector<HTMLElement>(`[data-nav-index="${i}"]`)?.focus();
  }

  const since = (iso: string) => {
    const t = Date.parse(iso);
    return Number.isNaN(t) ? '' : relTime(Math.floor(t / 1000));
  };

  function pill(i: MyPullRequest): { label: string; tone: string } {
    if (i.pr.draft || i.pr.state === 'draft') return { label: 'Draft', tone: 'draft' };
    if (i.pr.hasConflicts) return { label: 'Conflicts', tone: 'bad' };
    return { label: 'Open', tone: 'open' };
  }

  function openOnForge(i: MyPullRequest) {
    if (i.pr.webUrl) void openShell(i.pr.webUrl).catch(() => {});
  }

  onMount(async () => {
    await store.load();
    await tick();
    if (ordered.length) selectAt(0);
  });
</script>

<svelte:window
  onkeydown={(e) => {
    if (
      e.key === 'Escape' &&
      onBack &&
      !e.defaultPrevented &&
      !document.querySelector('[aria-modal]')
    ) {
      e.preventDefault();
      onBack();
    }
  }}
/>

<div class="page motion-rise" data-focus-region="my-prs">
  <header class="head">
    <h1>My pull requests</h1>
    {#if store.data}<span class="count">{items.length}</span>{/if}
    <span class="grow"></span>
    {#if store.loading}
      <span class="note">Checking your repositories…</span>
    {:else if store.loadedAt}
      <span class="note">Updated {relTime(store.loadedAt)}</span>
    {/if}
    <button class="btn ghost" disabled={store.loading} onclick={() => void store.load()}
      >Refresh</button
    >
    {#if onBack && backName}
      <button class="btn ghost" onclick={onBack}>
        Back to {backName}
        <Kbd single chord="Escape" />
      </button>
    {/if}
  </header>

  {#if store.error}<ErrorMessage message={store.error} />{/if}

  {#if !store.data && store.loading}
    <p class="empty">Looking through your saved repositories for pull requests…</p>
  {:else if store.data && !items.length}
    <p class="empty">
      No open pull requests of yours, and none waiting for your review, in your saved repositories.
    </p>
  {:else}
    <div
      class="list"
      role="listbox"
      aria-label="My pull requests"
      tabindex="-1"
      bind:this={listEl}
      onkeydown={(e) =>
        handleListKeydown(e, {
          count: ordered.length,
          index: at,
          select: selectAt,
          activate: (i) => ordered[i] && onOpen(ordered[i]),
        })}
    >
      {#each groups as g (g.id)}
        <div class="group-label" role="presentation">{g.label} · {g.items.length}</div>
        <section class="card" role="presentation">
          {#each g.items as item (keyOf(item))}
            {@const i = indexOf.get(keyOf(item)) ?? -1}
            {@const p = pill(item)}
            {@const cs = checksSummary(item.ci)}
            <div
              class="row"
              role="option"
              aria-selected={at === i}
              data-nav-index={i}
              tabindex={at === i ? 0 : -1}
              onclick={() => (selected = i)}
              ondblclick={() => onOpen(item)}
              onkeydown={() => {}}
            >
              <span class="line1">
                <span class="pill {p.tone}">{p.label}</span>
                <span class="title">{item.pr.title}</span>
                <span class="when">{since(item.pr.updatedAt)}</span>
              </span>
              <span class="line2">
                <span class="repo">{item.repoName}</span>
                <span class="meta">#{item.pr.number}</span>
                <span class="branch mono">{item.pr.sourceBranch} → {item.pr.targetBranch}</span>
                {#if cs}
                  <span class="checks {cs.tone}">{cs.text}</span>
                {:else if item.role === 'author'}
                  <span class="meta">No checks</span>
                {:else}
                  <span class="meta">by {item.pr.author}</span>
                {/if}
                <span class="grow"></span>
                <button
                  class="mini"
                  tabindex="-1"
                  onclick={(e) => {
                    e.stopPropagation();
                    onOpen(item);
                  }}>Open</button
                >
                {#if item.pr.webUrl}
                  <button
                    class="mini"
                    tabindex="-1"
                    onclick={(e) => {
                      e.stopPropagation();
                      openOnForge(item);
                    }}>On the web</button
                  >
                {/if}
              </span>
            </div>
          {/each}
        </section>
      {/each}
    </div>
  {/if}

  {#if store.data?.problems.length}
    <section class="problems">
      <h2>Couldn’t check</h2>
      <ul>
        {#each store.data.problems as pr (pr.repoPath)}
          <li><strong>{pr.repoName}</strong> — {pr.message}</li>
        {/each}
      </ul>
    </section>
  {/if}
</div>

<style>
  .page {
    flex: 1;
    min-width: 0;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: var(--spacing-4);
    padding: 22px var(--spacing-8) 18px;
  }
  .head {
    display: flex;
    align-items: baseline;
    gap: var(--spacing-2);
  }
  .head h1 {
    margin: 0;
    font-size: 22px;
    font-weight: var(--font-weight-semibold);
  }
  .count,
  .note {
    font-size: var(--font-size-sm);
    color: var(--color-text-muted);
  }
  .grow {
    flex: 1;
    min-width: 0;
  }
  .empty {
    margin: var(--spacing-8) auto;
    max-width: 420px;
    text-align: center;
    color: var(--color-text-muted);
  }

  .list {
    display: flex;
    flex-direction: column;
    gap: var(--spacing-2);
    outline: none;
  }
  .group-label {
    margin-top: var(--spacing-2);
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
    color: var(--color-text-tertiary);
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }
  .card {
    display: flex;
    flex-direction: column;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-lg);
    background: var(--color-bg-card);
    overflow: hidden;
  }
  .row {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: var(--spacing-2) var(--spacing-3);
    cursor: default;
    text-align: left;
  }
  .row + .row {
    border-top: 1px solid var(--color-border);
  }
  .line1,
  .line2 {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    min-width: 0;
  }
  .title {
    flex: 1;
    min-width: 0;
    font-weight: var(--font-weight-medium);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .when,
  .meta {
    flex-shrink: 0;
    font-size: var(--font-size-sm);
    color: var(--color-text-muted);
  }
  .line2 {
    font-size: var(--font-size-sm);
  }
  .repo {
    flex-shrink: 0;
    font-weight: var(--font-weight-semibold);
  }
  .branch {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--color-text-secondary);
  }
  .pill {
    flex-shrink: 0;
    padding: 1px 8px;
    border-radius: 9px;
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
  }
  .pill.open {
    background: var(--color-success-subtle);
    color: var(--color-success-text);
  }
  .pill.draft {
    background: var(--color-bg-active);
    color: var(--color-text-secondary);
  }
  .pill.bad {
    background: var(--color-danger-subtle);
    color: var(--color-danger-text);
  }
  .checks {
    flex-shrink: 0;
  }
  .checks.ok {
    color: var(--color-success-text);
  }
  .checks.bad {
    color: var(--color-danger-text);
  }
  .checks.wait {
    color: var(--color-warning-text);
  }
  .mini {
    flex-shrink: 0;
    opacity: 0;
  }
  .row:hover .mini,
  .row[aria-selected='true'] .mini {
    opacity: 1;
  }

  .problems h2 {
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-semibold);
    color: var(--color-text-secondary);
  }
  .problems ul {
    margin: var(--spacing-1) 0 0;
    padding-left: var(--spacing-4);
    font-size: var(--font-size-sm);
    color: var(--color-text-muted);
  }
</style>
