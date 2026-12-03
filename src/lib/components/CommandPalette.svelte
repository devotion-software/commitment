<script lang="ts">
  import Kbd from '$lib/components/ui/Kbd.svelte';
  import { paletteIndex, searchPalette, type PaletteItem } from '$lib/palette/search';
  import Modal from '$lib/components/Modal.svelte';
  import SearchIcon from '$lib/components/icons/SearchIcon.svelte';

  let {
    open = $bindable(false),
    items,
    dynamic,
    onrun,
  }: {
    open: boolean;
    items: () => PaletteItem[];
    /** Optional async provider for query-dependent results (e.g. commits). */
    dynamic?: (_query: string) => Promise<PaletteItem[]>;
    /** Called just before a command runs (e.g. to close the Settings page,
     *  so the command acts on the app behind it). */
    onrun?: () => void;
  } = $props();

  let query = $state('');
  let activeIndex = $state(0);
  let inputEl = $state<HTMLInputElement | null>(null);
  let dynamicItems = $state<PaletteItem[]>([]);

  // Items and their search index are built once per opening, not per key.
  const allItems = $derived(open ? items() : []);
  const index = $derived(paletteIndex(allItems));
  const staticResults = $derived(open ? searchPalette(allItems, query, 50, index) : []);
  const results = $derived([...staticResults, ...dynamicItems]);

  // Reset + focus when opened.
  $effect(() => {
    if (open) {
      query = '';
      activeIndex = 0;
      dynamicItems = [];
      queueMicrotask(() => inputEl?.focus());
    }
  });

  // Fetch query-dependent (async) results, e.g. commit search. Guarded against
  // races: only the latest query's results are applied.
  $effect(() => {
    const q = query.trim();
    if (!open || !dynamic || q.length < 2) {
      dynamicItems = [];
      return;
    }
    // Wait for a pause in typing: commit and file search hit the backend.
    let cancelled = false;
    const timer = setTimeout(() => {
      dynamic(q).then((r) => {
        if (!cancelled) dynamicItems = r;
      });
    }, 150);
    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  });

  // Keep the active index within bounds as results change.
  $effect(() => {
    if (activeIndex >= results.length) activeIndex = Math.max(0, results.length - 1);
  });

  async function runItem(item: PaletteItem | undefined) {
    if (!item) return;
    open = false;
    onrun?.();
    await item.run();
  }

  function onKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      open = false;
    } else if (e.key === 'ArrowDown') {
      e.preventDefault();
      activeIndex = Math.min(activeIndex + 1, results.length - 1);
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      activeIndex = Math.max(activeIndex - 1, 0);
    } else if (e.key === 'Enter') {
      e.preventDefault();
      runItem(results[activeIndex]);
    }
  }
</script>

<!-- Esc closes just the palette, not the page under it (Settings checks
     defaultPrevented): heard first, in the capture phase. -->
<svelte:window
  onkeydowncapture={(e) => {
    if (open && e.key === 'Escape') {
      e.preventDefault();
      open = false;
    }
  }}
/>

{#if open}
  <!-- Above everything, the Settings page included (z-index 800). -->
  <Modal label="Command palette" zindex={900} onbackdropclick={() => (open = false)}>
    <div
      class="palette"
      data-show-keys
      role="dialog"
      tabindex="-1"
      aria-label="Command palette"
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => e.stopPropagation()}
    >
      <div class="palette-search">
        <SearchIcon class="palette-search-icon" width={16} height={16} />
        <input
          bind:this={inputEl}
          bind:value={query}
          class="palette-input"
          placeholder="Type a command, branch or repo…"
          onkeydown={onKeydown}
        />
      </div>
      <ul class="results" role="listbox">
        {#each results as item, i (item.id)}
          <li>
            <button
              class="result"
              class:active={i === activeIndex}
              role="option"
              aria-selected={i === activeIndex}
              onmouseenter={() => (activeIndex = i)}
              onclick={() => runItem(item)}
            >
              <span class="result-title">{item.title}</span>
              {#if item.subtitle}<span class="result-subtitle">{item.subtitle}</span>{/if}
              {#if item.shortcut}<span class="result-shortcut"><Kbd chord={item.shortcut} /></span
                >{/if}
              <span class="result-group">{item.group}</span>
            </button>
          </li>
        {:else}
          <li class="no-results">No matches</li>
        {/each}
      </ul>
    </div>
  </Modal>
{/if}

<style>
  .palette {
    align-self: flex-start;
    margin-top: 12vh;
    width: min(640px, 90vw);
    max-height: 60vh;
    display: flex;
    flex-direction: column;
    background: var(--color-bg-overlay);
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-overlay);
    overflow: hidden;
  }

  .palette-search {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    padding: 0 var(--spacing-4);
    border-bottom: 1px solid var(--color-border);
  }
  .palette-search :global(.palette-search-icon) {
    flex-shrink: 0;
    color: var(--color-text-muted);
  }
  .palette-input {
    flex: 1;
    padding: var(--spacing-3) 0;
    border: none;
    background: transparent;
    font-size: var(--font-size-lg);
    -webkit-user-select: text;
    user-select: text;
  }
  .palette-input:focus {
    outline: none;
  }

  .results {
    list-style: none;
    overflow-y: auto;
  }

  .result {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    width: 100%;
    padding: var(--spacing-2) var(--spacing-4);
    text-align: left;
  }
  .result.active {
    background: var(--color-accent-subtle);
  }

  .result-title {
    flex-shrink: 0;
    font-size: var(--font-size-md);
  }
  .result-subtitle {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--color-text-muted);
    font-size: var(--font-size-sm);
    font-family: var(--font-family-mono);
  }
  .result-shortcut {
    display: inline-flex;
    margin-left: auto;
    flex-shrink: 0;
  }
  .result-shortcut + .result-group {
    margin-left: var(--spacing-2);
  }
  .result-group {
    margin-left: auto;
    flex-shrink: 0;
    color: var(--color-text-disabled);
    font-size: var(--font-size-xs);
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }

  .no-results {
    padding: var(--spacing-4);
    color: var(--color-text-muted);
    text-align: center;
  }
</style>
