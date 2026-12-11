<!--
  ViewsSidebar — the left column of a repository window (SPEC §2): the five
  views with their counts and keycaps, then Settings and, at the very bottom,
  the collapse / expand button (⌘B). Every item has an icon; compact shows just
  the icon (name, count and key in its tooltip). ↑/↓ open each view as they reach it (the keyboard stays here);
  Enter or a click opens one and moves into it. Settings only opens on Enter
  or a click.
-->
<script lang="ts">
  import { plural } from '$lib/util/wording';
  import type { RepoStore, ViewMode } from '$lib/stores/repo.svelte';
  import { useKeybindings } from '$lib/stores/keybindings.svelte';
  import { handleListKeydown, focusListItem } from '$lib/util/listNav';
  import Kbd from '$lib/components/ui/Kbd.svelte';
  import { displayChord } from '$lib/keybindings/keymap';
  import { useAccounts } from '$lib/stores/accounts.svelte';
  import { onMount } from 'svelte';
  import SidebarLeftIcon from '$lib/components/icons/SidebarLeftIcon.svelte';

  interface Props {
    repo: RepoStore;
    /** Open a view; `focus` also moves the keyboard into its list. */
    onView: (_view: ViewMode, _focus: boolean) => void;
    onSettings: () => void;
    /** Switch between full and compact (icons only). */
    onToggleCompact: () => void;
    /** Icons only, in a narrow rail. */
    compact?: boolean;
  }

  let { repo, onView, onSettings, onToggleCompact, compact = false }: Props = $props();

  /** "Changes · 4 (C)": the compact rail's tooltip. */
  function tip(label: string, count: number | null | undefined, command: string): string {
    const key = displayChord(kb.chordFor(command));
    return `${label}${count ? ` · ${count}` : ''}${key ? ` (${key})` : ''}`;
  }

  const kb = useKeybindings();
  const accounts = useAccounts();
  onMount(() => {
    if (!accounts.accounts.length) void accounts.load();
  });
  // The PR count needs the list; fetch it once in the background.
  $effect(() => {
    if (repo.hasForge && !repo.prs.prLoaded && !repo.prs.prLoading)
      void repo.prs.loadPullRequests();
  });

  /** Pull requests needing your attention: yours, plus ones waiting for your review. */
  const prAttention = $derived.by(() => {
    if (!repo.hasForge || !repo.prs.prLoaded) return null;
    const mine = new Set(accounts.accounts.map((a) => a.username.toLowerCase()));
    const isMine = (who: string) => mine.has(who.toLowerCase());
    return repo.prs.pullRequests.filter(
      (p) => isMine(p.author) || p.requestedReviewers.some(isMine),
    ).length;
  });

  /** Files with changes, staged or not (a partly staged file counts once). */
  const changedCount = $derived(repo.status ? repo.changedFileCount : null);

  type Item = {
    id: ViewMode | 'settings';
    label: string;
    command: string;
    count?: number | null;
    /** The count in words, for screen readers: "3 changed files". */
    says?: (_count: number) => string;
  };

  const views = $derived<Item[]>([
    {
      id: 'changes',
      label: 'Changes',
      command: 'show-changes',
      count: changedCount,
      says: (n) => plural(n, 'changed file'),
    },
    { id: 'history', label: 'History', command: 'show-history' },
    {
      id: 'branches',
      label: 'Branches',
      command: 'show-branches',
      count: repo.branches.filter((b) => !b.isRemote).length,
      says: (n) => plural(n, 'branch', 'branches'),
    },
    {
      id: 'stashes',
      label: 'Stashes',
      command: 'show-stashes',
      count: repo.stashes.length,
      says: (n) => plural(n, 'stash', 'stashes'),
    },
    {
      id: 'prs',
      label: 'Pull requests',
      command: 'show-prs',
      count: prAttention,
      says: (n) => `${n} need${n === 1 ? 's' : ''} you`,
    },
    { id: 'checks', label: 'Checks', command: 'show-checks' },
  ]);

  /** Name and count, read out the same compact or not (the badge itself is
   *  hidden): "Changes, 3 changed files". */
  function spoken(item: Item): string {
    const n = item.count;
    if (n == null || !item.says || (n === 0 && item.id !== 'changes')) return item.label;
    return `${item.label}, ${item.says(n)}`;
  }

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

