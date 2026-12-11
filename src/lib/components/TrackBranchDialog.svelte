<script lang="ts">
  /*
    Track… — choose the remote branch a local branch pulls from and pushes
    to (its upstream), or stop tracking one (Branches' row menu).
  */
  import Modal from '$lib/components/Modal.svelte';
  import Select from '$lib/components/ui/Select.svelte';
  import Spinner from '$lib/components/ui/Spinner.svelte';
  import CloseIcon from '$lib/components/icons/CloseIcon.svelte';
  import type { RepoStore } from '$lib/stores/repo.svelte';
  import { describeError } from '$lib/errors';

  let {
    repo,
    branch = $bindable(null),
  }: { repo: RepoStore; branch: { name: string; upstream: string | null } | null } = $props();

  /** '' stands for "none". */
  let choice = $state('');
  let saving = $state(false);
  let error = $state<string | null>(null);

  $effect(() => {
    choice = branch?.upstream ?? '';
    error = null;
  });

  const options = $derived([
    { value: '', label: 'Don’t track a remote branch' },
    ...repo.branches
      .filter((b) => b.isRemote && !b.shorthand.endsWith('/HEAD'))
      .map((b) => ({ value: b.shorthand, label: b.shorthand })),
  ]);
  const changed = $derived(choice !== (branch?.upstream ?? ''));

  function close() {
    if (saving) return;
    branch = null;
  }

  async function submit() {
    if (!branch || saving || !changed) return;
    saving = true;
    error = null;
    try {
      await repo.setUpstream(branch.name, choice || null);
      saving = false;
      close();
    } catch (e) {
      error = describeError(e).message;
      saving = false;
    }
  }
</script>

{#if branch}
  <Modal label="Track a remote branch" onbackdropclick={close}>
    <!-- The Modal is the dialog (named above); this is its panel. -->
    <div
      class="dialog"
      role="presentation"
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => {
        e.stopPropagation();
        if (e.key === 'Escape') close();
      }}
    >
      <header class="dialog-header">
        <h2>Track a remote branch</h2>
        <button class="close" aria-label="Close" onclick={close} disabled={saving}>
          <CloseIcon width={16} height={16} />
        </button>
      </header>
      <div class="body">
        <p class="hint">
          Which remote branch <span class="mono">{branch.name}</span> pulls from and pushes to.
        </p>
        <Select aria-label="Remote branch" bind:value={choice} {options} />
        {#if error}
          <p class="error" role="alert">{error}</p>
        {/if}
      </div>
      <footer class="dialog-footer">
        <button class="ghost" onclick={close} disabled={saving}>Cancel</button>
        <button class="primary" onclick={submit} disabled={!changed || saving}>
          {#if saving}<Spinner size={12} /> Saving…{:else}Save{/if}
        </button>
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

  .mono {
    font-family: var(--font-mono);
  }

  .error {
    font-size: var(--font-size-sm);
    color: var(--color-danger, #e5534b);
  }

  .dialog-footer {
    display: flex;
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
  .primary {
    display: inline-flex;
    align-items: center;
    gap: var(--spacing-2);
    padding: var(--spacing-2) var(--spacing-4);
    background: var(--color-accent);
    color: var(--color-text-on-accent);
    border-radius: var(--radius-md);
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
  }
  .primary:hover:not(:disabled) {
    background: var(--color-accent-hover);
  }
  .primary:disabled,
  .ghost:disabled,
  .close:disabled {
    opacity: 0.55;
    cursor: not-allowed;
  }
</style>
