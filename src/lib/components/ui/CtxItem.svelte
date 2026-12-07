<script lang="ts">
  import type { Snippet } from 'svelte';
  import Kbd from './Kbd.svelte';

  interface Props {
    onclick?: (_e: MouseEvent) => void;
    disabled?: boolean;
    danger?: boolean;
    /** A keyboard shortcut for the same action, shown as keycaps on the right. */
    shortcut?: string | null;
    children: Snippet;
  }

  let { onclick, disabled = false, danger = false, shortcut = null, children }: Props = $props();
</script>

<button
  class="ctx-item"
  class:ctx-item--danger={danger}
  role="menuitem"
  {disabled}
  {onclick}
  onmouseenter={(e) => {
    if (!disabled) e.currentTarget.focus({ preventScroll: true });
  }}
  onmouseleave={(e) => {
    // Leaving the item clears its highlight; the menu keeps the keyboard.
    const el = e.currentTarget;
    if (document.activeElement === el) el.closest<HTMLElement>('[role="menu"]')?.focus();
  }}
>
  <span class="ctx-label">{@render children()}</span>
  {#if shortcut}<span class="ctx-shortcut"><Kbd chord={shortcut} /></span>{/if}
</button>

<style>
  .ctx-item {
    display: flex;
    align-items: center;
    gap: var(--spacing-4);
    width: 100%;
    padding: var(--spacing-1) var(--spacing-3);
    font-size: var(--font-size-sm);
    font-family: var(--font-family-ui);
    color: var(--color-text-primary);
    text-align: left;
    cursor: pointer;
    transition: background var(--transition-fast);
    background: transparent;
    border: none;
  }

  .ctx-label {
    flex: 1;
  }
  .ctx-shortcut {
    display: inline-flex;
    opacity: 0.8;
  }

  .ctx-item:focus,
  .ctx-item:hover:not(:disabled) {
    background: var(--color-bg-active);
  }

  .ctx-item:disabled {
    opacity: 0.5;
    cursor: default;
  }

  .ctx-item--danger {
    color: var(--color-danger);
  }

  .ctx-item--danger:hover:not(:disabled) {
    background: var(--color-danger-subtle);
  }
</style>
