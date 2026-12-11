<!--
  ReflogDialog — everywhere HEAD or a branch has pointed (git reflog), newest
  first: each step in plain words, its commit and when. Restore to here puts
  the branch back at that step (Undo on the notice goes forward again); Show
  opens the commit in History. ↑/↓ move, Enter restores, Esc closes.
-->
<script lang="ts">
  import { tick } from 'svelte';
  import type { RepoStore } from '$lib/stores/repo.svelte';
  import { reflog, type ReflogEntry } from '$lib/commands/git';
  import Modal from '$lib/components/Modal.svelte';
  import Select from '$lib/components/ui/Select.svelte';
  import Spinner from '$lib/components/ui/Spinner.svelte';
  import ActionButton from '$lib/components/ui/ActionButton.svelte';
  import ConfirmDialog from '$lib/components/ui/ConfirmDialog.svelte';
  import CloseIcon from '$lib/components/icons/CloseIcon.svelte';
  import { relTime, timeTip } from '$lib/util/time';
  import { handleListKeydown, focusListItem } from '$lib/util/listNav';
  import { describeError } from '$lib/errors';
  import { describeStep } from '$lib/util/reflog';
  import { useToast } from '$lib/stores/toast.svelte';
  import { UNDO_MS, undoAction } from '$lib/util/undoNotice';

  let { repo }: { repo: RepoStore } = $props();
  const toast = useToast();

  let entries = $state.raw<ReflogEntry[]>([]);
  let error = $state<string | null>(null);
  let loading = $state(false);
  let cursor = $state(0);
  let listEl = $state<HTMLElement>();
  let confirming = $state<ReflogEntry | null>(null);
  let reloads = $state(0);

  const name = $derived(repo.reflogOpen);
  /** Restoring this one moves the files too (it's what's checked out). */
  const checkedOut = $derived(name === 'HEAD' || (name !== null && name === repo.status?.branch));
  const options = $derived([
    { value: 'HEAD', label: 'HEAD (everything checked out)' },
    ...(repo.branches ?? [])
      .filter((b) => !b.isRemote)
      .map((b) => ({ value: b.name, label: b.name })),
  ]);

  $effect(() => {
    const n = name;
    void reloads;
    error = null;
    cursor = 0;
    if (!n) {
      entries = [];
      return;
    }
    loading = true;
    let stale = false;
    reflog(repo.path, n)
      .then(async (r) => {
        if (stale) return;
        entries = r;
        loading = false;
        await tick();
        focusListItem(listEl, 0);
      })
      .catch((e) => {
        if (!stale) {
          entries = [];
          error = describeError(e).message;
          loading = false;
        }
      });
    return () => {
      stale = true;
    };
  });

  function close() {
    confirming = null;
    repo.reflogOpen = null;
  }

  async function show(e: ReflogEntry) {
    close();
    await repo.history.revealCommit(e.oid);
  }

  async function restore(e: ReflogEntry) {
    confirming = null;
    const n = name;
    const now = entries[0]?.oid;
    if (!n || !now) return;
    const target = n === 'HEAD' ? 'HEAD' : n;
    try {
      await repo.restoreRef(n, e.oid, false);
    } catch {
      return; // Shown by the store.
    }
    toast.addToast(
      `${target} is back at ${e.oid.slice(0, 7)} (${describeStep(e)}).`,
      'success',
      UNDO_MS,
      undoAction(toast, () => repo.restoreRef(n, now, false), `${target} is back where it was.`),
    );
    reloads += 1;
  }

  function onKeydown(ev: KeyboardEvent) {
    if (confirming) return;
    handleListKeydown(ev, {
      count: entries.length,
      index: cursor,
      select: (i) => {
        cursor = i;
        focusListItem(listEl, i);
      },
      activate: (i) => {
        if (i > 0) confirming = entries[i];
      },
    });
  }
</script>

<svelte:window onkeydown={(e) => repo.reflogOpen && !confirming && e.key === 'Escape' && close()} />

