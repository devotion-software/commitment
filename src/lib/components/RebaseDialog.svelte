<script lang="ts">
  import type { RepoStore } from '$lib/stores/repo.svelte';
  import type { RebaseAction, RebaseTodo } from '$lib/types';
  import { rebaseTodo } from '$lib/commands/advanced';
  import Modal from '$lib/components/Modal.svelte';
  import Select from '$lib/components/ui/Select.svelte';
  import Spinner from '$lib/components/ui/Spinner.svelte';
  import ErrorMessage from '$lib/components/ErrorMessage.svelte';
  import ArrowIcon from '$lib/components/icons/ArrowIcon.svelte';
  import { useToast } from '$lib/stores/toast.svelte';
  import { plural } from '$lib/util/wording';
  import { rebasedToast } from '$lib/util/afterRebase';

  let {
    repo,
    base = $bindable(null),
    onto = null,
    onrebased,
  }: {
    repo: RepoStore;
    /** A commit id, or a branch ref (`refs/heads/main`) to rebase onto. */
    base: string | null;
    /** Rebasing onto a branch: its name, for the title and the toast. */
    onto?: string | null;
    /** After a rebase succeeds. */
    onrebased?: () => void;
  } = $props();

  const toast = useToast();
  const current = $derived(repo.status?.branch ?? 'this branch');
  const title = $derived(onto ? `Rebase ${current} onto ${onto}` : 'Interactive rebase');

  interface Row {
    oid: string;
    shortOid: string;
    summary: string;
    action: RebaseAction;
    message: string;
  }

  let rows = $state<Row[]>([]);
  let loading = $state(false);
  let error = $state<string | null>(null);

  const actions: RebaseAction[] = ['pick', 'reword', 'squash', 'fixup', 'drop'];

  // Load the todo list whenever a base commit is chosen.
  $effect(() => {
    const b = base;
    if (!b) {
      rows = [];
      return;
    }
    loading = true;
    error = null;
    rebaseTodo(repo.path, b)
      .then((commits) => {
        rows = commits.map((c) => ({
          oid: c.oid,
          shortOid: c.shortOid,
          summary: c.summary,
          action: 'pick' as RebaseAction,
          message: c.summary,
        }));
      })
      .catch((e) => {
        error = e?.message ?? String(e);
      })
      .finally(() => {
        loading = false;
      });
  });

  function move(i: number, delta: number) {
    const j = i + delta;
    if (j < 0 || j >= rows.length) return;
    const next = [...rows];
    [next[i], next[j]] = [next[j], next[i]];
    rows = next;
  }

  function close() {
    base = null;
    rows = [];
    error = null;
  }

  async function run() {
    if (!base) return;
    const todos: RebaseTodo[] = rows.map((r) => ({
      oid: r.oid,
      action: r.action,
      message: r.action === 'reword' || r.action === 'squash' ? r.message : null,
    }));
    try {
      const before = await repo.undoPoint();
      const result = await repo.runRebase(base, todos);
      if (result.paused) {
        const p = result.paused;
        toast.addToast(
          `Rebase paused on ${p.commit} “${p.summary}” (step ${p.step} of ${p.steps}): it conflicts. Resolve the files, then Continue — or Abort to put ${p.branch} back.`,
          'warning',
          9000,
        );
        close();
        return;
      }
      const kept = rows.filter((r) => r.action !== 'drop').length;
      rebasedToast(
        toast,
        repo,
        onto
          ? `Rebased ${current} onto ${onto}: ${plural(kept, 'commit')} replayed.`
          : `Rebased ${current}.`,
        before,
      );
      onrebased?.();
      close();
    } catch (e) {
      error = (e as { message?: string })?.message ?? String(e);
    }
  }
</script>

<svelte:window onkeydown={(e) => base && e.key === 'Escape' && close()} />

