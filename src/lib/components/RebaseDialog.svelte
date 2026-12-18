<script lang="ts">
  import { describeError } from '$lib/errors';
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
  import { handleListKeydown, focusListItem } from '$lib/util/listNav';
  import { tick } from 'svelte';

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

  /** Each action in plain words, with the key that picks it. */
  const ACTIONS: { value: RebaseAction; label: string; key: string; hint: string }[] = [
    { value: 'pick', label: 'Keep', key: 'k', hint: 'Replay it as it is' },
    {
      value: 'reword',
      label: 'Keep, new message',
      key: 'r',
      hint: 'Replay it with a message you write',
    },
    {
      value: 'edit',
      label: 'Stop to edit',
      key: 'e',
      hint: 'Pause with its changes in your files, to change them; Continue goes on',
    },
    {
      value: 'squash',
      label: 'Merge into previous',
      key: 's',
      hint: 'Fold it into the commit above, keeping both messages',
    },
    {
      value: 'fixup',
      label: 'Merge into previous, drop message',
      key: 'f',
      hint: 'Fold it into the commit above, keeping that one’s message',
    },
    { value: 'drop', label: 'Drop', key: 'd', hint: 'Leave it out' },
  ];
  const byKey = new Map(ACTIONS.map((a) => [a.key, a.value]));
  byKey.set('p', 'pick');

  // ── Keyboard: ↑/↓ pick a commit, ⌥↑/⌥↓ move it, a letter sets its action.
  let listEl = $state<HTMLUListElement>();
  let cursor = $state(0);
  const cursorClamped = $derived(Math.min(cursor, Math.max(0, rows.length - 1)));

  async function focusRow(i: number) {
    cursor = i;
    await tick();
    focusListItem(listEl, i);
  }

  async function setAction(i: number, action: RebaseAction) {
    rows[i].action = action;
    if (action === 'reword' || action === 'squash') {
      await tick();
      listEl?.querySelector<HTMLInputElement>(`[data-nav-index="${i}"] input.msg`)?.focus();
    }
  }

  function onListKeydown(e: KeyboardEvent) {
    if ((e.target as HTMLElement).closest('input, textarea, [role="combobox"], button')) return;
    const i = cursorClamped;
    if (e.altKey && (e.key === 'ArrowUp' || e.key === 'ArrowDown')) {
      e.preventDefault();
      const j = i + (e.key === 'ArrowUp' ? -1 : 1);
      if (j < 0 || j >= rows.length) return;
      move(i, j - i);
      void focusRow(j);
      return;
    }
    const action = !e.metaKey && !e.ctrlKey && !e.altKey ? byKey.get(e.key.toLowerCase()) : null;
    if (action && rows[i]) {
      e.preventDefault();
      void setAction(i, action);
      return;
    }
    handleListKeydown(e, {
      count: rows.length,
      index: i,
      select: (n) => void focusRow(n),
    });
  }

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
        cursor = 0;
        rows = commits.map((c) => ({
          oid: c.oid,
          shortOid: c.shortOid,
          summary: c.summary,
          action: 'pick' as RebaseAction,
          message: c.summary,
        }));
      })
      .catch((e) => {
        error = describeError(e).message;
      })
      .finally(async () => {
        loading = false;
        // Keys go to the list from the start.
        await tick();
        focusListItem(listEl, 0);
      });
  });

  function move(i: number, delta: number) {
    const j = i + delta;
    if (j < 0 || j >= rows.length) return;
    const next = [...rows];
    [next[i], next[j]] = [next[j], next[i]];
    rows = next;
  }

  /** Put the commit at `from` at `to` (the others shift up or down). */
  function moveTo(from: number, to: number) {
    if (from === to || from < 0 || to < 0 || from >= rows.length || to >= rows.length) return;
    const next = [...rows];
    const [row] = next.splice(from, 1);
    next.splice(to, 0, row);
    rows = next;
    cursor = to;
  }

  // ── Drag a commit to reorder ─────────────────────────────────────────────
  const COMMIT_TYPE = 'application/x-commitment-rebase-row';
  let dragFrom = $state<number | null>(null);
  /** Where the dragged commit would land, and on which side of that row. */
  let dropAt = $state<{ i: number; after: boolean } | null>(null);

  function onRowDragStart(e: DragEvent, i: number) {
    if (!e.dataTransfer) return;
    e.dataTransfer.setData(COMMIT_TYPE, String(i));
    e.dataTransfer.effectAllowed = 'move';
    dragFrom = i;
  }
  function onRowDragOver(e: DragEvent, i: number) {
    if (dragFrom === null || !e.dataTransfer?.types.includes(COMMIT_TYPE)) return;
    e.preventDefault();
    e.dataTransfer.dropEffect = 'move';
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    dropAt = { i, after: e.clientY > r.top + r.height / 2 };
  }
  function onRowDrop(e: DragEvent) {
    e.preventDefault();
    const from = dragFrom;
    const at = dropAt;
    dragFrom = null;
    dropAt = null;
    if (from === null || !at) return;
    // The slot before or after row `at.i`, counted once the row is lifted out.
    let to = at.i + (at.after ? 1 : 0);
    if (to > from) to -= 1;
    moveTo(from, to);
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
      if (result.paused?.editing) {
        const p = result.paused;
        toast.addToast(
          `Stopped to edit ${p.commit} “${p.summary}” (step ${p.step} of ${p.steps}): its changes are in your files. Change what you like, then Continue.`,
          'info',
          9000,
        );
        close();
        return;
      }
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
      error = describeError(e).message;
    }
  }
