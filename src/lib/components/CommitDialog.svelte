<script lang="ts">
  import Modal from '$lib/components/Modal.svelte';
  import Spinner from '$lib/components/ui/Spinner.svelte';
  import Kbd from '$lib/components/ui/Kbd.svelte';
  import CloseIcon from '$lib/components/icons/CloseIcon.svelte';
  import WarningIcon from '$lib/components/icons/WarningIcon.svelte';
  import type { RepoStore } from '$lib/stores/repo.svelte';
  import { useAccounts } from '$lib/stores/accounts.svelte';
  import { useToast } from '$lib/stores/toast.svelte';
  import { getCommitDraft, setCommitDraft } from '$lib/stores/commitDrafts';
  import type { CommitAuthor } from '$lib/commands/git';
  import type { AppError } from '$lib/types';

  /**
   * The keyboard commit: ⌘C opens it to commit what's staged, ⇧⌘C to stage
   * everything and commit. It edits the same per-repo draft as the commit box,
   * so a message started in one carries over to the other. Staging for ⇧⌘C
   * happens on submit, so cancelling leaves the index untouched.
   */
  let { repo }: { repo: RepoStore } = $props();

  const accounts = useAccounts();
  const toast = useToast();

  let message = $state('');
  let working = $state(false);
  let error = $state<string | null>(null);
  let textarea = $state<HTMLTextAreaElement>();

  const mode = $derived(repo.commitDialog);
  const staged = $derived(repo.status?.staged ?? []);
  const unstaged = $derived(repo.status?.unstaged ?? []);
  // Files the commit will contain: staged ones, plus (⇧⌘C) every pending change.
  const fileCount = $derived(
    mode === 'all' ? new Set([...staged, ...unstaged].map((e) => e.path)).size : staged.length,
  );
  const canCommit = $derived(!working && fileCount > 0 && message.trim().length > 0);

  const author = $derived.by<CommitAuthor | null>(() => {
    const a = accounts.accounts.find((x) => x.id === repo.commitAuthorId && x.email);
    return a && a.email ? { name: a.displayName || a.username, email: a.email } : null;
  });

  // Load the draft each time the dialog opens.
  let wasOpen = false;
  $effect(() => {
    const isOpen = mode !== null;
    if (isOpen && !wasOpen) {
      message = getCommitDraft(repo.path);
      error = null;
      repo.dismissSecretFindings();
      accounts.load();
      queueMicrotask(() => textarea?.focus());
    }
    wasOpen = isOpen;
  });

  /** Keep the typed message as the draft (shared with the commit box). */
  function saveDraft(text: string) {
    setCommitDraft(repo.path, text);
    repo.draftVersion++;
  }

  function cancel() {
    if (working) return;
    saveDraft(message);
    repo.dismissSecretFindings();
    repo.commitDialog = null;
  }

  async function submit(force = false) {
    if (!canCommit) return;
    working = true;
    error = null;
    try {
      if (mode === 'all' && unstaged.length > 0 && !force) {
        await repo.stageAll(unstaged.map((e) => e.path));
      }
      const committed = await repo.commit(message.trim(), force, author);
      if (!committed) return; // Held on likely secrets — shown below.
      const n = fileCount;
      saveDraft('');
      repo.commitDialog = null;
      toast.addToast(`Committed ${n} file${n === 1 ? '' : 's'}.`, 'success', 2500);
    } catch (e) {
      error = (e as AppError)?.message ?? String(e);
    } finally {
      working = false;
    }
  }
</script>