<nav class="views-nav" class:compact aria-label="Views" data-focus-region="views">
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
          aria-label={spoken(item)}
          title={compact ? tip(item.label, item.count, item.command) : undefined}
          onclick={() => activate(i)}
        >
          {#if compact}
            <span class="icon" aria-hidden="true">
              {@render viewIcon(item.id)}
              {#if item.count}<span class="dot-count">{item.count}</span>{/if}
            </span>
          {:else}
            <span class="icon" aria-hidden="true">{@render viewIcon(item.id)}</span>
            <span class="label">
              {item.label}
              {#if item.count != null && (item.count > 0 || item.id === 'changes')}
                <span class="count" aria-hidden="true">{item.count}</span>
              {/if}
            </span>
            <Kbd single chord={kb.chordFor(item.command)} />
          {/if}
        </button>
      </li>
    {/each}
  </ul>
  <div class="foot">
    <button
      class="collapse"
      aria-label={compact ? 'Expand sidebar' : 'Collapse sidebar'}
      aria-expanded={!compact}
      title={tip(compact ? 'Expand sidebar' : 'Collapse sidebar', null, 'toggle-sidebar')}
      onclick={onToggleCompact}
    >
      <SidebarLeftIcon active={!compact} />
    </button>
  </div>
</nav>

{#snippet viewIcon(id: string)}
  <svg
    width="16"
    height="16"
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    stroke-width="1.8"
    stroke-linecap="round"
    stroke-linejoin="round"
  >
    {#if id === 'changes'}
      <!-- A page with an edit mark -->
      <path d="M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8z" />
      <path d="M14 3v5h5M9 13h6M9 17h4" />
    {:else if id === 'history'}
      <circle cx="12" cy="12" r="8.5" />
      <path d="M12 7.5V12l3 2" />
    {:else if id === 'branches'}
      <circle cx="6.5" cy="5.5" r="2" />
      <circle cx="6.5" cy="18.5" r="2" />
      <circle cx="17.5" cy="7.5" r="2" />
      <path d="M6.5 7.5v9M17.5 9.5c0 4-11 3-11 7" />
    {:else if id === 'stashes'}
      <!-- A box: things put aside -->
      <path d="M4 8h16v11a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1zM3 4h18v4H3zM10 12h4" />
    {:else if id === 'prs'}
      <circle cx="6.5" cy="5.5" r="2" />
      <circle cx="6.5" cy="18.5" r="2" />
      <circle cx="17.5" cy="18.5" r="2" />
      <path d="M6.5 7.5v9M17.5 16.5V9a3 3 0 0 0-3-3H11M13 3.5 10.5 6 13 8.5" />
    {:else if id === 'checks'}
      <!-- A shield with a tick: checks that guard the branch -->
      <path d="M12 3 5 6v5c0 4.5 3 8.3 7 10 4-1.7 7-5.5 7-10V6z" />
      <path d="m9 12 2 2 4-4" />
    {:else}
      <!-- Settings: a gear -->
      <circle cx="12" cy="12" r="3" />
      <path
        d="M19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z"
      />
    {/if}
  </svg>
{/snippet}

<style>
  .views-nav {
    display: flex;
    flex-direction: column;
    flex-shrink: 0;
    width: var(--nav-width);
    transition: width var(--duration-panel) var(--ease-out);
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

  /* The collapse / expand button: a bare icon at the foot, like the title
     bar's details toggle — muted, brighter on hover. */
  .foot {
    display: flex;
    margin-top: var(--spacing-2);
    padding-top: var(--spacing-2);
    border-top: 1px solid var(--color-divider);
  }
  .collapse {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: var(--control-height);
    height: var(--control-height);
    margin-left: 4px;
    border-radius: var(--radius-md);
    color: var(--color-text-faint);
    transition: color var(--duration-state) var(--ease-out);
  }
  .collapse:hover {
    color: var(--color-text-primary);
  }

  /* Compact: a narrow rail of icons, each with its count as a small badge. */
  .views-nav.compact {
    width: var(--nav-width-compact, 56px);
    padding-left: 6px;
    padding-right: 6px;
  }
  .compact .item {
    justify-content: center;
    padding: 9px 0;
  }
  .compact .foot {
    justify-content: center;
  }
  .compact .collapse {
    margin-left: 0;
  }
  .icon {
    position: relative;
    display: inline-flex;
    flex-shrink: 0;
  }
  /* Full: icon · name and count · key. */
  .views-nav:not(.compact) .label {
    flex: 1;
    min-width: 0;
  }
  .dot-count {
    position: absolute;
    top: -6px;
    right: -9px;
    min-width: 15px;
    height: 15px;
    padding: 0 4px;
    border-radius: 8px;
    /* Solid: on its own the tint is see-through, and the icon beneath showed
       through the number. */
    background:
      linear-gradient(var(--color-bg-active), var(--color-bg-active)), var(--color-bg-opaque);
    box-shadow: 0 0 0 1px var(--color-border-strong);
    color: var(--color-text-primary);
    font-size: 10px;
    font-weight: var(--font-weight-semibold);
    line-height: 15px;
    text-align: center;
  }
</style>
