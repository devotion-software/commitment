<!--
  CommitPeek — a local commit picked on the Changes page, in its right panel:
  its message, author and time, and the files it changed, each opening into
  its diff. History has the rest (Show in History, ⇧⏎).
-->
<script lang="ts">
  import { personName } from '$lib/util/people';
  import type { RepoStore } from '$lib/stores/repo.svelte';
  import type { FileDiff } from '$lib/types';
  import DiffViewer from '$lib/components/DiffViewer.svelte';
  import ActionButton from '$lib/components/ui/ActionButton.svelte';
  import { fileParts, plural, statusWord } from '$lib/util/wording';
  import { fullTime } from '$lib/util/time';
  import { reveal } from '$lib/util/motion';
  import { tick, untrack } from 'svelte';
  import { isTextEntry } from '$lib/util/listNav';
  import { useKeybindings } from '$lib/stores/keybindings.svelte';
  import { useOpenWith } from '$lib/stores/openWith.svelte';
  import Kbd from '$lib/components/ui/Kbd.svelte';

  interface Props {
    repo: RepoStore;
    oid: string;
    onClose: () => void;
    /** The line over it: what this commit is to the page showing it. */
    kicker?: string;
    /** Shown over the commit's message (a tag's own message). */
    note?: string | null;
    /** Not the Changes page's commit: load it without making it that page's
     *  peek (a tag's commit, in Branches). */
    standalone?: boolean;
  }
  let {
    repo,
    oid,
    onClose,
    kicker = 'Commit, not pushed yet',
    note = null,
    standalone = false,
  }: Props = $props();

  // History may have moved on to another commit since: load this one again.
  $effect(() => {
    const want = oid;
    if (repo.history.selectedCommit !== want)
      untrack(
        () => void (standalone ? repo.history.selectCommit(want) : repo.history.peekCommit(want)),
      );
  });

  const detail = $derived(
    repo.history.commitDetail?.info.oid === oid ? repo.history.commitDetail : null,
  );

  /** The open files; the first opens by itself. */
  let open = $state<Set<string>>(new Set());
  let firstFor = '';
  $effect(() => {
    if (!detail || firstFor === oid) return;
    firstFor = oid;
    current = null;
    const first = detail.files[0]?.path;
    open = new Set(first ? [first] : []);
  });
  $effect(() => {
    const paths = [...open];
    untrack(() => {
      for (const p of paths) void repo.history.loadCommitFileDiff(p);
    });
  });
  function toggle(path: string) {
    const next = new Set(open);
    if (next.has(path)) next.delete(path);
    else next.add(path);
    open = next;
  }
  function diffOf(path: string): FileDiff | 'error' | null {
    return repo.history.commitFileDiffs[path] ?? null;
  }

  async function showInHistory() {
    await repo.setView('history');
    await repo.history.selectCommit(oid);
  }
  const kb = useKeybindings();
  const openWith = useOpenWith();

  /** The file [ / ] step from: the one last stepped to, else the first open. */
  let current = $state<string | null>(null);
  /** The file the panel is on: E (open) and ⌘⇧H (file history) act on it. */
  const focusFile = $derived(
    current && open.has(current)
      ? current
      : (detail?.files.find((f) => open.has(f.path))?.path ?? null),
  );
  $effect(() => {
    const f = focusFile;
    untrack(() => (repo.history.changesCommitFile = f));
    return () => untrack(() => (repo.history.changesCommitFile = null));
  });
  /** Open the commit's next / previous file (closing the others), and bring
   *  its row into view, following with the focus when it's in the panel. */
  function stepFile(dir: 1 | -1) {
    const files = detail?.files ?? [];
    if (!files.length) return;
    const from = current ?? files.find((f) => open.has(f.path))?.path ?? null;
    const i = files.findIndex((f) => f.path === from);
    const next = files[Math.min(files.length - 1, Math.max(0, i < 0 ? 0 : i + dir))];
    current = next.path;
    open = new Set([next.path]);
    const follow = !!peekEl?.contains(document.activeElement);
    void tick().then(() => {
      const row = peekEl?.querySelector<HTMLElement>(`[data-file-row="${CSS.escape(next.path)}"]`);
      if (follow) row?.focus({ preventScroll: true });
      row?.scrollIntoView?.({ block: 'start' });
    });
  }

  let peekEl = $state<HTMLElement>();
  /**
   * The panel's keys work from the panel and from the Changes page's commit
   * list (where the focus usually is, having picked the commit there): Esc
   * closes it, [ / ] step through the files, ⇧⏎ shows it in History.
   */
  function onWindowKeydown(e: KeyboardEvent) {
    if (e.defaultPrevented || e.metaKey || e.ctrlKey || e.altKey) return;
    const target = e.target as HTMLElement | null;
    if (!target || isTextEntry(target)) return;
    const inPeek = !!peekEl?.contains(target);
    const fromList = !!target.closest?.('[data-commit-list]');
    if (!inPeek && !fromList && target !== document.body) return;
    if (e.key === 'Escape' && !e.shiftKey) {
      e.preventDefault();
      onClose();
    } else if (kb.is(e, 'next-hunk') || kb.is(e, 'previous-hunk')) {
      e.preventDefault();
      stepFile(kb.is(e, 'next-hunk') ? 1 : -1);
    } else if (inPeek && e.key === 'Enter' && e.shiftKey) {
      e.preventDefault();
      void showInHistory();
    }
  }
