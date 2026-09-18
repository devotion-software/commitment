<script lang="ts">
  import { useKeybindings } from '$lib/stores/keybindings.svelte';
  import { chordFromEvent, displayChord } from '$lib/keybindings/keymap';
  import Modal from '$lib/components/Modal.svelte';
  import CloseIcon from '$lib/components/icons/CloseIcon.svelte';
  import RotateCcwIcon from '$lib/components/icons/RotateCcwIcon.svelte';

  let { open = $bindable(false) }: { open: boolean } = $props();

  const kb = useKeybindings();

  // The command currently capturing a new chord, if any.
  let capturingId = $state<string | null>(null);
  let conflictMsg = $state<string | null>(null);

  $effect(() => {
    if (open && !kb.loaded) kb.load();
    if (!open) {
      capturingId = null;
      conflictMsg = null;
    }
  });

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

<svelte:window onkeydown={(e) => open && e.key === 'Escape' && !capturingId && (open = false)} />

{#if open}
  <Modal label="Keyboard shortcuts" onbackdropclick={() => (open = false)}>
    <div
      class="dialog"
      role="dialog"
      tabindex="-1"
      aria-label="Keyboard shortcuts"
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => e.stopPropagation()}
    >
      <header class="dialog-header">
        <h2>Keyboard Shortcuts</h2>
        <div class="head-actions">
          <button class="ghost" onclick={() => kb.resetAll()}>Reset all</button>
          <button class="close" aria-label="Close" onclick={() => (open = false)}>
            <CloseIcon width={16} height={16} />
          </button>
        </div>
      </header>

      {#if conflictMsg}<div class="conflict" role="alert">{conflictMsg}</div>{/if}

      <div class="body">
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
                    {displayChord(kb.chordFor(cmd.id)) || 'Unbound'}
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
    </div>
  </Modal>
{/if}

<style>
  .dialog {
    width: min(560px, 94vw);
    max-height: 82vh;
    display: flex;
    flex-direction: column;
    background: var(--color-bg-overlay);
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-overlay);
    overflow: hidden;
  }
  .dialog-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: var(--spacing-3) var(--spacing-4);
    border-bottom: 1px solid var(--color-border);
  }
  .dialog-header h2 {
    font-size: var(--font-size-lg);
  }
  .head-actions {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
  }
  .ghost {
    padding: 2px var(--spacing-3);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-sm);
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
  }
  .ghost:hover {
    background: var(--color-bg-hover);
  }
  .close {
    display: flex;
    align-items: center;
    justify-content: center;
    padding: var(--spacing-1);
    border-radius: var(--radius-sm);
    color: var(--color-text-muted);
  }
  .close:hover {
    background: var(--color-bg-hover);
    color: var(--color-text-primary);
  }
  .conflict {
    padding: var(--spacing-2) var(--spacing-4);
    background: var(--color-danger-subtle);
    color: var(--color-danger);
    font-size: var(--font-size-sm);
  }
  .body {
    overflow-y: auto;
    padding: var(--spacing-2) var(--spacing-4) var(--spacing-4);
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
    min-width: 72px;
    padding: 2px var(--spacing-3);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-sm);
    background: var(--color-bg-tertiary);
    font-family: var(--font-family-mono);
    font-size: var(--font-size-sm);
  }
  .chord:hover {
    border-color: var(--color-accent);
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
