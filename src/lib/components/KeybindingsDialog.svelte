<script lang="ts">
  import { useKeybindings } from '$lib/stores/keybindings.svelte';
  import Modal from '$lib/components/Modal.svelte';
  import KeybindingsPanel from '$lib/components/settings/KeybindingsPanel.svelte';
  import CloseIcon from '$lib/components/icons/CloseIcon.svelte';

  let { open = $bindable(false) }: { open: boolean } = $props();

  const kb = useKeybindings();

  // The command currently capturing a new chord, if any (bound from the panel).
  let capturingId = $state<string | null>(null);

  $effect(() => {
    if (open && !kb.loaded) kb.load();
    if (!open) capturingId = null;
  });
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

      <div class="body">
        <KeybindingsPanel bind:capturingId />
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
  .body {
    overflow-y: auto;
    padding: var(--spacing-2) var(--spacing-4) var(--spacing-4);
  }
</style>
