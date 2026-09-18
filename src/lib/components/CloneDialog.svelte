<script lang="ts">
  import { open as openDirDialog } from '@tauri-apps/plugin-dialog';
  import Modal from '$lib/components/Modal.svelte';
  import Spinner from '$lib/components/ui/Spinner.svelte';
  import CloseIcon from '$lib/components/icons/CloseIcon.svelte';
  import FolderIcon from '$lib/components/icons/FolderIcon.svelte';
  import { cloneRepo } from '$lib/commands/repo';
  import type { AppError } from '$lib/types';

  let { open = $bindable(), onCloned }: { open: boolean; onCloned: (_path: string) => void } =
    $props();

  let url = $state('');
  let location = $state('');
  let folder = $state('');
  let folderEdited = $state(false);
  let cloning = $state(false);
  let error = $state<string | null>(null);

  /** Derive a repository folder name from a clone URL. */
  function nameFromUrl(u: string): string {
    const trimmed = u.trim().replace(/\/+$/, '');
    // Handle scp-style git@host:owner/repo.git and https URLs alike.
    const seg = trimmed.split(/[/:]/).pop() ?? '';
    return seg.replace(/\.git$/i, '');
  }

  // Keep the folder name in sync with the URL until the user edits it manually.
  $effect(() => {
    const derived = nameFromUrl(url);
    if (!folderEdited) folder = derived;
  });

  const dest = $derived(location && folder ? `${location.replace(/\/+$/, '')}/${folder}` : '');
  const canClone = $derived(
    !cloning && url.trim().length > 0 && location.length > 0 && folder.length > 0,
  );

  async function pickLocation() {
    const picked = await openDirDialog({
      directory: true,
      multiple: false,
      title: 'Choose Location',
    });
    if (typeof picked === 'string') location = picked;
  }

  function reset() {
    url = '';
    location = '';
    folder = '';
    folderEdited = false;
    error = null;
  }

  function cancel() {
    if (cloning) return;
    reset();
    open = false;
  }

  async function submit() {
    if (!canClone) return;
    cloning = true;
    error = null;
    try {
      const canonical = await cloneRepo(url.trim(), dest);
      onCloned(canonical);
      reset();
      open = false;
    } catch (e) {
      error = (e as AppError)?.message ?? String(e);
    } finally {
      cloning = false;
    }
  }
</script>

{#if open}
  <Modal label="Clone repository" onbackdropclick={cancel}>
    <div
      class="dialog"
      role="dialog"
      tabindex="-1"
      aria-label="Clone repository"
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => {
        e.stopPropagation();
        if (e.key === 'Escape') cancel();
      }}
    >
      <header class="dialog-header">
        <h2>Clone repository</h2>
        <button class="close" aria-label="Close" onclick={cancel} disabled={cloning}>
          <CloseIcon width={16} height={16} />
        </button>
      </header>

      <div class="body">
        <label class="field">
          <span class="field-label">Repository URL</span>
          <!-- svelte-ignore a11y_autofocus -->
          <input
            autofocus
            class="input"
            placeholder="https://github.com/owner/repo.git"
            bind:value={url}
            disabled={cloning}
            onkeydown={(e) => {
              if (e.key === 'Enter' && canClone) submit();
            }}
          />
        </label>

        <label class="field">
          <span class="field-label">Location</span>
          <div class="location-row">
            <input
              class="input"
              placeholder="Parent folder for the clone"
              bind:value={location}
              disabled={cloning}
            />
            <button class="browse" onclick={pickLocation} disabled={cloning}>
              <FolderIcon width={14} height={14} /> Browse…
            </button>
          </div>
        </label>

        <label class="field">
          <span class="field-label">Folder name</span>
          <input
            class="input"
            placeholder="repo"
            bind:value={folder}
            disabled={cloning}
            oninput={() => (folderEdited = true)}
            onkeydown={(e) => {
              if (e.key === 'Enter' && canClone) submit();
            }}
          />
        </label>

        {#if dest}
          <p class="dest-preview" title={dest}>Clones into <span class="mono">{dest}</span></p>
        {/if}

        {#if error}
          <p class="error" role="alert">{error}</p>
        {/if}
      </div>

      <footer class="dialog-footer">
        <button class="ghost" onclick={cancel} disabled={cloning}>Cancel</button>
        <button class="primary" onclick={submit} disabled={!canClone}>
          {#if cloning}<Spinner size={12} /> Cloning…{:else}Clone{/if}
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
    background: var(--color-bg-primary);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-lg);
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

  .location-row {
    display: flex;
    gap: var(--spacing-2);
  }
  .browse {
    display: inline-flex;
    align-items: center;
    gap: var(--spacing-1);
    padding: 0 var(--spacing-3);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-md);
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
    white-space: nowrap;
  }
  .browse:hover:not(:disabled) {
    background: var(--color-bg-hover);
    color: var(--color-text-primary);
  }

  .dest-preview {
    font-size: var(--font-size-xs);
    color: var(--color-text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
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
  .browse:disabled,
  .close:disabled {
    opacity: 0.55;
    cursor: not-allowed;
  }
</style>
