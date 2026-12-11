<script lang="ts">
  /*
    Reset branch to here… — move the current branch to a chosen commit, with
    what happens to the work since spelled out for each mode (git reset
    --soft / --mixed / --hard). A hard reset is a danger dialog: ⌘⏎, and it
    lists the uncommitted files it would throw away.
  */
  import Modal from '$lib/components/Modal.svelte';
  import Spinner from '$lib/components/ui/Spinner.svelte';
  import CloseIcon from '$lib/components/icons/CloseIcon.svelte';
  import type { RepoStore } from '$lib/stores/repo.svelte';
  import * as adv from '$lib/commands/advanced';
  import { describeError } from '$lib/errors';
  import { plural } from '$lib/util/wording';

  let {
    repo,
    commit = $bindable(null),
  }: { repo: RepoStore; commit: { oid: string; summary: string } | null } = $props();

  let mode = $state<adv.ResetMode>('mixed');
  let preview = $state<adv.ResetPreview | null>(null);
  let working = $state(false);
  let error = $state<string | null>(null);

  $effect(() => {
    const c = commit;
    preview = null;
    error = null;
    mode = 'mixed';
    if (!c) return;
    adv
      .resetPreview(repo.path, c.oid)
      .then((p) => {
        if (commit?.oid === c.oid) preview = p;
      })
      .catch((e) => {
        if (commit?.oid === c.oid) error = describeError(e).message;
      });
  });

  const MODES: { id: adv.ResetMode; title: string; hint: string }[] = [
    {
      id: 'soft',
      title: 'Keep the changes, staged',
      hint: 'The branch moves; what the commits after it changed stays, ready to commit again.',
    },
    {
      id: 'mixed',
      title: 'Keep the changes, unstaged',
      hint: 'The branch moves; what they changed stays in your files, nothing staged.',
    },
    {
      id: 'hard',
      title: 'Discard everything since',
      hint: 'The branch moves and your files match that commit. Uncommitted changes are lost too.',
    },
  ];

  const branchName = $derived(preview?.branch ?? 'HEAD');

  function close() {
    if (working) return;
    commit = null;
  }

  async function submit() {
    if (!commit || !preview || working) return;
    working = true;
    error = null;
    try {
      await repo.resetTo(commit.oid, mode);
      working = false;
      close();
    } catch (e) {
      error = describeError(e).message;
      working = false;
    }
  }
</script>

{#if commit}
  <Modal label="Reset branch to here" onbackdropclick={close}>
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
        <h2>Reset {branchName} to here</h2>
        <button class="close" aria-label="Close" onclick={close} disabled={working}>
          <CloseIcon width={16} height={16} />
        </button>
      </header>

      <div class="body">
        <p class="hint">
          Moves {branchName} to <span class="mono">{commit.oid.slice(0, 7)}</span>
          “{commit.summary}”.
          {#if preview}
            {#if preview.leaving}
              {plural(preview.leaving, 'commit')} after it will no longer be on the branch.
            {/if}
            {#if preview.gaining}
              It gains {plural(preview.gaining, 'commit')} it doesn’t have now.
            {/if}
          {/if}
        </p>

        <fieldset class="modes">
          <legend class="sr-only">What happens to the changes</legend>
          {#each MODES as m (m.id)}
            <label class="mode" class:on={mode === m.id}>
              <input
                type="radio"
                name="reset-mode"
                value={m.id}
                bind:group={mode}
                disabled={working}
              />
              <span class="mode-title">{m.title}</span>
              <span class="mode-hint">{m.hint}</span>
            </label>
          {/each}
        </fieldset>

        {#if preview && preview.leavingPushed > 0}
          <p class="warn" role="alert">
            {plural(preview.leavingPushed, 'of these commits is', 'of these commits are')} already pushed:
            putting the branch back on its remote would take a force push, rewriting history others may
            have.
          </p>
        {/if}
        {#if preview && mode === 'hard' && preview.uncommitted.length}
          <p class="warn">
            These uncommitted changes will be lost ({preview.uncommitted.length}):
          </p>
          <ul class="lost">
            {#each preview.uncommitted.slice(0, 50) as f (f)}<li class="mono">{f}</li>{/each}
            {#if preview.uncommitted.length > 50}<li>
                …and {preview.uncommitted.length - 50} more
              </li>{/if}
          </ul>
        {/if}
        {#if error}
          <p class="error" role="alert">{error}</p>
        {/if}
      </div>

      <footer class="dialog-footer">
        <button class="ghost" onclick={close} disabled={working}>Cancel</button>
        <button
          class={mode === 'hard' ? 'danger' : 'primary'}
          onclick={submit}
          disabled={!preview || working}
        >
          {#if working}<Spinner size={12} /> Resetting…{:else if mode === 'hard'}Discard and reset{:else}Reset{/if}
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

  .modes {
    display: flex;
    flex-direction: column;
    gap: var(--spacing-2);
    border: 0;
    padding: 0;
    margin: 0;
  }
  .mode {
    display: grid;
    grid-template-columns: auto 1fr;
    column-gap: var(--spacing-2);
    align-items: baseline;
    padding: var(--spacing-2) var(--spacing-3);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-md);
    cursor: pointer;
  }
  .mode.on {
    border-color: var(--color-accent);
  }
  .mode-title {
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
    color: var(--color-text-primary);
  }
  .mode-hint {
    grid-column: 2;
    font-size: var(--font-size-sm);
    color: var(--color-text-muted);
  }
  .warn {
    font-size: var(--font-size-sm);
    color: var(--color-warning-text);
  }
  .lost {
    margin: 0;
    padding-left: var(--spacing-4);
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
    max-height: 8em;
    overflow: auto;
  }
  .danger {
    display: inline-flex;
    align-items: center;
    gap: var(--spacing-2);
    padding: var(--spacing-2) var(--spacing-4);
    background: var(--color-danger, #e5534b);
    color: #fff;
    border-radius: var(--radius-md);
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
  }
  .danger:disabled {
    opacity: 0.55;
    cursor: not-allowed;
  }

  .sr-only {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip: rect(0 0 0 0);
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
  .close:disabled {
    opacity: 0.55;
    cursor: not-allowed;
  }
</style>
