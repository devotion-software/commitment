<!--
  OpenRepoResolveDialog — the folder picked to open isn't a Git repository:
  initialise one there, link it to a remote repository (git init, add origin,
  fetch, switch to its default branch, keeping every file as it is), or open
  the repository a parent folder belongs to. A remote whose name matches the
  folder's is suggested.
-->
<script lang="ts">
  import Modal from '$lib/components/Modal.svelte';
  import Spinner from '$lib/components/ui/Spinner.svelte';
  import ActionButton from '$lib/components/ui/ActionButton.svelte';
  import CloseIcon from '$lib/components/icons/CloseIcon.svelte';
  import RemoteRepoPicker from '$lib/components/RemoteRepoPicker.svelte';
  import { useAccounts } from '$lib/stores/accounts.svelte';
  import { usePreferences } from '$lib/stores/preferences.svelte';
  import {
    useRemoteRepos,
    forgeAccounts,
    suggestRepo,
    type RemoteRepoItem,
  } from '$lib/stores/remoteRepos.svelte';
  import type { RemoteRepo } from '$lib/commands/forge';

  let {
    open = $bindable(false),
    folder = '',
    parentRepo = null,
    busy = false,
    onInit,
    onLink,
    onUseParent,
    onCancel,
  }: {
    open: boolean;
    folder: string;
    parentRepo: string | null;
    busy: boolean;
    onInit: () => void;
    /** Link the folder to the remote repository at this URL. */
    onLink: (_url: string) => void;
    onUseParent: () => void;
    onCancel: () => void;
  } = $props();

  const accounts = useAccounts();
  const prefs = usePreferences();
  const remoteRepos = useRemoteRepos();

  const folderName = $derived(folder.replace(/\/+$/, '').split('/').pop() || folder);

  /** Choosing what to do, or linking to a remote. */
  let step = $state<'choose' | 'link'>('choose');
  let url = $state('');
  /** The repository whose URL is in the URL field, if one was picked. */
  let pickedKey = $state<string | null>(null);

  // Each time it opens: start over, and list your repositories so a match
  // for the folder's name can be suggested.
  let wasOpen = false;
  $effect(() => {
    if (open && !wasOpen) {
      step = 'choose';
      url = '';
      pickedKey = null;
      if (!accounts.accounts.length) void accounts.load();
    }
    wasOpen = open;
  });
  const listed = $derived(forgeAccounts(accounts.accounts));
  $effect(() => {
    if (open) remoteRepos.loadAll(listed);
  });

  const suggestion = $derived(suggestRepo(remoteRepos.items(listed), folderName));

  function urlFor(repo: RemoteRepo): string {
    return prefs.current.cloneProtocol === 'ssh' && repo.sshUrl ? repo.sshUrl : repo.httpsUrl;
  }

  function pick(item: RemoteRepoItem) {
    pickedKey = item.key;
    url = urlFor(item.repo);
  }

  function startLink() {
    step = 'link';
    if (!url && suggestion) pick(suggestion);
  }

  /** HTTPS, SSH (`ssh://` or `git@host:owner/repo`), git:// or file://. */
  const looksLikeUrl = (u: string) =>
    /^(https?|ssh|git|file):\/\/\S+$/i.test(u) || /^[\w.-]+@[\w.-]+:\S+$/.test(u);
  const trimmed = $derived(url.trim());
  const urlProblem = $derived(
    trimmed && !looksLikeUrl(trimmed)
      ? 'Enter an HTTPS or SSH URL, like https://github.com/owner/repo.git or git@github.com:owner/repo.git.'
      : null,
  );
  const canLink = $derived(!busy && !!trimmed && !urlProblem);

  function link() {
    if (canLink) onLink(trimmed);
  }

  function cancel() {
    if (busy) return;
    onCancel();
  }

  /** Esc: from linking back to the choices, else close. */
  function stepBack() {
    if (busy) return;
    if (step === 'link') step = 'choose';
    else onCancel();
  }
</script>

