<!--
  MoveCommitsDialog — moves unpushed commits off the current branch, onto a
  new branch (started where they began) or an existing one (Changes ›
  Committed › Move…). Every commit not on the remote yet is listed; tick the
  ones to move. Nothing changes if it would conflict or overwrite uncommitted
  changes: the reason shows here and the dialog stays open.
-->
<script lang="ts">
  import Modal from '$lib/components/Modal.svelte';
  import Checkbox from '$lib/components/ui/Checkbox.svelte';
  import SegmentedControl from '$lib/components/ui/SegmentedControl.svelte';
  import Select from '$lib/components/ui/Select.svelte';
  import type { RepoStore } from '$lib/stores/repo.svelte';
  import type { MovedCommits } from '$lib/commands/advanced';
  import { plural } from '$lib/util/wording';
  import { shortTime } from '$lib/util/time';

  interface Props {
    repo: RepoStore;
    /** The commits ticked to begin with. */
    initial: string[];
    onclose: () => void;
    ondone: (_result: MovedCommits) => void;
  }

  const { repo, initial, onclose, ondone }: Props = $props();

  const current = $derived(repo.status?.branch ?? 'this branch');
  // svelte-ignore state_referenced_locally
  let ticked = $state(new Set(initial));
  const chosen = $derived(repo.unpushed.filter((c) => ticked.has(c.oid)));

  function toggle(oid: string, on: boolean) {
    const next = new Set(ticked);
    if (on) next.add(oid);
    else next.delete(oid);
    ticked = next;
  }

  /** Local branches it could go to: not this one, nor one checked out in
   *  another worktree. */
  const options = $derived.by(() => {
    const elsewhere = new Set(
      (repo.branchStats ?? []).filter((b) => b.checkedOutAt && !b.isHead).map((b) => b.name),
    );
    return repo.branches
      .filter((b) => !b.isRemote && !b.isHead && !elsewhere.has(b.shorthand))
      .map((b) => ({ value: b.shorthand, label: b.shorthand }));
  });

  let mode = $state<'new' | 'existing'>('new');
  let newName = $state('');
  let existing = $state('');
  let busy = $state(false);
  let error = $state<string | null>(null);

  const target = $derived(mode === 'new' ? newName.trim() : existing);
  const canMove = $derived(chosen.length > 0 && !!target && !busy);

  async function move() {
    if (!canMove) return;
    busy = true;
    error = null;
    // Oldest last in the list; the backend orders them itself.
    const result = await repo.moveCommits(
      chosen.map((c) => c.oid),
      target,
      mode === 'new',
    );
    busy = false;
    if (result) {
      ondone(result);
      return;
    }
    // Shown here rather than over the page behind.
    error = repo.error;
    repo.error = null;
  }
</script>

<Modal label="Move commits to another branch" onbackdropclick={onclose}>
  <div class="card">
    <div class="title">Move commits to another branch</div>
    <div class="body">
      <p class="message">
        They come off {current} and go onto the branch you pick. Only commits that aren't pushed yet can
        be moved.
      </p>
      <ul class="list" aria-label="Commits to move">
        {#each repo.unpushed as c (c.oid)}
          <li>
            <Checkbox
              size="sm"
              checked={ticked.has(c.oid)}
              aria-label="Move {c.summary}"
              onchange={(on) => toggle(c.oid, on)}
            />
            <span class="summary">{c.summary}</span>
            <span class="sha mono">{c.shortOid}</span>
            <span class="when">{shortTime(c.timestamp)}</span>
          </li>
        {/each}
      </ul>

      <div class="field">
        <span class="label">Move to</span>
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
          <span class="hint">Starts from where the oldest of them began.</span>
        {:else if options.length}
          <Select
            {options}
            value={existing}
            searchable
            mono
            placeholder="Pick a branch"
            onchange={(v) => (existing = v)}
          />
        {:else}
          <span class="hint">There's no other branch here yet. Make a new one instead.</span>
        {/if}
      </div>

      {#if error}
        <p class="error" role="alert">{error}</p>
      {/if}
    </div>
    <div class="footer">
      <button class="btn" onclick={onclose}>Cancel</button>
      <button class="btn primary" data-modal-confirm disabled={!canMove} onclick={move}>
        {busy ? 'Moving…' : chosen.length ? `Move ${plural(chosen.length, 'commit')}` : 'Move'}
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
    gap: var(--spacing-3);
  }
  .message,
  .hint {
    margin: 0;
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
    line-height: var(--line-height-normal);
  }
  .hint {
    color: var(--color-text-tertiary);
  }
  .list {
    list-style: none;
    margin: 0;
    padding: var(--spacing-1) 0;
    max-height: 240px;
    overflow: auto;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-md);
    background: var(--color-bg-secondary);
  }
  .list li {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    padding: 4px var(--spacing-3);
    font-size: var(--font-size-sm);
  }
  .summary {
    flex: 1;
    min-width: 0;
    color: var(--color-text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .sha,
  .when {
    flex: none;
    color: var(--color-text-tertiary);
    font-size: var(--font-size-xs);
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
  .field :global(.select) {
    width: 100%;
  }
  .label {
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
    color: var(--color-text-primary);
  }
  .input {
    width: 100%;
    height: 28px;
    padding: 0 var(--spacing-2);
    border-radius: var(--radius-md);
    border: 1px solid var(--color-border-strong);
    background: var(--color-bg-primary);
    color: var(--color-text-primary);
    font-size: var(--font-size-sm);
  }
  .input:focus {
    outline: none;
    border-color: var(--color-accent);
  }
  .mono {
    font-family: var(--font-family-mono);
  }
  .error {
    margin: 0;
    padding: var(--spacing-2) var(--spacing-3);
    font-size: var(--font-size-sm);
    line-height: var(--line-height-normal);
    color: var(--color-text-primary);
    background: var(--color-danger-subtle);
    border: 1px solid var(--color-danger);
    border-radius: var(--radius-md);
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
  .btn.primary:hover {
    opacity: 0.88;
  }
  .btn:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }
</style>