{#if mode}
  <Modal label="Commit" onbackdropclick={cancel}>
    <div
      class="dialog"
      role="dialog"
      tabindex="-1"
      aria-label="Commit"
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => {
        e.stopPropagation();
        if (e.key === 'Escape') {
          e.preventDefault();
          cancel();
        }
      }}
    >
      <header class="dialog-header">
        <h2>{mode === 'all' ? 'Stage all and commit' : 'Commit'}</h2>
        <button class="close" aria-label="Close" onclick={cancel} disabled={working}>
          <CloseIcon width={16} height={16} />
        </button>
      </header>

      <div class="body">
        <p class="hint">
          {#if fileCount === 0}
            {mode === 'all' ? 'There are no changes to commit.' : 'Nothing is staged.'}
            {#if mode === 'staged' && unstaged.length > 0}
              Use ⇧⌘C to stage everything and commit.
            {/if}
          {:else if mode === 'all' && unstaged.length > 0}
            Stages {unstaged.length} change{unstaged.length === 1 ? '' : 's'}, then commits
            {fileCount} file{fileCount === 1 ? '' : 's'} to
            <strong>{repo.status?.branch ?? 'HEAD'}</strong>.
          {:else}
            Commits {fileCount} file{fileCount === 1 ? '' : 's'} to
            <strong>{repo.status?.branch ?? 'HEAD'}</strong>.
          {/if}
        </p>

        <textarea
          bind:this={textarea}
          bind:value={message}
          class="input"
          rows="5"
          placeholder="Commit message"
          aria-label="Commit message"
          disabled={working}
          onkeydown={(e) => {
            // ↵ (or ⌘↵) commits; ⇧↵ adds a line.
            if (e.key === 'Enter' && !e.shiftKey) {
              e.preventDefault();
              submit();
            }
          }}
        ></textarea>

        {#if author}
          <p class="hint">As {author.name} &lt;{author.email}&gt;</p>
        {/if}

        {#if repo.secretFindings.length > 0}
          <div class="secrets" role="alert">
            <span class="secrets-title">
              <WarningIcon width={14} height={14} />
              {repo.secretFindings.length} potential secret{repo.secretFindings.length === 1
                ? ''
                : 's'} in the staged changes
            </span>
            <ul>
              {#each repo.secretFindings.slice(0, 5) as f (f.file + f.line + f.ruleId)}
                <li class="mono">{f.file}:{f.line} — {f.ruleName}</li>
              {/each}
            </ul>
          </div>
        {/if}

        {#if error}
          <p class="error" role="alert">{error}</p>
        {/if}
      </div>

      <footer class="dialog-footer">
        <span class="keys"><Kbd chord="Enter" /> commit · <Kbd chord="Shift+Enter" /> new line</span
        >
        <button class="ghost" onclick={cancel} disabled={working}>Cancel</button>
        {#if repo.secretFindings.length > 0}
          <button class="danger" onclick={() => submit(true)} disabled={!canCommit}>
            Commit anyway
          </button>
        {:else}
          <button class="primary" onclick={() => submit()} disabled={!canCommit}>
            {#if working}<Spinner size={12} /> Committing…{:else}Commit{/if}
          </button>
        {/if}
      </footer>
    </div>
  </Modal>
{/if}

<style>
  .dialog {
    width: min(560px, 92vw);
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

  .hint {
    font-size: var(--font-size-sm);
    color: var(--color-text-muted);
    line-height: 1.5;
  }
  .hint strong {
    color: var(--color-text-secondary);
    font-weight: var(--font-weight-medium);
  }

  .input {
    width: 100%;
    padding: var(--spacing-2) var(--spacing-3);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-md);
    background: var(--color-bg-secondary);
    color: var(--color-text-primary);
    font-size: var(--font-size-sm);
    font-family: inherit;
    resize: vertical;
  }
  .input:focus {
    outline: none;
    border-color: var(--color-accent);
  }

  .secrets {
    display: flex;
    flex-direction: column;
    gap: var(--spacing-1);
    padding: var(--spacing-2) var(--spacing-3);
    border: 1px solid var(--color-warning);
    border-radius: var(--radius-md);
    background: var(--color-warning-subtle);
    font-size: var(--font-size-sm);
  }
  .secrets-title {
    display: inline-flex;
    align-items: center;
    gap: var(--spacing-1);
    color: var(--color-warning);
    font-weight: var(--font-weight-semibold);
  }
  .secrets ul {
    list-style: none;
    font-size: var(--font-size-xs);
    color: var(--color-text-secondary);
  }
  .mono {
    font-family: var(--font-family-mono);
  }

  .error {
    font-size: var(--font-size-sm);
    color: var(--color-danger, #e5534b);
  }

  .dialog-footer {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: var(--spacing-2);
    padding: var(--spacing-3) var(--spacing-4);
    border-top: 1px solid var(--color-border);
  }
  .keys {
    margin-right: auto;
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: var(--font-size-xs);
    color: var(--color-text-muted);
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
  .primary,
  .danger {
    display: inline-flex;
    align-items: center;
    gap: var(--spacing-2);
    padding: var(--spacing-2) var(--spacing-4);
    color: var(--color-text-on-accent);
    border-radius: var(--radius-md);
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
  }
  .primary {
    background: var(--color-accent);
  }
  .primary:hover:not(:disabled) {
    background: var(--color-accent-hover);
  }
  .danger {
    background: var(--color-danger);
  }
  .primary:disabled,
  .danger:disabled,
  .ghost:disabled,
  .close:disabled {
    opacity: 0.55;
    cursor: not-allowed;
  }
</style>
