<script lang="ts">
  import type { RepoStore } from '$lib/stores/repo.svelte';
  import type { RebaseAction, RebaseTodo } from '$lib/types';
  import { rebaseTodo } from '$lib/commands/advanced';

  let { repo, base = $bindable(null) }: { repo: RepoStore; base: string | null } = $props();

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
      await repo.runRebase(base, todos);
      close();
    } catch (e) {
      error = (e as { message?: string })?.message ?? String(e);
    }
  }
</script>

{#if base}
  <div
    class="overlay"
    role="button"
    tabindex="-1"
    aria-label="Close rebase dialog"
    onclick={close}
    onkeydown={(e) => e.key === 'Escape' && close()}
  >
    <div
      class="dialog"
      role="dialog"
      tabindex="-1"
      aria-label="Interactive rebase"
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => e.stopPropagation()}
    >
      <header class="dialog-header">
        <h2>Interactive rebase</h2>
        <span class="onto mono">onto {base.slice(0, 7)}</span>
      </header>

      {#if error}<div class="error">{error}</div>{/if}

      {#if loading}
        <div class="loading">Loading commits…</div>
      {:else if rows.length === 0}
        <div class="loading">No commits to rebase.</div>
      {:else}
        <ul class="todo">
          {#each rows as row, i (row.oid)}
            <li class="todo-row" class:drop={row.action === 'drop'}>
              <span class="reorder">
                <button aria-label="Move up" disabled={i === 0} onclick={() => move(i, -1)}
                  >↑</button
                >
                <button
                  aria-label="Move down"
                  disabled={i === rows.length - 1}
                  onclick={() => move(i, 1)}>↓</button
                >
              </span>
              <select bind:value={row.action} aria-label="Action for {row.shortOid}">
                {#each actions as a (a)}
                  <option value={a}>{a}</option>
                {/each}
              </select>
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
          Start rebase
        </button>
      </footer>
    </div>
  </div>
{/if}

<style>
  .overlay {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.35);
    display: flex;
    justify-content: center;
    align-items: flex-start;
    padding-top: 8vh;
    z-index: 1000;
  }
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
  .onto {
    color: var(--color-text-muted);
    font-size: var(--font-size-sm);
  }
  .error {
    padding: var(--spacing-2) var(--spacing-4);
    background: var(--color-danger-subtle);
    color: var(--color-danger);
    font-size: var(--font-size-sm);
  }
  .loading {
    padding: var(--spacing-6);
    color: var(--color-text-muted);
    text-align: center;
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
    width: 18px;
    height: 12px;
    line-height: 1;
    color: var(--color-text-muted);
    font-size: 10px;
  }
  .reorder button:disabled {
    opacity: 0.3;
  }
  select {
    padding: 1px var(--spacing-1);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-sm);
    background: var(--color-bg-primary);
    font-size: var(--font-size-xs);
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
