<!--
  BlameDialog — who last changed each line of a file (git blame), as of the
  latest commit or a chosen one. Each run of lines shows its commit, author
  and age; ↑/↓ move between runs, Enter (or a click) shows that commit in
  History, Esc closes.
-->
<script lang="ts">
  import { tick } from 'svelte';
  import type { RepoStore } from '$lib/stores/repo.svelte';
  import { blameFile, type Blame, type BlameHunk } from '$lib/commands/git';
  import Modal from '$lib/components/Modal.svelte';
  import Spinner from '$lib/components/ui/Spinner.svelte';
  import CloseIcon from '$lib/components/icons/CloseIcon.svelte';
  import { highlightBlock, languageForPath } from '$lib/highlight';
  import { relTime, timeTip } from '$lib/util/time';
  import { handleListKeydown, focusListItem } from '$lib/util/listNav';
  import { describeError } from '$lib/errors';

  let { repo }: { repo: RepoStore } = $props();

  let blame = $state.raw<Blame | null>(null);
  let error = $state<string | null>(null);
  let loading = $state(false);
  let cursor = $state(0);
  let listEl = $state<HTMLElement>();

  $effect(() => {
    const b = repo.blaming;
    blame = null;
    error = null;
    cursor = 0;
    if (!b) return;
    loading = true;
    let stale = false;
    blameFile(repo.path, b.path, b.rev)
      .then(async (r) => {
        if (stale) return;
        blame = r;
        loading = false;
        await tick();
        focusListItem(listEl, 0);
      })
      .catch((e) => {
        if (!stale) error = describeError(e).message;
      })
      .finally(() => {
        if (!stale) loading = false;
      });
    return () => {
      stale = true;
    };
  });

  const html = $derived(blame ? highlightBlock(blame.lines, languageForPath(blame.path)) : []);
  /** Colour runs of the same commit alike: newer commits darker. */
  const ages = $derived.by(() => {
    const times = [...new Set(blame?.hunks.map((h) => h.timestamp) ?? [])].sort((a, b) => a - b);
    const rank = new Map(times.map((t, i) => [t, times.length > 1 ? i / (times.length - 1) : 1]));
    return (h: BlameHunk) => rank.get(h.timestamp) ?? 0;
  });

  function close() {
    repo.blaming = null;
  }

  async function show(h: BlameHunk) {
    close();
    await repo.history.revealCommit(h.oid);
  }

  function onKeydown(e: KeyboardEvent) {
    if (!blame) return;
    handleListKeydown(e, {
      count: blame.hunks.length,
      index: cursor,
      select: (i) => {
        cursor = i;
        focusListItem(listEl, i);
      },
      activate: (i) => void show(blame!.hunks[i]),
    });
  }
</script>

<svelte:window onkeydown={(e) => repo.blaming && e.key === 'Escape' && close()} />

{#if repo.blaming}
  {@const b = repo.blaming}
  <Modal label="Blame {b.path}" onbackdropclick={close}>
    <!-- The Modal is the dialog (named above); this is its panel. -->
    <div
      class="dialog"
      role="presentation"
      onclick={(e) => e.stopPropagation()}
      onkeydown={() => {}}
    >
      <header class="head">
        <h2>Blame <span class="mono">{b.path}</span></h2>
        <span class="at">
          {b.rev ? `as of ${b.rev.slice(0, 7)}` : 'as of the latest commit'}
        </span>
        <span class="grow"></span>
        <span class="hint">↑↓ move · ↩ show the commit · Esc close</span>
        <button class="close" aria-label="Close" onclick={close}>
          <CloseIcon width={16} height={16} />
        </button>
      </header>
      {#if loading}
        <div class="state"><Spinner size={14} /> Working out who changed each line…</div>
      {:else if error}
        <div class="state error" role="alert">{error}</div>
      {:else if blame}
        <div
          class="body"
          role="listbox"
          aria-label="Changes to {b.path}, by commit"
          tabindex="-1"
          bind:this={listEl}
          onkeydown={onKeydown}
        >
          {#each blame.hunks as h, i (h.start)}
            <div
              class="run"
              role="option"
              aria-selected={cursor === i}
              aria-label="Lines {h.start} to {h.start +
                h.lines -
                1}: {h.shortOid} {h.summary}, {h.author}"
              data-nav-index={i}
              tabindex={cursor === i ? 0 : -1}
              onfocus={() => (cursor = i)}
              onclick={() => void show(h)}
              onkeydown={() => {}}
            >
              <div
                class="who"
                style:--age={ages(h)}
                title="{h.summary} — Enter to show it in History"
              >
                <span class="sha mono">{h.shortOid}</span>
                <span class="author">{h.author}</span>
                <span class="when" title={timeTip(h.timestamp)}>{relTime(h.timestamp)}</span>
                <span class="msg">{h.summary}</span>
              </div>
              <div class="code mono">
                {#each { length: h.lines } as _, k (k)}
                  {@const n = h.start + k}
                  <div class="line">
                    <span class="no">{n}</span>
                    <span class="text">{@html html[n - 1] ?? ''}</span>
                  </div>
                {/each}
              </div>
            </div>
          {/each}
        </div>
      {/if}
    </div>
  </Modal>
{/if}

<style>
  .dialog {
    width: min(1200px, 94vw);
    height: 86vh;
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
  .at,
  .hint {
    color: var(--color-text-muted);
    font-size: var(--font-size-xs);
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
  .run {
    display: flex;
    border-bottom: 1px solid var(--color-border);
    cursor: pointer;
    outline: none;
  }
  .run:hover .who,
  .run:focus .who {
    background: var(--color-bg-hover);
  }
  .run:focus {
    box-shadow: inset 2px 0 0 var(--color-accent);
  }
  .who {
    flex: 0 0 300px;
    display: grid;
    grid-template-columns: auto 1fr auto;
    align-content: start;
    gap: 2px var(--spacing-2);
    padding: 2px var(--spacing-3);
    font-size: var(--font-size-xs);
    color: var(--color-text-secondary);
    border-right: 3px solid
      color-mix(in srgb, var(--color-accent) calc(15% + var(--age) * 85%), transparent);
  }
  .sha {
    color: var(--color-text-muted);
  }
  .author {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .when {
    color: var(--color-text-tertiary);
    white-space: nowrap;
  }
  .msg {
    grid-column: 1 / -1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--color-text-primary);
  }
  .code {
    flex: 1;
    min-width: 0;
    font-size: var(--font-size-xs);
  }
  .line {
    display: flex;
    line-height: 18px;
  }
  .no {
    flex: 0 0 48px;
    padding-right: var(--spacing-2);
    text-align: right;
    color: var(--color-text-muted);
    user-select: none;
  }
  .text {
    white-space: pre;
    overflow: hidden;
  }
  .mono {
    font-family: var(--font-family-mono);
  }
</style>