{#if name}
  <Modal label="Reflog" onbackdropclick={close}>
    <div
      class="dialog"
      role="presentation"
      onclick={(e) => e.stopPropagation()}
      onkeydown={() => {}}
    >
      <header class="head">
        <h2>Reflog</h2>
        <Select
          aria-label="Branch"
          mono
          searchable
          size="sm"
          value={name}
          {options}
          onchange={(v) => (repo.reflogOpen = v)}
        />
        <span class="grow"></span>
        <span class="hint">↑↓ move · ↩ restore to here · Esc close</span>
        <button class="close" aria-label="Close" onclick={close}>
          <CloseIcon width={16} height={16} />
        </button>
      </header>
      <p class="about">
        Every step that moved {name === 'HEAD' ? 'HEAD' : name}, newest first, kept here for about
        90 days. Restoring {checkedOut
          ? 'puts your files back as they were too (so it needs no uncommitted changes)'
          : 'just moves the branch'}; Undo on the notice goes forward again.
      </p>
      {#if loading}
        <div class="state"><Spinner size={14} /> Reading the reflog…</div>
      {:else if error}
        <div class="state error" role="alert">{error}</div>
      {:else if entries.length === 0}
        <div class="state">No steps recorded here.</div>
      {:else}
        <div
          class="body"
          role="listbox"
          aria-label="Steps, newest first"
          tabindex="-1"
          bind:this={listEl}
          onkeydown={onKeydown}
        >
          {#each entries as e, i (e.index)}
            {@const step = describeStep(e)}
            <div
              class="row"
              role="option"
              aria-selected={cursor === i}
              aria-label="{step}, {relTime(e.timestamp)}{i === 0 ? ', where it is now' : ''}"
              data-nav-index={i}
              tabindex={cursor === i ? 0 : -1}
              onfocus={() => (cursor = i)}
              onclick={() => (cursor = i)}
              onkeydown={() => {}}
            >
              <span class="step">{step}</span>
              <span class="sha mono">{e.oid.slice(0, 7)}</span>
              <span class="summary">{e.summary || '(commit gone)'}</span>
              <span class="when" title={timeTip(e.timestamp)}>{relTime(e.timestamp)}</span>
              <span class="actions">
                <ActionButton onclick={() => void show(e)}>Show</ActionButton>
                {#if i === 0}
                  <span class="now">Now</span>
                {:else}
                  <ActionButton onclick={() => (confirming = e)}>Restore to here</ActionButton>
                {/if}
              </span>
            </div>
          {/each}
        </div>
      {/if}
    </div>
  </Modal>
{/if}

{#if confirming}
  {@const e = confirming}
  <ConfirmDialog
    title="Put {name === 'HEAD' ? 'HEAD' : name} back at {e.oid.slice(0, 7)}?"
    message="Back to “{describeStep(e)}”, {relTime(e.timestamp)}. {checkedOut
      ? 'Your files go back to how they were then too.'
      : 'Only the branch moves; your files stay.'} Undo on the notice puts it back."
    confirmText="Restore"
    danger={checkedOut}
    zindex={400}
    onconfirm={() => void restore(e)}
    oncancel={() => {
      confirming = null;
      focusListItem(listEl, cursor);
    }}
  />
{/if}

<style>
  .dialog {
    width: min(1000px, 94vw);
    height: 80vh;
    display: flex;
    flex-direction: column;
    background: var(--color-bg-overlay);
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-overlay);
    overflow: hidden;
  }
  .head {
    display: flex;
    align-items: center;
    gap: var(--spacing-3);
    padding: var(--spacing-3) var(--spacing-4);
    border-bottom: 1px solid var(--color-border);
  }
  .head h2 {
    font-size: var(--font-size-lg);
  }
  .hint,
  .about {
    color: var(--color-text-muted);
    font-size: var(--font-size-xs);
  }
  .about {
    padding: var(--spacing-2) var(--spacing-4);
  }
  .grow {
    flex: 1;
  }
  .close {
    display: flex;
    color: var(--color-text-muted);
  }
  .state {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    padding: var(--spacing-6);
    color: var(--color-text-muted);
  }
  .state.error {
    color: var(--color-danger);
  }
  .body {
    flex: 1;
    overflow: auto;
    outline: none;
  }
  .row {
    display: grid;
    grid-template-columns: minmax(180px, 2fr) auto minmax(0, 3fr) auto auto;
    align-items: center;
    gap: var(--spacing-3);
    padding: var(--spacing-1) var(--spacing-4);
    font-size: var(--font-size-sm);
    border-bottom: 1px solid var(--color-border);
    outline: none;
  }
  .row:hover,
  .row:focus {
    background: var(--color-bg-hover);
  }
  .row:focus {
    box-shadow: inset 2px 0 0 var(--color-accent);
  }
  .step,
  .summary {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .summary {
    color: var(--color-text-secondary);
  }
  .sha,
  .when,
  .now {
    color: var(--color-text-muted);
    font-size: var(--font-size-xs);
    white-space: nowrap;
  }
  .actions {
    display: flex;
    align-items: center;
    gap: var(--spacing-1);
    min-width: 170px;
    justify-content: flex-end;
  }
  .mono {
    font-family: var(--font-family-mono);
  }
</style>