{#if base}
  <Modal label="Interactive rebase" onbackdropclick={close}>
    <div
      class="dialog"
      role="dialog"
      tabindex="-1"
      aria-label={title}
      onclick={(e) => e.stopPropagation()}
      onkeydown={() => {}}
    >
      <header class="dialog-header">
        <h2>{title}</h2>
        {#if !onto}<span class="onto mono">onto {base.slice(0, 7)}</span>{/if}
      </header>
      {#if onto && !loading && rows.length}
        <p class="explain">
          Replays the {plural(rows.length, 'commit')} on {current} that {onto} doesn't have on top of
          {onto}, as if you'd started {current} from there. Reorder, reword, squash or drop them first
          if you like. If a commit conflicts, the rebase pauses so you can resolve it.
        </p>
      {/if}

      {#if error}<div class="error-wrap"><ErrorMessage message={error} /></div>{/if}

      {#if loading}
        <div class="loading"><Spinner size={16} /> Loading commits…</div>
      {:else if rows.length === 0}
        <div class="loading">
          {onto ? `${current} has no commits that ${onto} doesn't have.` : 'No commits to rebase.'}
        </div>
      {:else}
        <ul class="todo">
          {#each rows as row, i (row.oid)}
            <li class="todo-row" class:drop={row.action === 'drop'}>
              <span class="reorder">
                <button aria-label="Move up" disabled={i === 0} onclick={() => move(i, -1)}>
                  <ArrowIcon direction="up" width={11} height={11} />
                </button>
                <button
                  aria-label="Move down"
                  disabled={i === rows.length - 1}
                  onclick={() => move(i, 1)}
                >
                  <ArrowIcon direction="down" width={11} height={11} />
                </button>
              </span>
              <Select
                size="xs"
                value={row.action}
                onchange={(v) => (row.action = v as RebaseAction)}
                options={actions.map((a) => ({ value: a, label: a }))}
                aria-label="Action for {row.shortOid}"
              />
              <span class="short mono">{row.shortOid}</span>
              {#if row.action === 'reword' || row.action === 'squash'}
                <input class="msg" bind:value={row.message} placeholder="message" />
              {:else}
                <span class="summary">{row.summary}</span>
              {/if}
            </li>
          {/each}
        </ul>
      {/if}

      <footer class="dialog-footer">
        <button class="ghost" onclick={close}>Cancel</button>
        <button class="primary" disabled={rows.length === 0 || repo.busy} onclick={run}>
          {onto ? 'Rebase' : 'Start rebase'}
        </button>
      </footer>
    </div>
  </Modal>
{/if}

<style>
  .dialog {
    width: min(760px, 92vw);
    max-height: 80vh;
    display: flex;
    flex-direction: column;
    background: var(--color-bg-overlay);
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-overlay);
    overflow: hidden;
  }
  .dialog-header {
    display: flex;
    align-items: baseline;
    gap: var(--spacing-3);
    padding: var(--spacing-3) var(--spacing-4);
    border-bottom: 1px solid var(--color-border);
  }
  .dialog-header h2 {
    font-size: var(--font-size-lg);
  }
  .explain {
    margin: 0;
    padding: var(--spacing-3) var(--spacing-4) 0;
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
  }
  .onto {
    color: var(--color-text-muted);
    font-size: var(--font-size-sm);
  }
  .error-wrap {
    padding: var(--spacing-2) var(--spacing-4);
  }
  .loading {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: var(--spacing-2);
    padding: var(--spacing-6);
    color: var(--color-text-muted);
  }
  .todo {
    list-style: none;
    overflow-y: auto;
    padding: var(--spacing-2);
  }
  .todo-row {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    padding: var(--spacing-1);
    border-radius: var(--radius-sm);
  }
  .todo-row.drop {
    opacity: 0.5;
    text-decoration: line-through;
  }
  .reorder {
    display: flex;
    flex-direction: column;
  }
  .reorder button {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 18px;
    height: 12px;
    color: var(--color-text-muted);
  }
  .reorder button:disabled {
    opacity: 0.3;
  }
  .short {
    color: var(--color-text-muted);
    font-size: var(--font-size-xs);
  }
  .summary {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-sm);
  }
  .msg {
    flex: 1;
    padding: 1px var(--spacing-2);
    border: 1px solid var(--color-accent);
    border-radius: var(--radius-sm);
    background: var(--color-bg-primary);
    -webkit-user-select: text;
    user-select: text;
    font-size: var(--font-size-sm);
  }
  .dialog-footer {
    display: flex;
    justify-content: flex-end;
    gap: var(--spacing-2);
    padding: var(--spacing-3) var(--spacing-4);
    border-top: 1px solid var(--color-border);
  }
  .ghost {
    padding: var(--spacing-1) var(--spacing-4);
    border-radius: var(--radius-md);
    color: var(--color-text-secondary);
  }
  .ghost:hover {
    background: var(--color-bg-hover);
  }
  .primary {
    padding: var(--spacing-1) var(--spacing-4);
    background: var(--color-accent);
    color: var(--color-text-on-accent);
    border-radius: var(--radius-md);
    font-weight: var(--font-weight-medium);
  }
  .primary:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }
  .mono {
    font-family: var(--font-family-mono);
  }
</style>
