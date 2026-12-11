<!--
  Compare: two branches side by side — every file that differs (with its
  diff) and the commits each has that the other doesn't. Opened from the
  Branches page (a branch against the current one) and from Changes (the
  current branch against main), via `repo.compare.openComparison`.

  By default the files are what the compared branch changed since the two
  split, as its pull request would show them; "Tip to tip" compares the two
  branches as they are now, so it also shows what the base gained since.
-->
<script lang="ts">
  import { personName } from '$lib/util/people';
  import type { RepoStore } from '$lib/stores/repo.svelte';
  import type { CommitFile, CommitInfo } from '$lib/types';
  import Modal from '$lib/components/Modal.svelte';
  import DiffViewer from '$lib/components/DiffViewer.svelte';
  import Select from '$lib/components/ui/Select.svelte';
  import SegmentedControl from '$lib/components/ui/SegmentedControl.svelte';
  import ActionButton from '$lib/components/ui/ActionButton.svelte';
  import Spinner from '$lib/components/ui/Spinner.svelte';
  import { handleListKeydown } from '$lib/util/listNav';
  import { fileParts, plural, statusWord } from '$lib/util/wording';
  import { historyTime, timeTip } from '$lib/util/time';
  import { tooltip } from '$lib/actions/tooltip';
  import { tick } from 'svelte';

  let { repo }: { repo: RepoStore } = $props();

  const req = $derived(repo.compare.comparing);
  const cmp = $derived(repo.compare.comparison);

  /** The branches to pick from: local, then remote, plus anything already
   *  being compared that isn't a branch (HEAD, a commit). */
  const branchOptions = $derived.by(() => {
    const local = repo.branches.filter((b) => !b.isRemote).map((b) => b.name);
    const remote = repo.branches
      .filter((b) => b.isRemote && !b.name.endsWith('/HEAD'))
      .map((b) => b.name);
    const known = new Set([...local, ...remote]);
    const extra = [req?.base, req?.compare].filter(
      (n, i, all): n is string => !!n && !known.has(n) && all.indexOf(n) === i,
    );
    const opt = (n: string) => ({ value: n, label: n === 'HEAD' ? 'Current branch' : n });
    return [
      ...extra.map(opt),
      ...(local.length ? [{ group: 'On this computer', options: local.map(opt) }] : []),
      ...(remote.length ? [{ group: 'Remote', options: remote.map(opt) }] : []),
    ];
  });
  const name = (ref: string) => (ref === 'HEAD' ? (repo.status?.branch ?? 'HEAD') : ref);

  function change(next: Partial<{ base: string; compare: string; sinceSplit: boolean }>) {
    if (!req) return;
    const n = { ...req, ...next };
    void repo.compare.openComparison(n.base, n.compare, n.sinceSplit);
  }
  const swap = () => req && change({ base: req.compare, compare: req.base });

  // ── Files and commits ──────────────────────────────────────────────────────
  let tab = $state<'files' | 'commits'>('files');
  let selected = $state<string | null>(null);
  const files = $derived(cmp?.files ?? []);
  const added = $derived(files.reduce((n, f) => n + f.additions, 0));
  const removed = $derived(files.reduce((n, f) => n + f.deletions, 0));
  const selectedIndex = $derived(files.findIndex((f) => f.path === selected));
  const diff = $derived(selected ? repo.compare.comparisonDiffs[selected] : undefined);

  // A new comparison starts on its first file.
  $effect(() => {
    const list = files;
    if (list.some((f) => f.path === selected)) return;
    selected = list[0]?.path ?? null;
  });
  $effect(() => {
    if (selected && req) void repo.compare.loadComparisonDiff(selected);
  });

  let listEl = $state<HTMLElement>();
  async function selectAt(i: number) {
    const f = files[i];
    if (!f) return;
    selected = f.path;
    await tick();
    const row = listEl?.querySelector<HTMLElement>(`[data-nav-index="${i}"]`);
    row?.focus();
    row?.scrollIntoView?.({ block: 'nearest' });
  }
  const fileTitle = (f: CommitFile) =>
    f.oldPath && f.oldPath !== f.path ? `${f.oldPath} → ${f.path}` : f.path;
</script>

