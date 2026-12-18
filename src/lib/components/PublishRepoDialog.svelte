<script lang="ts">
  import { describeError } from '$lib/errors';
  import Modal from '$lib/components/Modal.svelte';
  import Spinner from '$lib/components/ui/Spinner.svelte';
  import Checkbox from '$lib/components/ui/Checkbox.svelte';
  import CloseIcon from '$lib/components/icons/CloseIcon.svelte';
  import { listAccounts } from '$lib/commands/credentials';
  import { createForgeRepo } from '$lib/commands/forge';
  import type { RepoStore } from '$lib/stores/repo.svelte';
  import type { Account } from '$lib/types';

  /** Publish to GitHub…: make a new repository on a linked GitHub account,
   *  add it as origin, and push the current branch to it. */
  let {
    repo,
    open = $bindable(false),
    onManageAccounts,
  }: { repo: RepoStore; open: boolean; onManageAccounts?: () => void } = $props();

  const folderName = $derived(
    (repo.path.split(/[\\/]/).filter(Boolean).pop() ?? '').replace(/[^A-Za-z0-9._-]+/g, '-'),
  );

  let accounts = $state<Account[] | null>(null);
  let accountId = $state('');
  let name = $state('');
  let description = $state('');
  let isPrivate = $state(true);
  let step = $state<'idle' | 'creating' | 'pushing'>('idle');
  let error = $state<string | null>(null);

  const github = $derived((accounts ?? []).filter((a) => a.provider === 'github'));
  const nameOk = $derived(
    /^[A-Za-z0-9._-]{1,100}$/.test(name.trim()) && !/^\.{1,2}$/.test(name.trim()),
  );
  const busy = $derived(step !== 'idle');
  const canPublish = $derived(!busy && !!accountId && nameOk);

  $effect(() => {
    if (!open) return;
    name = folderName;
    description = '';
    isPrivate = true;
    error = null;
    accounts = null;
    listAccounts()
      .then((list) => {
        accounts = list;
        accountId = list.find((a) => a.provider === 'github')?.id ?? '';
      })
      .catch((e) => {
        accounts = [];
        error = describeError(e).message;
      });
  });

  function cancel() {
    if (busy) return;
    open = false;
  }

  async function publish() {
    if (!canPublish) return;
    error = null;
    step = 'creating';
    try {
      const made = await createForgeRepo({
        accountId,
        name: name.trim(),
        private: isPrivate,
        description: description.trim() || null,
      });
      await repo.addRemote('origin', made.httpsUrl);
      step = 'pushing';
      open = false;
      // A failure shows as the push's own error toast.
      if (repo.status?.branch) await repo.push('origin').catch(() => {});
    } catch (e) {
      error = describeError(e).message;
    } finally {
      step = 'idle';
    }
  }
</script>

{#if open}
  <Modal label="Publish to GitHub" onbackdropclick={cancel}>
    <div
      class="dialog"
      role="dialog"
      tabindex="-1"
      aria-label="Publish to GitHub"
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => {
        e.stopPropagation();
        if (e.key === 'Escape') cancel();
      }}
    >
      <header class="dialog-header">
        <h2>Publish to GitHub</h2>
        <button class="close" aria-label="Close" onclick={cancel} disabled={busy}>
          <CloseIcon width={16} height={16} />
        </button>
      </header>

      <div class="body">
        {#if accounts === null}
          <p class="hint"><Spinner size={12} /> Looking for your GitHub accounts…</p>
        {:else if !github.length}
          <p class="hint">
            Link a GitHub account first: publishing makes the repository on it, then pushes this
            branch there.
          </p>
          {#if onManageAccounts}
            <div>
              <button
                class="ghost"
                onclick={() => {
                  open = false;
                  onManageAccounts?.();
                }}>Link account…</button
              >
            </div>
          {/if}
        {:else}
          <p class="hint">
            Makes a new, empty repository on GitHub, adds it as <code>origin</code> and pushes {repo
              .status?.branch ?? 'this branch'} to it.
          </p>
          {#if github.length > 1}
            <label class="field">
              <span class="field-label">Account</span>
              <select class="input" bind:value={accountId} disabled={busy}>
                {#each github as a (a.id)}
                  <option value={a.id}
                    >{a.username}{a.host && a.host !== 'github.com' ? ` (${a.host})` : ''}{a.label
                      ? ` · ${a.label}`
                      : ''}</option
                  >
                {/each}
              </select>
            </label>
          {/if}
          <label class="field">
            <span class="field-label">Name</span>
            <!-- svelte-ignore a11y_autofocus -->
            <input
              autofocus
              class="input"
              bind:value={name}
              disabled={busy}
              onkeydown={(e) => {
                if (e.key === 'Enter' && canPublish) publish();
              }}
            />
          </label>
          {#if name.trim() && !nameOk}
            <p class="error" role="alert">
              A repository name can have letters, numbers, - _ and . only.
            </p>
          {/if}
          <label class="field">
            <span class="field-label">Description <span class="optional">(optional)</span></span>
            <input
              class="input"
              bind:value={description}
              disabled={busy}
              onkeydown={(e) => {
                if (e.key === 'Enter' && canPublish) publish();
              }}
            />
          </label>
          <label class="check">
            <Checkbox bind:checked={isPrivate} disabled={busy} aria-label="Private" />
            <span>Private: only you, and people you invite, can see it</span>
          </label>
        {/if}

        {#if error}
          <p class="error" role="alert">{error}</p>
        {/if}
      </div>

      <footer class="dialog-footer">
        <button class="ghost" onclick={cancel} disabled={busy}>Cancel</button>
        <button class="primary" onclick={publish} disabled={!canPublish}>
          {#if step === 'creating'}<Spinner size={12} /> Publishing…{:else}Publish{/if}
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
  .optional {
    font-weight: normal;
    color: var(--color-text-faint);
  }
  .check {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
</style>