{#if open}
  <Modal label="Not a Git repository" onbackdropclick={cancel}>
    <div
      class="dialog"
      class:wide={step === 'link'}
      role="dialog"
      tabindex="-1"
      aria-label={step === 'link' ? 'Link to a remote repository' : 'Not a Git repository'}
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => {
        e.stopPropagation();
        if (e.key === 'Escape') stepBack();
        else if (
          e.key === 'Enter' &&
          step === 'link' &&
          !e.defaultPrevented &&
          !(e.target instanceof HTMLButtonElement)
        ) {
          // In the URL field, or on a repository already picked: Link.
          e.preventDefault();
          link();
        }
      }}
    >
      <header class="dialog-header">
        <h2>{step === 'link' ? 'Link to a remote repository' : 'Not a Git repository'}</h2>
        <button class="close" aria-label="Close" onclick={cancel} disabled={busy}>
          <CloseIcon width={16} height={16} />
        </button>
      </header>
      {#if step === 'choose'}
        <div class="body">
          <p class="hint">
            <span class="mono" title={folder}>{folderName}</span> isn’t a Git repository. What would you
            like to do?
          </p>
          <button
            class="choice"
            class:primary-choice={!suggestion}
            data-modal-confirm={suggestion ? undefined : ''}
            onclick={onInit}
            disabled={busy}
          >
            <span class="choice-title">Initialize a repository here</span>
            <span class="choice-sub"
              >Run <span class="mono">git init</span> to turn this folder into a new repository.</span
            >
          </button>
          <button
            class="choice"
            class:primary-choice={!!suggestion}
            data-modal-confirm={suggestion ? '' : undefined}
            onclick={startLink}
            disabled={busy}
          >
            <span class="choice-title">Link to a remote repository…</span>
            <span class="choice-sub">
              {#if suggestion}
                Looks like <span class="mono">{suggestion.repo.fullName}</span>, whose name matches
                this folder’s. Connect it as <span class="mono">origin</span>, keeping your files as
                they are.
              {:else}
                Run <span class="mono">git init</span> and connect a repository on GitHub, GitLab or
                elsewhere as <span class="mono">origin</span>, keeping your files as they are.
              {/if}
            </span>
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
      {:else}
        <div class="body">
          <p class="hint">
            <span class="mono" title={folder}>{folderName}</span> becomes a copy of the remote repository,
            on its default branch. Your files stay exactly as they are: anything that differs from the
            remote shows as a change, to commit or discard.
          </p>
          {#if suggestion && pickedKey !== suggestion.key}
            <button class="suggestion" onclick={() => pick(suggestion)} disabled={busy}>
              Suggested: <span class="mono">{suggestion.repo.fullName}</span>
              <span class="why">— its name matches this folder’s</span>
            </button>
          {/if}
          <RemoteRepoPicker {pickedKey} onpick={pick} disabled={busy} autofocus />
          <label class="field">
            <span class="field-label">Repository URL</span>
            <!-- svelte-ignore a11y_autofocus -->
            <input
              autofocus={!listed.length}
              class="input"
              placeholder="https://… or git@…"
              spellcheck="false"
              autocomplete="off"
              bind:value={url}
              disabled={busy}
              oninput={() => (pickedKey = null)}
            />
          </label>
          {#if urlProblem}
            <p class="problem" role="alert">{urlProblem}</p>
          {/if}
        </div>
        <footer class="dialog-footer">
          <ActionButton size="md" onclick={() => (step = 'choose')} disabled={busy}
            >Back</ActionButton
          >
          <span class="grow"></span>
          <ActionButton size="md" onclick={cancel} disabled={busy}>Cancel</ActionButton>
          <ActionButton size="md" variant="primary" onclick={link} disabled={!canLink}>
            {#if busy}<Spinner size={12} /> Linking…{:else}Link{/if}
          </ActionButton>
        </footer>
      {/if}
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
  /* The ↵ Modal puts on the main choice: in its top-right corner, not
     stretched across a row of its own. */
  .choice {
    position: relative;
  }
  .choice:global([data-modal-key]) {
    padding-right: calc(var(--spacing-3) + 32px);
  }
  .choice:global([data-modal-key])::after {
    position: absolute;
    top: var(--spacing-3);
    right: var(--spacing-3);
    margin-left: 0;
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

  .dialog.wide {
    width: min(560px, 92vw);
    max-height: 90vh;
  }
  .wide .body {
    overflow-y: auto;
    min-height: 0;
  }
  .suggestion {
    align-self: flex-start;
    padding: var(--spacing-1) var(--spacing-3);
    border: 1px solid var(--color-accent);
    border-radius: var(--radius-md);
    background: var(--color-accent-subtle);
    color: var(--color-text-primary);
    font-size: var(--font-size-sm);
    text-align: left;
  }
  .suggestion .why {
    color: var(--color-text-muted);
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
  .problem {
    font-size: var(--font-size-xs);
    color: var(--color-danger, #e5534b);
  }
  .grow {
    flex: 1;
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
