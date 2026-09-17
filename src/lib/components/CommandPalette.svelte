<script lang="ts">
  import { searchPalette, type PaletteItem } from '$lib/palette/search';

  let {
    open = $bindable(false),
    items,
    dynamic,
  }: {
    open: boolean;
    items: () => PaletteItem[];
    /** Optional async provider for query-dependent results (e.g. commits). */
    dynamic?: (_query: string) => Promise<PaletteItem[]>;
  } = $props();

  let query = $state('');
  let activeIndex = $state(0);
  let inputEl = $state<HTMLInputElement | null>(null);
  let dynamicItems = $state<PaletteItem[]>([]);

  const staticResults = $derived(open ? searchPalette(items(), query) : []);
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
    let cancelled = false;
    dynamic(q).then((r) => {
      if (!cancelled) dynamicItems = r;
    });
    return () => {
      cancelled = true;
    };
  });

  // Keep the active index within bounds as results change.
  $effect(() => {
    if (activeIndex >= results.length) activeIndex = Math.max(0, results.length - 1);
  });

  async function runItem(item: PaletteItem | undefined) {
    if (!item) return;
    open = false;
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

{#if open}
  <div
    class="overlay"
    role="button"
    tabindex="-1"
    aria-label="Close command palette"
    onclick={() => (open = false)}
    onkeydown={(e) => e.key === 'Enter' && (open = false)}
  >
    <div
      class="palette"
      role="dialog"
      tabindex="-1"
      aria-label="Command palette"
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => e.stopPropagation()}
    >
      <input
        bind:this={inputEl}
        bind:value={query}
        class="palette-input"
        placeholder="Type a command, branch or repo…"
        onkeydown={onKeydown}
      />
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
              {#if item.shortcut}<span class="result-shortcut">{item.shortcut}</span>{/if}
              <span class="result-group">{item.group}</span>
            </button>
          </li>
        {:else}
          <li class="no-results">No matches</li>
        {/each}
      </ul>
    </div>
  </div>
{/if}

<style>
  .overlay {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.35);
    display: flex;
    justify-content: center;
    align-items: flex-start;
    padding-top: 12vh;
    z-index: 1000;
  }

  .palette {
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

  .palette-input {
    padding: var(--spacing-3) var(--spacing-4);
    border: none;
    border-bottom: 1px solid var(--color-border);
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
    margin-left: auto;
    flex-shrink: 0;
    font-family: var(--font-family-mono);
    font-size: var(--font-size-xs);
    color: var(--color-text-secondary);
    padding: 0 4px;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-sm);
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
