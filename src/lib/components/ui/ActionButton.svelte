<!--
  ActionButton — the redesign's button: control background, a strong border,
  and the action's keycap at the end (SPEC §1: every action shows its key).
  Presses scale to 0.97 (SPEC §10).
-->
<script lang="ts">
  import type { Snippet } from 'svelte';
  import Kbd from './Kbd.svelte';

  interface Props {
    /** Raw chord for the keycap (`Mod+Shift+s`, `Space`), or none. */
    chord?: string | null;
    size?: 'sm' | 'md';
    variant?: 'default' | 'primary' | 'ghost';
    disabled?: boolean;
    title?: string;
    'aria-label'?: string;
    onclick?: (_e: MouseEvent) => void;
    children: Snippet;
  }

  let {
    chord = null,
    size = 'sm',
    variant = 'default',
    disabled = false,
    title,
    'aria-label': ariaLabel,
    onclick,
    children,
  }: Props = $props();
</script>

<button
  class="action-btn {size} {variant}"
  class:has-key={!!chord}
  {disabled}
  {title}
  aria-label={ariaLabel}
  onclick={(e) => {
    // Header buttons sit inside clickable section headers.
    e.stopPropagation();
    onclick?.(e);
  }}
>
  {@render children()}
  {#if chord}<Kbd single {chord} />{/if}
</button>

<style>
  .action-btn {
    display: inline-flex;
    align-items: center;
    gap: var(--spacing-2);
    flex-shrink: 0;
    padding: 0 var(--spacing-2);
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-md);
    background: var(--color-bg-control);
    color: var(--color-text-primary);
    font-weight: var(--font-weight-medium);
    white-space: nowrap;
    transition:
      background-color var(--duration-state) var(--ease-out),
      border-color var(--duration-state) var(--ease-out),
      opacity var(--duration-state) var(--ease-out),
      transform var(--duration-state) var(--ease-out);
  }
  .sm {
    height: var(--control-height-sm);
    font-size: var(--font-size-sm);
  }
  .md {
    height: var(--control-height);
    font-size: var(--font-size-md);
  }
  .action-btn:hover:not(:disabled) {
    background: var(--color-bg-hover);
  }
  .action-btn:active:not(:disabled) {
    transform: scale(0.97);
  }
  .action-btn:disabled {
    opacity: 0.45;
    cursor: default;
  }
  .ghost {
    background: transparent;
    border-color: transparent;
  }
  .primary {
    background: var(--color-accent);
    border-color: var(--color-accent);
    color: var(--color-text-on-accent);
    font-weight: var(--font-weight-semibold);
  }
  .primary:hover:not(:disabled) {
    background: var(--color-accent-hover);
    border-color: var(--color-accent-hover);
  }
  .primary :global(kbd) {
    background: var(--color-accent-press);
    border-color: var(--color-accent-press);
    color: var(--color-text-on-accent);
  }
</style>