</script>

<svelte:window onkeydown={onWindowKeydown} />

<section class="peek" aria-label="Commit details" bind:this={peekEl}>
  <div class="head">
    <span class="kicker">{kicker}</span>
    <span class="grow"></span>
    <ActionButton chord="Shift+Enter" onclick={showInHistory}>Show in History</ActionButton>
  </div>
  {#if !detail}
    <p class="wait">Loading…</p>
  {:else}
    <div class="scroll">
      <div class="info selectable">
        {#if note}<pre class="note">{note}</pre>{/if}
        <h2 class="title">{detail.info.summary}</h2>
        {#if detail.info.body}<pre class="body">{detail.info.body}</pre>{/if}
        <div class="meta">
          <span title="{detail.info.author} <{detail.info.authorEmail}>"
            >{personName(detail.info.author)}</span
          >
          <span>{fullTime(detail.info.timestamp)}</span>
          <span class="mono" title={detail.info.oid}>{detail.info.shortOid}</span>
        </div>
      </div>
      <div class="label">
        <span>{plural(detail.files.length, 'file')} changed</span>
        <span class="hint"
          ><Kbd single chord={kb.chordFor('previous-hunk') ?? ''} />
          <Kbd single chord={kb.chordFor('next-hunk') ?? ''} /> prev / next file</span
        >
      </div>
      <div class="files">
        {#each detail.files as f (f.path)}
          {@const word = statusWord(f.status)}
          {@const parts = fileParts(f.path)}
          {@const isOpen = open.has(f.path)}
          <div class="file" class:open={isOpen}>
            <button
              class="file-row"
              data-file-row={f.path}
              aria-expanded={isOpen}
              title={f.oldPath && f.oldPath !== f.path ? `${f.oldPath} → ${f.path}` : f.path}
              onclick={() => {
                current = f.path;
                toggle(f.path);
              }}
            >
              <svg
                class="chev"
                class:shut={!isOpen}
                width="10"
                height="10"
                viewBox="0 0 10 10"
                aria-hidden="true"
              >
                <path d="M2 3.5l3 3 3-3" stroke="currentColor" stroke-width="1.5" fill="none" />
              </svg>
              <span class="word {word.tone}">{word.label}</span>
              <span class="name">
                {parts.name}{#if parts.dir}<span class="dir">{parts.dir}</span>{/if}
              </span>
              <span class="stat">
                {#if f.additions}<span class="add">+{f.additions}</span>{/if}
                {#if f.deletions}<span class="del">−{f.deletions}</span>{/if}
              </span>
            </button>
            {#if isOpen}
              {@const d = diffOf(f.path)}
              <div class="file-diff" transition:reveal>
                {#if d && d !== 'error'}
                  <DiffViewer diff={d} repoPath={repo.path} showHeader={false} onEscape={onClose} />
                {:else}
                  <p class="wait">
                    {d === 'error' ? "Couldn't load this file's diff." : 'Loading…'}
                  </p>
                {/if}
                <div class="file-foot">
                  {#if f.status !== 'deleted'}
                    <ActionButton
                      chord={focusFile === f.path ? kb.chordFor('open-file') : null}
                      title={`${openWith.label(f.path)} (the copy in your folder)`}
                      onclick={() => repo.openInExternalEditor(f.path)}>Open</ActionButton
                    >
                  {/if}
                  <ActionButton
                    chord={focusFile === f.path ? kb.chordFor('file-history') : null}
                    onclick={() => repo.history.showFileHistory(f.path)}>File history</ActionButton
                  >
                </div>
              </div>
            {/if}
          </div>
        {/each}
      </div>
    </div>
  {/if}
</section>

<style>
  .note {
    margin: 0 0 var(--spacing-2);
    padding: var(--spacing-2) var(--spacing-3);
    border-left: 2px solid var(--color-accent);
    background: var(--color-bg-hover);
    border-radius: var(--radius-sm);
    font-family: var(--font-family-ui);
    font-size: var(--font-size-sm);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .peek {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
    min-width: 0;
  }
  .head {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    padding: 10px 14px;
    border-bottom: 1px solid var(--color-border);
  }
  .kicker {
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--color-text-faint);
  }
  .grow {
    flex: 1;
  }
  .scroll {
    flex: 1;
    min-height: 0;
    overflow: auto;
  }
  .info {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 16px 18px 14px;
    border-bottom: 1px solid var(--color-border);
  }
  .title {
    margin: 0;
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-semibold);
    overflow-wrap: anywhere;
  }
  .body {
    margin: 0;
    font-family: inherit;
    font-size: var(--font-size-md);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    color: var(--color-text-secondary);
  }
  .meta {
    display: flex;
    flex-wrap: wrap;
    gap: 12px;
    font-size: var(--font-size-sm);
    color: var(--color-text-muted);
  }
  .mono {
    font-family: var(--font-family-mono);
  }
  .label {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 14px 18px 6px;
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--color-text-faint);
  }
  .hint {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    letter-spacing: normal;
    text-transform: none;
    font-weight: normal;
  }
  .file + .file {
    border-top: 1px solid var(--color-divider);
  }
  .file-row {
    display: flex;
    align-items: center;
    gap: var(--spacing-3);
    width: 100%;
    min-height: var(--row-height);
    padding: 0 18px;
    text-align: left;
    font-size: var(--font-size-md);
    background: none;
  }
  .file-row:hover {
    background: var(--color-bg-row-hover);
  }
  .chev {
    flex: none;
    color: var(--color-text-muted);
    transition: transform var(--duration-state) var(--ease-out);
  }
  .chev.shut {
    transform: rotate(-90deg);
  }
  .word {
    width: 58px;
    flex-shrink: 0;
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
  }
  .word.warning {
    color: var(--color-warning);
  }
  .word.success {
    color: var(--color-success);
  }
  .word.danger {
    color: var(--color-danger);
  }
  .word.muted {
    color: var(--color-text-muted);
  }
  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .dir {
    margin-left: 8px;
    color: var(--color-text-muted);
  }
  .stat {
    flex: none;
    display: flex;
    gap: 6px;
    font-size: var(--font-size-sm);
    font-variant-numeric: tabular-nums;
  }
  .add {
    color: var(--color-diff-added-text);
  }
  .del {
    color: var(--color-diff-removed-text);
  }
  .file-diff {
    border-top: 1px solid var(--color-divider);
    overflow: hidden;
  }
  .file-foot {
    display: flex;
    flex-wrap: wrap;
    gap: var(--spacing-2);
    padding: var(--spacing-2) var(--spacing-3);
    border-top: 1px solid var(--color-border);
  }
  .wait {
    margin: 0;
    padding: 10px 18px;
    font-size: var(--font-size-sm);
    color: var(--color-text-faint);
  }
</style>
