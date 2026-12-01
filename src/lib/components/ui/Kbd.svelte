<script lang="ts">
  import { chordKeys, displayChord } from '$lib/keybindings/keymap';

  /**
   * A keyboard shortcut shown as separate keycaps (⌘ ⇧ P), evenly spaced —
   * the one place shortcuts are drawn, so they look the same everywhere.
   */
  interface Props {
    /** Raw chord, e.g. `Mod+Shift+p`. */
    chord: string | null;
    size?: 'sm' | 'md';
  }

  let { chord, size = 'sm' }: Props = $props();

  const keys = $derived(chordKeys(chord));
</script>

{#if keys.length}
  <span class="kbd kbd--{size}" aria-label={displayChord(chord)}>
    {#each keys as key, i (i)}
      <kbd aria-hidden="true">{key}</kbd>
    {/each}
  </span>
{/if}

<style>
  .kbd {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    flex-shrink: 0;
  }

  kbd {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 18px;
    height: 18px;
    padding: 0 4px;
    border: 1px solid var(--color-border);
    border-bottom-width: 2px;
    border-radius: var(--radius-sm);
    background: var(--color-bg-primary);
    color: var(--color-text-secondary);
    font-family: var(--font-family-ui);
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-medium);
    line-height: 1;
  }

  .kbd--md kbd {
    min-width: 22px;
    height: 22px;
    font-size: var(--font-size-sm);
  }
</style>
