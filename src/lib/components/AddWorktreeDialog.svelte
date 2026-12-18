<!--
  AddWorktreeDialog — check a branch out in its own folder, so you can work on
  two branches at once without stashing or switching.

  A new branch (started from the current one) or an existing one — including
  a teammate's, which gets a local copy. The folder defaults to beside the
  repository, named after it and the branch; Browse… picks where it goes.
-->
<script lang="ts">
  import { describeError } from '$lib/errors';
  import { onMount, untrack } from 'svelte';
  import Modal from '$lib/components/Modal.svelte';
  import SegmentedControl from '$lib/components/ui/SegmentedControl.svelte';
  import Select from '$lib/components/ui/Select.svelte';
  import type { RepoStore } from '$lib/stores/repo.svelte';
  import type { WorktreeInfo } from '$lib/types';

  interface Props {
    repo: RepoStore;
    /** Start on this existing branch (local, or `origin/x`). */
    branch?: string;
    onadded?: (_info: WorktreeInfo) => void;
    onclose: () => void;
  }

  const { repo, branch: initialBranch, onadded, onclose }: Props = $props();

  // svelte-ignore state_referenced_locally
  let mode = $state<'new' | 'existing'>(initialBranch ? 'existing' : 'new');
  let newName = $state('');
  // svelte-ignore state_referenced_locally
  let existing = $state(initialBranch ?? '');
  let folder = $state('');
  /** The folder was typed or picked, so stop suggesting one. */
  let folderTouched = $state(false);
  let busy = $state(false);
  let error = $state<string | null>(null);

  onMount(() => {
    if (repo.branchStats === null) void repo.loadBranchStats();
  });

  /** Branches a worktree can take: not checked out anywhere yet. */
  const local = $derived(
    (repo.branchStats ?? []).filter((b) => !b.remoteOnly && !b.isHead && !b.checkedOutAt),
  );
  const remote = $derived((repo.branchStats ?? []).filter((b) => b.remoteOnly));
  const options = $derived([
    ...(local.length
      ? [
          {
            group: 'On this computer',
            options: local.map((b) => ({ value: b.name, label: b.name })),
          },
        ]
      : []),
    ...(remote.length
      ? [
          {
            group: "Teammates' (makes a local copy)",
            options: remote.map((b) => ({ value: b.name, label: b.name })),
          },
        ]
      : []),
  ]);

  const branch = $derived(
    mode === 'new'
      ? newName.trim()
      : existing.includes('/') && remote.some((b) => b.name === existing)
        ? existing.slice(existing.indexOf('/') + 1)
        : existing,
  );

  /** The main checkout, which new worktrees sit beside. */
  const mainDir = $derived(repo.worktrees.find((w) => w.main)?.path ?? repo.path);
  const sep = $derived(mainDir.includes('\\') && !mainDir.includes('/') ? '\\' : '/');
  const parentOf = (p: string) => p.replace(/[\\/]+$/, '').replace(/[\\/][^\\/]*$/, '');
  const leafOf = (p: string) =>
    p
      .replace(/[\\/]+$/, '')
      .split(/[\\/]/)
      .pop() ?? '';
  const leaf = $derived(
    `${leafOf(mainDir)}-${(branch.split('/').pop() || 'worktree').replace(/[^\w.-]+/g, '-')}`,
  );

  $effect(() => {
    const suggestion = `${parentOf(mainDir)}${sep}${leaf}`;
    if (!untrack(() => folderTouched)) folder = suggestion;
  });

  async function browse() {
    try {
      const { open } = await import('@tauri-apps/plugin-dialog');
      const picked = await open({
        directory: true,
        multiple: false,
        title: 'Where should the worktree go?',
        defaultPath: parentOf(mainDir),
      });
      if (typeof picked === 'string') {
        folder = `${picked.replace(/[\\/]+$/, '')}${sep}${leaf}`;
        folderTouched = true;
      }
    } catch {
      // No dialog (tests): type the path instead.
    }
  }

  const canAdd = $derived(!!branch && !!folder.trim() && !busy);

  async function add() {
    if (!canAdd) return;
    busy = true;
    error = null;
    try {
      const info = await repo.addWorktree(
        folder.trim(),
        mode === 'new' ? newName.trim() : existing,
        mode === 'new',
      );
      onadded?.(info);
      onclose();
    } catch (e) {
      error = describeError(e).message;
    } finally {
      busy = false;
    }
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      onclose();
    } else if (e.key === 'Enter' && !(e.target instanceof HTMLButtonElement)) {
      // Leave Enter to an open dropdown.
      if ((e.target as Element | null)?.closest?.('.select, [role="listbox"]')) return;
      e.preventDefault();
      void add();
    }
  }
</script>

<svelte:window {onkeydown} />

