<script lang="ts">
  import Modal from '$lib/components/Modal.svelte';
  import Spinner from '$lib/components/ui/Spinner.svelte';
  import CloseIcon from '$lib/components/icons/CloseIcon.svelte';
  import type { RepoStore } from '$lib/stores/repo.svelte';
  import type { AppError } from '$lib/types';

  let { repo, open = $bindable(false) }: { repo: RepoStore; open: boolean } = $props();

  let name = $state('origin');
  let url = $state('');
  let adding = $state(false);
  let error = $state<string | null>(null);

  // A remote name is taken if the repo already has one with that name.
  const duplicate = $derived(
    repo.remotes.some((r) => r.name.toLowerCase() === name.trim().toLowerCase()),
  );
  const canAdd = $derived(!adding && name.trim().length > 0 && url.trim().length > 0 && !duplicate);

  function reset() {
    name = 'origin';
    url = '';
    error = null;
  }

  function cancel() {
    if (adding) return;
    reset();
    open = false;
  }

  async function submit() {
    if (!canAdd) return;
    adding = true;
    error = null;
    try {
      await repo.addRemote(name.trim(), url.trim());
      reset();
      open = false;
    } catch (e) {
      error = (e as AppError)?.message ?? String(e);
    } finally {
      adding = false;
    }
  }
</script>

{#if open}
  <Modal label="Add remote" onbackdropclick={cancel}>
    <div
      class="dialog"
      role="dialog"
      tabindex="-1"
      aria-label="Add remote"
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => {
        e.stopPropagation();
        if (e.key === 'Escape') cancel();
      }}
    >
      <header class="dialog-header">
        <h2>Add remote</h2>
        <button class="close" aria-label="Close" onclick={cancel} disabled={adding}>
          <CloseIcon width={16} height={16} />
        </button>
      </header>

      <div class="body">
        <p class="hint">
          Link this repository to a remote you created on GitHub, GitLab, or elsewhere. Paste the
          repository URL below, then use Push to publish your commits.
        </p>

        <label class="field">
          <span class="field-label">Name</span>
          <input
            class="input"
            placeholder="origin"
            bind:value={name}
            disabled={adding}
            onkeydown={(e) => {
              if (e.key === 'Enter' && canAdd) submit();
            }}
          />
        </label>

        <label class="field">
          <span class="field-label">Repository URL</span>
          <!-- svelte-ignore a11y_autofocus -->
          <input
            autofocus
            class="input"
            placeholder="https://github.com/owner/repo.git"
            bind:value={url}
            disabled={adding}
            onkeydown={(e) => {
              if (e.key === 'Enter' && canAdd) submit();
            }}
          />
        </label>

        {#if duplicate && name.trim().length > 0}
          <p class="error" role="alert">A remote named “{name.trim()}” already exists.</p>
        {/if}

        {#if error}
          <p class="error" role="alert">{error}</p>
        {/if}
      </div>

      <footer class="dialog-footer">
        <button class="ghost" onclick={cancel} disabled={adding}>Cancel</button>
        <button class="primary" onclick={submit} disabled={!canAdd}>
          {#if adding}<Spinner size={12} /> Adding…{:else}Add remote{/if}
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
