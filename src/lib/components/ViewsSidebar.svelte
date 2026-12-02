<!--
  ViewsSidebar — the left column of a repository window (SPEC §2): the five
  views with their counts and keycaps, then Settings and All shortcuts at the
  bottom. ↑/↓ open each view as they reach it (the keyboard stays here);
  Enter or a click opens one and moves into it. Settings only opens on Enter
  or a click.
-->
<script lang="ts">
  import type { RepoStore, ViewMode } from '$lib/stores/repo.svelte';
  import { useKeybindings } from '$lib/stores/keybindings.svelte';
  import { handleListKeydown, focusListItem } from '$lib/util/listNav';
  import Kbd from '$lib/components/ui/Kbd.svelte';
  import { useAccounts } from '$lib/stores/accounts.svelte';
  import { onMount } from 'svelte';

  interface Props {
    repo: RepoStore;
    /** Open a view; `focus` also moves the keyboard into its list. */
    onView: (_view: ViewMode, _focus: boolean) => void;
    onSettings: () => void;
    onShortcuts: () => void;
  }

  let { repo, onView, onSettings, onShortcuts }: Props = $props();

  const kb = useKeybindings();
  const accounts = useAccounts();
  onMount(() => {
    if (!accounts.accounts.length) void accounts.load();
  });
  // The PR count needs the list; fetch it once in the background.
  $effect(() => {
    if (repo.hasForge && !repo.prLoaded && !repo.prLoading) void repo.loadPullRequests();
  });

  /** Pull requests needing your attention: yours, plus ones waiting for your review. */
  const prAttention = $derived.by(() => {
    if (!repo.hasForge || !repo.prLoaded) return null;
    const mine = new Set(accounts.accounts.map((a) => a.username.toLowerCase()));
    const isMine = (who: string) => mine.has(who.toLowerCase());
    return repo.pullRequests.filter((p) => isMine(p.author) || p.requestedReviewers.some(isMine))
      .length;
  });

  /** Files with changes, staged or not (a partly staged file counts once). */
  const changedCount = $derived.by(() => {
    const s = repo.status;
    if (!s) return null;
    return new Set([...s.staged, ...s.unstaged].map((e) => e.path)).size;
  });

  type Item = {
    id: ViewMode | 'settings';
    label: string;
    command: string;
    count?: number | null;
  };

  const views = $derived<Item[]>([
    { id: 'changes', label: 'Changes', command: 'show-changes', count: changedCount },
    { id: 'history', label: 'History', command: 'show-history' },
    {
      id: 'branches',
      label: 'Branches',
      command: 'show-branches',
      count: repo.branches.filter((b) => !b.isRemote).length,
    },
    { id: 'stashes', label: 'Stashes', command: 'show-stashes', count: repo.stashes.length },
    {
      id: 'prs',
      label: 'Pull requests',
      command: 'show-prs',
      count: prAttention,
    },
  ]);

  const items = $derived<Item[]>([
    ...views,
    { id: 'settings', label: 'Settings', command: 'open-settings' },
  ]);

  let listEl = $state<HTMLElement>();
  /** The keyboard cursor; follows the current view until the user arrows. */
  let cursor = $state<number | null>(null);
  const current = $derived(views.findIndex((v) => v.id === repo.view));
  const focusIndex = $derived(cursor ?? Math.max(0, current));

  function activate(i: number) {
    const item = items[i];
    if (!item) return;
    if (item.id === 'settings') onSettings();
    else onView(item.id, true);
  }

  function onKeydown(e: KeyboardEvent) {
    handleListKeydown(e, {
      count: items.length,
      index: focusIndex,
      select: (i) => {
        cursor = i;
        focusListItem(listEl, i);
        const item = items[i];
        if (item && item.id !== 'settings') onView(item.id, false);
      },
      activate,
    });
  }
</script>

<nav class="views-nav" aria-label="Views" data-focus-region="views">
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <ul
    class="items"
    bind:this={listEl}
    onkeydown={onKeydown}
    onfocusout={(e) => {
      if (!listEl?.contains(e.relatedTarget as Node | null)) cursor = null;
    }}
  >
    {#each items as item, i (item.id)}
      {#if item.id === 'settings'}
        <li class="spacer" aria-hidden="true"></li>
      {/if}
      <li>
        <button
          class="item"
          class:active={item.id === repo.view}
          aria-current={item.id === repo.view ? 'page' : undefined}
          data-nav-index={i}
          tabindex={focusIndex === i ? 0 : -1}
          onclick={() => activate(i)}
        >
          <span class="label">
            {item.label}
            {#if item.count != null && (item.count > 0 || item.id === 'changes')}
              <span class="count">{item.count}</span>
            {/if}
          </span>
          <Kbd single chord={kb.chordFor(item.command)} />
        </button>
      </li>
    {/each}
  </ul>
  <button class="shortcuts" onclick={onShortcuts}>
    <span>All shortcuts</span>
    <Kbd single chord="?" />
  </button>
</nav>

<style>
  .views-nav {
    display: flex;
    flex-direction: column;
    flex-shrink: 0;
    width: var(--nav-width);
    padding: var(--spacing-3) var(--spacing-2);
    background: var(--color-bg-chrome);
    border-right: 1px solid var(--color-border);
    overflow-y: auto;
  }

  .items {
    display: flex;
    flex-direction: column;
    flex: 1;
    gap: 2px;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .spacer {
    flex: 1;
  }

  .item {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--spacing-2);
    width: 100%;
    padding: 7px 10px;
    border-radius: var(--radius-md);
    color: var(--color-text-tertiary);
    font-size: var(--font-size-md);
    text-align: left;
    transition:
      background-color var(--duration-state) var(--ease-out),
      color var(--duration-state) var(--ease-out);
  }
  .item:hover {
    background: var(--color-divider);
    color: var(--color-text-primary);
  }
  .item.active {
    background: var(--color-bg-active);
    color: var(--color-text-primary);
    font-weight: var(--font-weight-semibold);
  }
  /* The keyboard cursor: an inset accent edge and a tint, like the app's
     list selection. Keyed off keyboard use (not :focus-visible, which WebKit
     drops once a click has focused the list, hiding the cursor as ↑/↓ move
     it). */
  .item:focus-visible,
  :global(:root[data-input='keyboard']) .item:focus {
    outline: none;
    background: var(--color-divider);
    color: var(--color-text-primary);
    box-shadow: inset 2px 0 0 var(--color-accent);
  }

  .count {
    margin-left: 4px;
    color: var(--color-text-faint);
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-normal);
  }

  .shortcuts {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-top: 2px;
    padding: 10px;
    border-radius: var(--radius-md);
    color: var(--color-text-muted);
    font-size: var(--font-size-sm);
    text-align: left;
  }
  .shortcuts:hover {
    background: var(--color-divider);
    color: var(--color-text-primary);
  }
</style>
