<!--
  ScrollRows — caps a card's list at `maxRows` rows and scrolls the rest.
  While there's more below, the bottom edge fades and a "↓ N more files"
  pill shows (click it to scroll on); the top edge fades once scrolled.
  Keyboard focus moving onto a hidden row scrolls it into view as usual.
  It reports where it's scrolled to (`onview`), so a long list can render
  only the rows near the visible area, and can scroll a row into view
  before it's rendered (`scrollToRow`).
-->
<script lang="ts">
  import type { Snippet } from 'svelte';
  import { plural } from '$lib/util/wording';

  interface Props {
    /** Rows shown before the list scrolls. */
    maxRows?: number;
    /** What a row is, for the "N more" pill ("file", "commit"). */
    noun: string;
    /** Where it's scrolled to: top (px), visible height (px), one row (px). */
    onview?: (_top: number, _height: number, _row: number) => void;
    children: Snippet;
  }

  let { maxRows = 10, noun, onview, children }: Props = $props();

  /** Bring row `i` (counting from the top, `row` px each) into view. */
  export function scrollToRow(i: number, row = rowHeight()): void {
    if (!el) return;
    const top = i * row;
    if (top < el.scrollTop) el.scrollTop = top;
    else if (top + row > el.scrollTop + el.clientHeight) el.scrollTop = top + row - el.clientHeight;
    measure();
  }

  let el = $state<HTMLDivElement>();
  let scrolledDown = $state(false);
  let rowsBelow = $state(0);

  /** One row's height (rows are a fixed min-height, plus their divider). */
  function rowHeight(): number {
    const row = el?.querySelector<HTMLElement>('[data-nav-index]');
    return row?.offsetHeight || 34;
  }

  /** Scroll events come faster than frames: measure once per frame. */
  let frame = 0;
  function onScroll() {
    if (frame) return;
    frame = requestAnimationFrame(() => {
      frame = 0;
      measure();
    });
  }

  function measure() {
    if (!el) return;
    const below = el.scrollHeight - el.scrollTop - el.clientHeight;
    scrolledDown = el.scrollTop > 1;
    const row = rowHeight();
    rowsBelow = below > 1 ? Math.max(1, Math.round(below / row)) : 0;
    onview?.(el.scrollTop, el.clientHeight, row);
  }

  // Re-measure when the list or the card's width changes (rows added or
  // removed, an inline preview unfolding, text wrapping).
  $effect(() => {
    const node = el;
    if (!node) return;
    measure();
    if (typeof ResizeObserver === 'undefined') return;
    const ro = new ResizeObserver(measure);
    ro.observe(node);
    if (node.firstElementChild) ro.observe(node.firstElementChild);
    return () => ro.disconnect();
  });

  /** The pill: scroll on by most of a page. */
  function scrollOn() {
    el?.scrollBy({ top: el.clientHeight * 0.8, behavior: 'smooth' });
  }
</script>

<div class="wrap" class:fade-top={scrolledDown} class:fade-bottom={rowsBelow > 0}>
  <div class="scroller" bind:this={el} onscroll={onScroll} style="--max-rows: {maxRows}">
    {@render children()}
  </div>
  {#if rowsBelow > 0}
    <button class="more" tabindex="-1" onclick={scrollOn}>
      <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true">
        <path
          d="M5 1.5v6M2.5 5.5L5 8l2.5-2.5"
          stroke="currentColor"
          stroke-width="1.4"
          fill="none"
        />
      </svg>
      {plural(rowsBelow, `more ${noun}`)}
    </button>
  {/if}
</div>

<style>
  .wrap {
    position: relative;
  }
  /* At the foot of a card, clip to its rounded corners so a selected last
     row's tint and accent bar don't poke past them. */
  .wrap:last-child {
    overflow: hidden;
    border-radius: 0 0 calc(var(--radius-xl) - 1px) calc(var(--radius-xl) - 1px);
  }
  /* …and the last row rounds with it, so its selection tint and accent bar
     (an inset shadow, which follows the radius) curve with the corner. */
  .wrap:last-child :global(ul > li:last-child) {
    border-radius: 0 0 calc(var(--radius-xl) - 1px) calc(var(--radius-xl) - 1px);
  }

  /* Ten rows of `--row-height` plus their 1px dividers. */
  .scroller {
    max-height: calc(var(--max-rows) * (var(--row-height) + 1px));
    overflow-y: auto;
    overscroll-behavior: contain;
  }

  /* Edge fades: there's more this way. */
  .wrap::before,
  .wrap::after {
    content: '';
    position: absolute;
    left: 0;
    right: 0;
    height: 28px;
    pointer-events: none;
    opacity: 0;
    transition: opacity var(--duration-state) var(--ease-out);
  }
  .wrap::before {
    top: 0;
    background: linear-gradient(var(--color-bg-card), transparent);
  }
  .wrap::after {
    bottom: 0;
    background: linear-gradient(transparent, var(--color-bg-card));
    /* At the foot of a card, follow its rounded corners. */
    border-radius: 0 0 var(--radius-xl) var(--radius-xl);
  }
  .wrap.fade-top::before,
  .wrap.fade-bottom::after {
    opacity: 1;
  }

  .more {
    position: absolute;
    left: 50%;
    bottom: 6px;
    z-index: 1;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 2px 10px;
    transform: translateX(-50%);
    border: 1px solid var(--color-border-strong);
    border-radius: 999px;
    /* Solid underneath (control colours can be translucent), so the rows
       scrolling behind never show through the label. */
    background:
      linear-gradient(var(--color-bg-control), var(--color-bg-control)), var(--color-bg-opaque);
    color: var(--color-text-muted);
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-medium);
    box-shadow: var(--shadow-sm);
    animation: reveal var(--duration-reveal) var(--ease-out) both;
  }
  .more:hover {
    background:
      linear-gradient(var(--color-bg-hover), var(--color-bg-hover)), var(--color-bg-opaque);
    color: var(--color-text-primary);
  }
  @keyframes reveal {
    from {
      opacity: 0;
      transform: translate(-50%, 4px);
    }
    to {
      opacity: 1;
      transform: translate(-50%, 0);
    }
  }
</style>
