<script lang="ts">
  /*
    New branch here… — a branch made at a chosen commit (History's commit
    menu), checked out or not.
  */
  import Modal from '$lib/components/Modal.svelte';
  import Spinner from '$lib/components/ui/Spinner.svelte';
  import CloseIcon from '$lib/components/icons/CloseIcon.svelte';
  import type { RepoStore } from '$lib/stores/repo.svelte';
  import { describeError } from '$lib/errors';

  let {
    repo,
    commit = $bindable(null),
  }: { repo: RepoStore; commit: { oid: string; summary: string } | null } = $props();

  let name = $state('');
  let checkout = $state(true);
  let creating = $state(false);
  let error = $state<string | null>(null);

  const trimmed = $derived(name.trim());
  const taken = $derived(repo.branches.some((b) => !b.isRemote && b.shorthand === trimmed));
  const canCreate = $derived(!creating && trimmed.length > 0 && !/\s/.test(trimmed) && !taken);

  function close() {
    if (creating) return;
    name = '';
    error = null;
    commit = null;
  }

  async function submit() {
    if (!canCreate || !commit) return;
    creating = true;
    error = null;
    try {
      await repo.createBranch(trimmed, checkout, commit.oid);
      creating = false;
      close();
    } catch (e) {
      error = describeError(e).message;
      creating = false;
    }
  }
</script>

{#if commit}
  <Modal label="New branch here" onbackdropclick={close}>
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
        <h2>New branch here</h2>
        <button class="close" aria-label="Close" onclick={close} disabled={creating}>
          <CloseIcon width={16} height={16} />
        </button>
      </header>

      <div class="body">
        <p class="hint">
          Starts at <span class="mono">{commit.oid.slice(0, 7)}</span> “{commit.summary}”.
        </p>
        <label class="field">
          <span class="field-label">Branch name</span>
          <!-- svelte-ignore a11y_autofocus -->
          <input
            autofocus
            class="input mono"
            aria-label="New branch name"
            bind:value={name}
            disabled={creating}
            onkeydown={(e) => {
              if (e.key === 'Enter' && canCreate) {
                e.preventDefault();
                void submit();
              }
            }}
          />
        </label>
        <label class="check">
          <input type="checkbox" bind:checked={checkout} disabled={creating} />
          Switch to it
        </label>
        {#if taken}
          <p class="error" role="alert">A branch named “{trimmed}” already exists.</p>
        {:else if /\s/.test(trimmed)}
          <p class="error" role="alert">A branch name can’t contain spaces.</p>
        {/if}
        {#if error}
          <p class="error" role="alert">{error}</p>
        {/if}
      </div>

      <footer class="dialog-footer">
        <button class="ghost" onclick={close} disabled={creating}>Cancel</button>
        <button class="primary" onclick={submit} disabled={!canCreate}>
          {#if creating}<Spinner size={12} /> Creating…{:else}Create branch{/if}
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

  .field {
    display: flex;
    flex-direction: column;
    gap: var(--spacing-1);
  }
  .field-label {
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
    color: var(--color-text-secondary);
  }

  .input {
    width: 100%;
    padding: var(--spacing-2) var(--spacing-3);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-md);
    background: var(--color-bg-secondary);
    color: var(--color-text-primary);
    font-size: var(--font-size-sm);
  }
  .input:focus {
    outline: none;
    border-color: var(--color-accent);
  }

  .check {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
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
