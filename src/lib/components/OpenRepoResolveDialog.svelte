<script lang="ts">
  import Modal from '$lib/components/Modal.svelte';
  import Spinner from '$lib/components/ui/Spinner.svelte';
  import CloseIcon from '$lib/components/icons/CloseIcon.svelte';

  let {
    open = $bindable(false),
    folder = '',
    parentRepo = null,
    busy = false,
    onInit,
    onUseParent,
    onCancel,
  }: {
    open: boolean;
    folder: string;
    parentRepo: string | null;
    busy: boolean;
    onInit: () => void;
    onUseParent: () => void;
    onCancel: () => void;
  } = $props();

  const folderName = $derived(folder.replace(/\/+$/, '').split('/').pop() || folder);

  function cancel() {
    if (busy) return;
    onCancel();
  }
</script>

{#if open}
  <Modal label="Not a Git repository" onbackdropclick={cancel}>
    <div
      class="dialog"
      role="dialog"
      tabindex="-1"
      aria-label="Not a Git repository"
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => {
        e.stopPropagation();
        if (e.key === 'Escape') cancel();
      }}
    >
      <header class="dialog-header">
        <h2>Not a Git repository</h2>
        <button class="close" aria-label="Close" onclick={cancel} disabled={busy}>
          <CloseIcon width={16} height={16} />
        </button>
      </header>

      <div class="body">
        <p class="hint">
          <span class="mono" title={folder}>{folderName}</span> isn’t a Git repository. What would you
          like to do?
        </p>

        <button class="choice primary-choice" data-modal-confirm onclick={onInit} disabled={busy}>
          <span class="choice-title">Initialize a repository here</span>
          <span class="choice-sub"
            >Run <span class="mono">git init</span> to turn this folder into a repository.</span
          >
        </button>

        <button class="choice" onclick={onUseParent} disabled={busy || !parentRepo}>
          <span class="choice-title">Open the parent repository</span>
          <span class="choice-sub">
            {#if parentRepo}
              Found a repository at <span class="mono" title={parentRepo}>{parentRepo}</span>.
            {:else}
              No Git repository found in any parent folder.
            {/if}
          </span>
        </button>
      </div>

      <footer class="dialog-footer">
        {#if busy}<Spinner size={12} />{/if}
        <button class="ghost" onclick={cancel} disabled={busy}>Cancel</button>
      </footer>
    </div>
  </Modal>
{/if}

<style>
  .dialog {
    width: min(520px, 92vw);
    display: flex;
    flex-direction: column;
    background: var(--color-bg-overlay);
    -webkit-backdrop-filter: blur(24px);
    backdrop-filter: blur(24px);
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-overlay);
  }

  .dialog-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: var(--spacing-3) var(--spacing-4);
    border-bottom: 1px solid var(--color-border);
  }
  .dialog-header h2 {
    font-size: var(--font-size-md);
    font-weight: var(--font-weight-semibold);
  }
  .close {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 26px;
    height: 26px;
    border-radius: var(--radius-sm);
    color: var(--color-text-muted);
  }
  .close:hover:not(:disabled) {
    background: var(--color-bg-hover);
    color: var(--color-text-primary);
  }

  .body {
    display: flex;
    flex-direction: column;
    gap: var(--spacing-3);
    padding: var(--spacing-4);
  }

  .hint {
    font-size: var(--font-size-sm);
    color: var(--color-text-muted);
    line-height: 1.5;
  }

  .choice {
    display: flex;
    flex-direction: column;
    gap: var(--spacing-1);
    text-align: left;
    padding: var(--spacing-3);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-md);
    background: var(--color-bg-secondary);
  }
  .choice:hover:not(:disabled) {
    background: var(--color-bg-hover);
    border-color: var(--color-accent);
  }
  .primary-choice {
    border-color: var(--color-accent);
  }
  .choice-title {
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
    color: var(--color-text-primary);
  }
  .choice-sub {
    font-size: var(--font-size-xs);
    color: var(--color-text-muted);
    line-height: 1.4;
  }

  .mono {
    font-family: var(--font-mono);
  }

  .dialog-footer {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: var(--spacing-2);
    padding: var(--spacing-3) var(--spacing-4);
    border-top: 1px solid var(--color-border);
  }
  .ghost {
    padding: var(--spacing-2) var(--spacing-4);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-md);
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
  }
  .ghost:hover:not(:disabled) {
    background: var(--color-bg-hover);
    color: var(--color-text-primary);
  }
  .choice:disabled,
  .ghost:disabled,
  .close:disabled {
    opacity: 0.55;
    cursor: not-allowed;
  }
</style>