</script>

<svelte:window
  onkeydown={(e) => {
    if (!base) return;
    if (e.key === 'Escape') close();
    // ⌘↩ starts it from anywhere in the dialog, a message box included.
    else if (e.key === 'Enter' && (e.metaKey || e.ctrlKey) && rows.length && !repo.busy) {
      e.preventDefault();
      void run();
    }
  }}
/>

{#if base}
  <Modal label={title} onbackdropclick={close}>
    <!-- The Modal is the dialog (named above); this is its panel. -->
    <div
      class="dialog"
      role="presentation"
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
        <ul
          class="todo"
          role="listbox"
          aria-label="Commits to replay, oldest first"
          bind:this={listEl}
          onkeydown={onListKeydown}
        >
          {#each rows as row, i (row.oid)}
            <li
              class="todo-row"
              class:drop={row.action === 'drop'}
              class:cursor={cursorClamped === i}
              role="option"
              aria-selected={cursorClamped === i}
              aria-label="{row.shortOid} {row.summary}: {ACTIONS.find((a) => a.value === row.action)
                ?.label}"
              data-nav-index={i}
              tabindex={cursorClamped === i ? 0 : -1}
              onfocus={() => (cursor = i)}
              draggable="true"
              class:dragging={dragFrom === i}
              class:drop-before={dropAt?.i === i && !dropAt.after}
              class:drop-after={dropAt?.i === i && dropAt.after}
              ondragstart={(e) => onRowDragStart(e, i)}
              ondragover={(e) => onRowDragOver(e, i)}
              ondrop={onRowDrop}
              ondragend={() => ((dragFrom = null), (dropAt = null))}
            >
              <span class="reorder">
                <button
                  aria-label="Move up"
                  title="Move up (⌥↑), or drag the row"
                  tabindex="-1"
                  disabled={i === 0}
                  onclick={() => move(i, -1)}
                >
                  <ArrowIcon direction="up" width={11} height={11} />
                </button>
                <button
                  aria-label="Move down"
                  title="Move down (⌥↓)"
                  tabindex="-1"
                  disabled={i === rows.length - 1}
                  onclick={() => move(i, 1)}
                >
                  <ArrowIcon direction="down" width={11} height={11} />
                </button>
              </span>
              <span class="action-select">
                <Select
                  size="xs"
                  value={row.action}
                  onchange={(v) => void setAction(i, v as RebaseAction)}
                  options={ACTIONS.map((a) => ({
                    value: a.value,
                    label: `${a.label}  (${a.key})`,
                  }))}
                  aria-label="Action for {row.shortOid}"
                />
              </span>
              <span class="short mono">{row.shortOid}</span>
              {#if row.action === 'reword' || row.action === 'squash'}
                <input
                  class="msg"
                  bind:value={row.message}
                  placeholder="message"
                  aria-label="Message for {row.shortOid}"
                  onkeydown={(e) => {
                    if (e.key === 'Escape') {
                      e.stopPropagation();
                      void focusRow(i);
                    }
                  }}
                />
              {:else}
                <span class="summary">{row.summary}</span>
              {/if}
            </li>
          {/each}
        </ul>
        <p class="keys">
          ↑↓ pick a commit · ⌥↑↓ move it ·
          {#each ACTIONS as a, n (a.value)}<span title={a.hint}><kbd>{a.key}</kbd> {a.label}</span
            >{n < ACTIONS.length - 1 ? ' · ' : ''}{/each} · ⌘↩ start
        </p>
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
  .todo-row {
    outline: none;
  }
  .todo-row.cursor:focus-within,
  .todo-row.cursor:focus {
    background: var(--color-bg-selected, var(--color-bg-hover));
  }
  .action-select {
    flex: 0 0 auto;
    min-width: 210px;
  }
  .keys {
    margin: 0;
    padding: 0 var(--spacing-4) var(--spacing-2);
    color: var(--color-text-muted);
    font-size: var(--font-size-xs);
  }
  .keys kbd {
    font-family: var(--font-family-mono);
    padding: 0 3px;
    border: 1px solid var(--color-border);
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
  .todo-row[draggable='true'] {
    cursor: grab;
  }
  .todo-row.dragging {
    opacity: 0.5;
  }
  .todo-row.drop-before {
    box-shadow: inset 0 2px 0 var(--color-accent);
  }
  .todo-row.drop-after {
    box-shadow: inset 0 -2px 0 var(--color-accent);
  }
</style>
