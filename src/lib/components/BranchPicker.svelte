<!--
  BranchPicker — a small popover to find a branch and pick it (History's Go to
  branch and Copy to branch…). Type to filter; ↑/↓ move, Enter picks the one
  highlighted, Esc closes (back to where you were), and clicking away closes.
-->
<script lang="ts">
  import type { BranchInfo } from '$lib/types';
  import { fuzzyFilter } from '$lib/util/fuzzy';
  import { pop } from '$lib/util/motion';

  interface Props {
    /** The popover's name ("Go to branch"). */
    label: string;
    /** The branches to offer, in order. */
    branches: BranchInfo[];
    onpick: (_b: BranchInfo) => void;
    /** Closed without picking; `refocus` when by Esc (go back to the list). */
    onclose: (_refocus: boolean) => void;
    /** Open downwards (under a toolbar) rather than upwards. */
    down?: boolean;
    empty?: string;
  }
  let {
    label,
    branches,
    onpick,
    onclose,
    down = false,
    empty = 'No branch matches.',
  }: Props = $props();

  let filter = $state('');
  let index = $state(0);
  let el = $state<HTMLElement>();
  const shown = $derived(fuzzyFilter(branches, filter, (b) => b.shorthand));

  function move(by: number) {
    const n = shown.length;
    if (!n) return;
    index = (index + by + n) % n;
    el?.querySelector(`[data-pick="${index}"]`)?.scrollIntoView?.({ block: 'nearest' });
  }

  function onKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      onclose(true);
    } else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      move(e.key === 'ArrowDown' ? 1 : -1);
    } else if (e.key === 'Enter') {
      e.preventDefault();
      const b = shown[Math.min(index, shown.length - 1)];
      if (b) onpick(b);
    }
  }
</script>

<div class="picker" class:down role="dialog" aria-label={label} bind:this={el} out:pop>
  <!-- svelte-ignore a11y_autofocus -->
  <input
    class="picker-filter"
    placeholder="Branch"
    aria-label="Find a branch"
    autofocus
    bind:value={filter}
    oninput={() => (index = 0)}
    onkeydown={onKeydown}
    onblur={(e) => {
      if (!el?.contains(e.relatedTarget as Node | null)) onclose(false);
    }}
  />
  <div class="picker-list" role="listbox" aria-label="Branches">
    {#each shown as b, i (b.name)}
      <button
        class="picker-row"
        class:active={i === index}
        role="option"
        aria-selected={i === index}
        tabindex="-1"
        data-pick={i}
        onclick={() => onpick(b)}
      >
        <span class="branch-name">{b.shorthand}</span>
        {#if b.isHead}<span class="current">current</span>{/if}
      </button>
    {:else}
      <p class="picker-empty">{empty}</p>
    {/each}
  </div>
</div>

<style>
  .picker {
    position: absolute;
    left: 0;
    bottom: calc(100% + 6px);
    z-index: 20;
    display: flex;
    flex-direction: column;
    gap: 4px;
    width: 280px;
    max-height: 320px;
    padding: 6px;
    border: 1px solid var(--color-border-kbd);
    border-radius: var(--radius-lg);
    background:
      linear-gradient(var(--color-bg-control), var(--color-bg-control)), var(--color-bg-opaque);
    box-shadow: var(--shadow-overlay);
    animation: pop var(--duration-menu) var(--ease-out) both;
    transform-origin: bottom left;
  }
  .picker.down {
    top: calc(100% + 6px);
    bottom: auto;
    transform-origin: top left;
  }
  .picker-filter {
    height: var(--control-height);
    padding: 0 var(--spacing-2);
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-md);
    background: var(--color-bg-input);
    color: var(--color-text-primary);
  }
  .picker-list {
    overflow-y: auto;
  }
  .picker-row {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    width: 100%;
    padding: 6px var(--spacing-2);
    border-radius: var(--radius-md);
    text-align: left;
    font-size: var(--font-size-md);
  }
  .picker-row.active,
  .picker-row:hover,
  .picker-row:focus-visible {
    background: var(--color-bg-hover);
    outline: none;
  }
  .picker-empty {
    margin: 0;
    padding: 6px var(--spacing-2);
    color: var(--color-text-faint);
    font-size: var(--font-size-sm);
  }
  .branch-name {
    flex: 1;
    min-width: 0;
    font-family: var(--font-family-mono);
    font-size: var(--font-size-sm);
    white-space: normal;
    overflow-wrap: anywhere;
  }
  .current {
    flex-shrink: 0;
    font-size: var(--font-size-xs);
    color: var(--color-text-faint);
  }
  @keyframes pop {
    from {
      opacity: 0;
      transform: scale(0.96);
    }
    to {
      opacity: 1;
      transform: none;
    }
  }
</style>