<Modal label="Add worktree" onbackdropclick={onclose}>
  <div class="card">
    <div class="title">Add worktree</div>
    <div class="body">
      <p class="lead">
        Checks a branch out in its own folder, so you can work on it alongside {repo.status
          ?.branch ?? 'this one'} — no stashing or switching.
      </p>

      <div class="field">
        <span class="label">Branch</span>
        <SegmentedControl
          options={[
            { value: 'new', label: 'New branch' },
            { value: 'existing', label: 'Existing branch' },
          ]}
          value={mode}
          onchange={(v) => (mode = v as 'new' | 'existing')}
        />
        {#if mode === 'new'}
          <!-- svelte-ignore a11y_autofocus -->
          <input
            class="input mono"
            aria-label="New branch name"
            placeholder="feature/my-change"
            autocomplete="off"
            spellcheck="false"
            autofocus
            bind:value={newName}
          />
          <span class="hint">Starts from {repo.status?.branch ?? 'the current commit'}.</span>
        {:else if options.length}
          <Select
            {options}
            value={existing}
            searchable
            mono
            placeholder="Pick a branch"
            onchange={(v) => (existing = v)}
          />
          <span class="hint">
            Branches already checked out (here or in another worktree) aren't listed: git keeps each
            branch in one place.
          </span>
        {:else}
          <span class="hint">
            {repo.branchStats === null
              ? 'Loading branches…'
              : 'Every branch is already checked out somewhere. Make a new one instead.'}
          </span>
        {/if}
      </div>

      <label class="field">
        <span class="label">Folder</span>
        <span class="row">
          <input
            class="input mono"
            aria-label="Worktree folder"
            autocomplete="off"
            spellcheck="false"
            value={folder}
            oninput={(e) => {
              folder = e.currentTarget.value;
              folderTouched = true;
            }}
          />
          <button class="btn" type="button" onclick={browse}>Browse…</button>
        </span>
        <span class="hint">A new, empty folder. It's made for you.</span>
      </label>

      {#if error}<p class="error" role="alert">{error}</p>{/if}
    </div>
    <div class="footer">
      <button class="btn" onclick={onclose}>Cancel</button>
      <button class="btn primary" disabled={!canAdd} onclick={add}>
        {busy ? 'Adding…' : 'Add worktree'}
      </button>
    </div>
  </div>
</Modal>

<style>
  .card {
    background: var(--color-bg-overlay);
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-overlay);
    width: 520px;
    max-width: 92vw;
    overflow: hidden;
  }
  .title {
    padding: var(--spacing-4) var(--spacing-4) var(--spacing-3);
    font-size: var(--font-size-md);
    font-weight: var(--font-weight-semibold);
    color: var(--color-text-primary);
    border-bottom: 1px solid var(--color-border);
  }
  .body {
    padding: var(--spacing-4);
    display: flex;
    flex-direction: column;
    gap: var(--spacing-4);
  }
  .lead {
    margin: 0;
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
    line-height: var(--line-height-normal);
  }
  .field {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: var(--spacing-2);
  }
  .field > :global(*) {
    max-width: 100%;
  }
  .label {
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
    color: var(--color-text-primary);
  }
  .row {
    display: flex;
    gap: var(--spacing-2);
    width: 100%;
  }
  .input {
    flex: 1;
    width: 100%;
    min-width: 0;
    height: 28px;
    padding: 0 var(--spacing-2);
    border-radius: var(--radius-md);
    border: 1px solid var(--color-border-strong);
    background: var(--color-bg-primary);
    color: var(--color-text-primary);
    font-size: var(--font-size-sm);
    box-sizing: border-box;
  }
  .input:focus {
    outline: none;
    border-color: var(--color-accent);
  }
  .field :global(.select) {
    width: 100%;
  }
  .mono {
    font-family: var(--font-family-mono);
  }
  .hint {
    font-size: var(--font-size-xs);
    color: var(--color-text-tertiary);
    line-height: var(--line-height-normal);
  }
  .error {
    margin: 0;
    font-size: var(--font-size-sm);
    color: var(--color-danger);
  }
  .footer {
    padding: var(--spacing-3) var(--spacing-4);
    border-top: 1px solid var(--color-border);
    display: flex;
    gap: var(--spacing-2);
    justify-content: flex-end;
  }
  .btn {
    height: 28px;
    padding: 0 14px;
    border-radius: var(--radius-md);
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
    font-family: var(--font-family-ui);
    cursor: pointer;
    border: 1px solid var(--color-border);
    background: var(--color-bg-secondary);
    color: var(--color-text-secondary);
    white-space: nowrap;
  }
  .btn:hover {
    border-color: var(--color-border-strong);
    color: var(--color-text-primary);
    background: var(--color-bg-hover);
  }
  .btn.primary {
    background: var(--color-accent);
    border-color: var(--color-accent);
    color: white;
  }
  .btn:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }
</style>