{#snippet commitRows(list: CommitInfo[], more: number)}
  <ul class="commits">
    {#each list as c (c.oid)}
      <li class="commit">
        <span class="short mono" use:tooltip={c.oid}>{c.shortOid}</span>
        <span class="summary">{c.summary}</span>
        <span class="by"
          >{personName(c.author)} ·
          <span title={timeTip(c.timestamp)}>{historyTime(c.timestamp)}</span></span
        >
      </li>
    {/each}
  </ul>
  {#if more > 0}<p class="note">…and {plural(more, 'older commit')}</p>{/if}
{/snippet}

{#if req}
  <Modal label="Compare branches" onbackdropclick={() => repo.compare.closeComparison()}>
    <div class="compare">
      <header class="head">
        <h2>Compare</h2>
        <Select
          aria-label="Branch to compare"
          mono
          searchable
          value={req.compare}
          options={branchOptions}
          onchange={(v) => change({ compare: v })}
        />
        <ActionButton title="Swap the two branches" onclick={swap}>⇄</ActionButton>
        <span class="with">with</span>
        <Select
          aria-label="Branch to compare with"
          mono
          searchable
          value={req.base}
          options={branchOptions}
          onchange={(v) => change({ base: v })}
        />
        <span class="grow"></span>
        <span
          use:tooltip={req.sinceSplit
            ? `What ${name(req.compare)} changed since it split from ${name(req.base)}, as its pull request would show`
            : `${name(req.base)} as it is now against ${name(req.compare)}: also shows what ${name(req.base)} gained since they split`}
        >
          <SegmentedControl
            value={req.sinceSplit ? 'split' : 'tips'}
            options={[
              { value: 'split', label: 'Since they split' },
              { value: 'tips', label: 'Tip to tip' },
            ]}
            onchange={(v) => change({ sinceSplit: v === 'split' })}
          />
        </span>
        <ActionButton chord="Escape" onclick={() => repo.compare.closeComparison()}
          >Close</ActionButton
        >
      </header>

      {#if repo.compare.comparisonError}
        <p class="placeholder error">Couldn't compare them: {repo.compare.comparisonError}</p>
      {:else if !cmp}
        <p class="placeholder"><Spinner size={14} /> Comparing…</p>
      {:else}
        <p class="summary-line">
          <span class="mono">{name(cmp.compare)}</span>
          {#if cmp.ahead === 0 && cmp.behind === 0}
            and <span class="mono">{name(cmp.base)}</span> are on the same commit.
          {:else}
            has {plural(cmp.ahead, 'commit')}
            <span class="mono">{name(cmp.base)}</span> doesn't, and is {cmp.behind} behind it.
          {/if}
          {#if !cmp.mergeBase}They don't share any history.{/if}
          · {plural(files.length, 'file')} differ{files.length === 1 ? 's' : ''}
          {#if files.length}<span class="add">+{added}</span>
            <span class="del">−{removed}</span>{/if}
        </p>
        <div class="body">
          <div class="side">
            <div class="tabs" role="tablist" aria-label="Show">
              <button
                role="tab"
                aria-selected={tab === 'files'}
                class:on={tab === 'files'}
                onclick={() => (tab = 'files')}>Files · {files.length}</button
              >
              <button
                role="tab"
                aria-selected={tab === 'commits'}
                class:on={tab === 'commits'}
                onclick={() => (tab = 'commits')}
                >Commits · {cmp.ahead} ahead, {cmp.behind} behind</button
              >
            </div>
            {#if tab === 'files'}
              {#if files.length}
                <ul
                  class="files"
                  role="listbox"
                  aria-label="Files that differ"
                  bind:this={listEl}
                  onkeydown={(e) =>
                    handleListKeydown(e, {
                      count: files.length,
                      index: selectedIndex,
                      select: (i) => void selectAt(i),
                    })}
                >
                  {#each files as f, i (f.path)}
                    {@const word = statusWord(f.status)}
                    {@const parts = fileParts(f.path)}
                    <li>
                      <button
                        class="file-row"
                        role="option"
                        aria-selected={selected === f.path}
                        data-nav-index={i}
                        tabindex={selected === f.path || (selectedIndex < 0 && i === 0) ? 0 : -1}
                        use:tooltip={fileTitle(f)}
                        onclick={() => (selected = f.path)}
                      >
                        <span class="word {word.tone}">{word.label}</span>
                        <span class="file-name"
                          >{parts.name}{#if parts.dir}<span class="dir">{parts.dir}</span
                            >{/if}</span
                        >
                        <span class="stat">
                          {#if f.additions}<span class="add">+{f.additions}</span>{/if}
                          {#if f.deletions}<span class="del">−{f.deletions}</span>{/if}
                        </span>
                      </button>
                    </li>
                  {/each}
                </ul>
              {:else}
                <p class="note">No files differ.</p>
              {/if}
            {:else}
              <div class="commit-lists">
                <h3>On {name(cmp.compare)}, not on {name(cmp.base)}</h3>
                {#if cmp.aheadCommits.length}
                  {@render commitRows(cmp.aheadCommits, cmp.ahead - cmp.aheadCommits.length)}
                {:else}
                  <p class="note">None.</p>
                {/if}
                <h3>On {name(cmp.base)}, not on {name(cmp.compare)}</h3>
                {#if cmp.behindCommits.length}
                  {@render commitRows(cmp.behindCommits, cmp.behind - cmp.behindCommits.length)}
                {:else}
                  <p class="note">None.</p>
                {/if}
              </div>
            {/if}
          </div>
          <div class="diff">
            {#if !selected}
              <p class="placeholder">Nothing to show.</p>
            {:else if diff === 'error'}
              <p class="placeholder">Couldn't load this file's diff.</p>
            {:else if diff}
              <DiffViewer {diff} repoPath={repo.path} />
            {:else}
              <p class="placeholder"><Spinner size={14} /> Loading…</p>
            {/if}
          </div>
        </div>
      {/if}
    </div>
  </Modal>
{/if}

<style>
  .compare {
    display: flex;
    flex-direction: column;
    width: min(1280px, 94vw);
    height: 86vh;
    border: 1px solid var(--color-border-kbd);
    border-radius: var(--radius-xl);
    background: var(--color-bg-overlay);
    -webkit-backdrop-filter: var(--glass-blur);
    backdrop-filter: var(--glass-blur);
    box-shadow: var(--shadow-overlay);
    overflow: hidden;
  }
  .head {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: var(--spacing-2);
    padding: 10px 14px;
    border-bottom: 1px solid var(--color-border);
    font-size: var(--font-size-sm);
  }
  .head h2 {
    margin: 0 var(--spacing-2) 0 0;
    font-size: var(--font-size-lg);
  }
  .with {
    color: var(--color-text-muted);
  }
  .grow {
    flex: 1;
  }
  .summary-line {
    margin: 0;
    padding: 8px 14px;
    border-bottom: 1px solid var(--color-border);
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .body {
    display: flex;
    flex: 1;
    min-height: 0;
  }
  .side {
    display: flex;
    flex-direction: column;
    width: 340px;
    flex-shrink: 0;
    border-right: 1px solid var(--color-border);
    min-height: 0;
  }
  .tabs {
    display: flex;
    gap: 2px;
    padding: 6px;
    border-bottom: 1px solid var(--color-border);
  }
  .tabs button {
    flex: 1;
    padding: 4px 6px;
    border-radius: var(--radius-sm);
    font-size: var(--font-size-xs);
    color: var(--color-text-secondary);
  }
  .tabs button:hover {
    background: var(--color-bg-hover);
  }
  .tabs button.on {
    background: var(--color-accent-subtle);
    color: var(--color-accent-text);
    font-weight: var(--font-weight-semibold);
  }
  .files,
  .commits {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .files {
    flex: 1;
    overflow-y: auto;
  }
  .file-row {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    width: 100%;
    padding: 6px 10px;
    text-align: left;
    font-size: var(--font-size-sm);
    color: var(--color-text-primary);
  }
  .file-row:hover {
    background: var(--color-bg-row-hover);
  }
  .word {
    width: 52px;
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
  .file-name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .dir {
    margin-left: 0.5em;
    color: var(--color-text-faint);
  }
  .stat {
    display: inline-flex;
    gap: 4px;
    flex-shrink: 0;
    font-size: var(--font-size-xs);
  }
  .add {
    color: var(--color-success);
  }
  .del {
    color: var(--color-danger);
  }
  .commit-lists {
    flex: 1;
    overflow-y: auto;
    padding: 0 0 var(--spacing-3);
  }
  .commit-lists h3 {
    margin: 0;
    padding: 10px 12px 4px;
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
    color: var(--color-text-muted);
  }
  .commit {
    display: grid;
    grid-template-columns: auto 1fr;
    column-gap: var(--spacing-2);
    padding: 4px 12px;
    font-size: var(--font-size-sm);
  }
  .commit .short {
    color: var(--color-text-muted);
    font-size: var(--font-size-xs);
    align-self: center;
  }
  .commit .summary {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .commit .by {
    grid-column: 2;
    font-size: var(--font-size-xs);
    color: var(--color-text-faint);
  }
  .diff {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .placeholder,
  .note {
    margin: 0;
    padding: var(--spacing-4);
    color: var(--color-text-muted);
    font-size: var(--font-size-sm);
  }
  .placeholder {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
  }
  .placeholder.error {
    color: var(--color-danger);
  }
</style>
