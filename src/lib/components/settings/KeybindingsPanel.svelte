<!--
  KeybindingsPanel — the remappable keyboard-shortcut list. Rendered both
  standalone (KeybindingsDialog) and as the "Keyboard" section of the settings
  page. `capturingId` is bindable so a host can suppress its own Escape handling
  while a chord is being recorded.
-->
<script lang="ts">
  import { useKeybindings } from '$lib/stores/keybindings.svelte';
  import Kbd from '$lib/components/ui/Kbd.svelte';
  import { chordFromEvent, displayChord } from '$lib/keybindings/keymap';
  import RotateCcwIcon from '$lib/components/icons/RotateCcwIcon.svelte';

  let { capturingId = $bindable<string | null>(null) }: { capturingId?: string | null } = $props();

  const kb = useKeybindings();

  let conflictMsg = $state<string | null>(null);

  const categories = $derived([...new Set(kb.commands.map((c) => c.category))]);

  function labelFor(id: string): string {
    return kb.commands.find((c) => c.id === id)?.label ?? id;
  }

  function startCapture(id: string) {
    capturingId = id;
    conflictMsg = null;
  }

  async function onCaptureKey(e: KeyboardEvent) {
    if (!capturingId) return;
    e.preventDefault();
    e.stopPropagation();
    if (e.key === 'Escape') {
      capturingId = null;
      return;
    }
    const chord = chordFromEvent(e);
    if (!chord) return; // bare modifier — keep waiting
    const conflict = kb.conflictFor(chord, capturingId);
    if (conflict) {
      conflictMsg = `${displayChord(chord)} is already bound to “${labelFor(conflict)}”`;
      return;
    }
    await kb.rebind(capturingId, chord);
    capturingId = null;
    conflictMsg = null;
  }
</script>

{#if conflictMsg}<div class="conflict" role="alert">{conflictMsg}</div>{/if}

<div class="kb-list" data-show-keys>
  {#each categories as category (category)}
    <div class="category">{category}</div>
    {#each kb.commands.filter((c) => c.category === category) as cmd (cmd.id)}
      <div class="row">
        <span class="cmd-label">{cmd.label}</span>
        {#if capturingId === cmd.id}
          <!-- svelte-ignore a11y_autofocus -->
          <button class="chord capturing" autofocus onkeydown={onCaptureKey}>
            Press keys… (Esc to cancel)
          </button>
        {:else}
          <span class="chord-group">
            <button class="chord" onclick={() => startCapture(cmd.id)}>
              {#if kb.chordFor(cmd.id)}
                <Kbd chord={kb.chordFor(cmd.id)} size="md" />
              {:else}
                <span class="unbound">Unbound</span>
              {/if}
            </button>
            <button
              class="reset"
              title="Reset to default"
              aria-label={`Reset ${cmd.label}`}
              onclick={() => kb.reset(cmd.id)}
            >
              <RotateCcwIcon width={13} height={13} />
            </button>
          </span>
        {/if}
      </div>
    {/each}
  {/each}
</div>

<style>
  .conflict {
    padding: var(--spacing-2) var(--spacing-3);
    margin-bottom: var(--spacing-2);
    background: var(--color-danger-subtle);
    color: var(--color-danger);
    border-radius: var(--radius-sm);
    font-size: var(--font-size-sm);
  }
  .category {
    margin-top: var(--spacing-3);
    margin-bottom: var(--spacing-1);
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--color-text-muted);
  }
  .category:first-child {
    margin-top: 0;
  }
  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: var(--spacing-1) 0;
  }
  .cmd-label {
    font-size: var(--font-size-sm);
  }
  .chord-group {
    display: flex;
    align-items: center;
    gap: var(--spacing-1);
  }
  .chord {
    display: inline-flex;
    align-items: center;
    justify-content: flex-end;
    min-width: 96px;
    min-height: 30px;
    padding: 3px var(--spacing-2);
    border: 1px solid transparent;
    border-radius: var(--radius-md);
    font-size: var(--font-size-sm);
  }
  .chord:hover {
    background: var(--color-bg-hover);
  }
  .unbound {
    color: var(--color-text-disabled);
  }
  .chord:hover {
    border-color: var(--color-border);
  }
  .chord.capturing {
    border-color: var(--color-accent);
    background: var(--color-accent-subtle);
    color: var(--color-accent);
    font-family: var(--font-family-ui);
  }
  .reset {
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 2px;
    border-radius: var(--radius-sm);
    color: var(--color-text-muted);
  }
  .reset:hover {
    color: var(--color-text-primary);
    background: var(--color-bg-hover);
  }
</style>
