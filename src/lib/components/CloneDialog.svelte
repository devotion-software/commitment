<!--
  Clone a repository: pick one your linked accounts can reach (grouped by
  owner — you, then your organisations / groups / workspaces) or paste its
  URL. The location starts at Settings › Git › Cloning's default, and a
  picked repository is cloned over HTTPS or SSH as set there.
-->
<script module lang="ts">
  import { __resetRemoteRepos } from '$lib/stores/remoteRepos.svelte';

  /** Test-only: forget the repositories listed this session. */
  export function __clearCloneRepoCache(): void {
    __resetRemoteRepos();
  }
</script>

<script lang="ts">
  import { open as openDirDialog } from '@tauri-apps/plugin-dialog';
  import Modal from '$lib/components/Modal.svelte';
  import Spinner from '$lib/components/ui/Spinner.svelte';
  import ActionButton from '$lib/components/ui/ActionButton.svelte';
  import CloseIcon from '$lib/components/icons/CloseIcon.svelte';
  import RemoteRepoPicker from '$lib/components/RemoteRepoPicker.svelte';
  import { cloneRepo } from '$lib/commands/repo';
  import { listen } from '@tauri-apps/api/event';
  import type { RemoteRepo } from '$lib/commands/forge';
  import { useAccounts } from '$lib/stores/accounts.svelte';
  import { usePreferences } from '$lib/stores/preferences.svelte';
  import { forgeAccounts as listable, type RemoteRepoItem } from '$lib/stores/remoteRepos.svelte';
  import type { AppError } from '$lib/types';

  let { open = $bindable(), onCloned }: { open: boolean; onCloned: (_path: string) => void } =
    $props();

  const accounts = useAccounts();
  const prefs = usePreferences();

  let url = $state('');
  let location = $state('');
  let folder = $state('');
  let folderEdited = $state(false);
  let cloning = $state(false);
  let error = $state<string | null>(null);

  // ── Your repositories ──────────────────────────────────────────────────────
  /** The repository whose URL is in the URL field, if one was picked. */
  let pickedKey = $state<string | null>(null);

  const forgeAccounts = $derived(listable(accounts.accounts));

  let wasOpen = false;
  $effect(() => {
    if (open && !wasOpen) {
      if (!location) location = prefs.current.cloneLocation;
      if (!accounts.accounts.length) void accounts.load();
    }
    wasOpen = open;
  });

  function urlFor(repo: RemoteRepo): string {
    return prefs.current.cloneProtocol === 'ssh' && repo.sshUrl ? repo.sshUrl : repo.httpsUrl;
  }

  function pick(item: RemoteRepoItem) {
    pickedKey = item.key;
    url = urlFor(item.repo);
    folderEdited = false;
    folder = item.repo.name;
  }

  // ── URL, location, folder ──────────────────────────────────────────────────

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
    pickedKey = null;
  }

  function cancel() {
    if (cloning) return;
    reset();
    open = false;
  }

  /** Objects received of the total, while a clone runs. */
  let progress = $state<{ received: number; total: number } | null>(null);
  const percent = $derived(
    progress && progress.total ? Math.floor((progress.received / progress.total) * 100) : null,
  );

  async function submit() {
    if (!canClone) return;
    cloning = true;
    error = null;
    progress = null;
    const unlisten = await listen<{ received: number; total: number }>(
      'clone-progress',
      (e) => (progress = e.payload),
    ).catch(() => () => {});
    try {
      const canonical = await cloneRepo(url.trim(), dest);
      onCloned(canonical);
      reset();
      open = false;
    } catch (e) {
      error = (e as AppError)?.message ?? String(e);
    } finally {
      unlisten();
      cloning = false;
      progress = null;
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
        else if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) {
          e.preventDefault();
          void submit();
        }
      }}
    >
      <header class="dialog-header">
        <h2>Clone repository</h2>
        <button class="close" aria-label="Close" onclick={cancel} disabled={cloning}>
          <CloseIcon width={16} height={16} />
        </button>
      </header>

      <div class="body">
        <RemoteRepoPicker {pickedKey} onpick={pick} disabled={cloning} autofocus />

        <label class="field">
          <span class="field-label">Repository URL</span>
          <!-- svelte-ignore a11y_autofocus -->
          <input
            autofocus={!forgeAccounts.length}
            class="input"
            placeholder="https://github.com/owner/repo.git"
            bind:value={url}
            disabled={cloning}
            oninput={() => (pickedKey = null)}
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
            <ActionButton size="md" onclick={pickLocation} disabled={cloning}>Browse…</ActionButton>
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
        <ActionButton size="md" onclick={cancel} disabled={cloning} chord="Escape"
          >Cancel</ActionButton
        >
        <ActionButton
          size="md"
          variant="primary"
          onclick={submit}
          disabled={!canClone}
          chord="Mod+Enter"
        >
          {#if cloning}<Spinner size={12} />
            {percent === null ? 'Cloning…' : `Cloning… ${percent}%`}{:else}Clone{/if}
        </ActionButton>
      </footer>
    </div>
  </Modal>
{/if}

<style>
  .dialog {
    width: min(560px, 92vw);
    max-height: 90vh;
    display: flex;
    flex-direction: column;
    /* The same solid surface as every other dialog: the page behind is
       blurred, not shown through. */
    background: var(--color-bg-overlay);
    -webkit-backdrop-filter: blur(24px);
    backdrop-filter: blur(24px);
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
    overflow-y: auto;
    min-height: 0;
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
    height: var(--control-height);
    padding: 0 var(--spacing-3);
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-md);
    background: var(--color-bg-input);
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
  .close:disabled {
    opacity: 0.55;
    cursor: not-allowed;
  }
</style>
