<!--
  HistorySearch — History's search (/ focuses it): commits by message, author
  or SHA, by a file or folder they changed, and by changed text (git log -S,
  or -G with a pattern), over the whole history. Results replace the list
  while it's in use; Enter (or a click) shows the commit in History.
-->
<script lang="ts">
  import { tick } from 'svelte';
  import type { RepoStore } from '$lib/stores/repo.svelte';
  import type { CommitInfo } from '$lib/types';
  import { searchHistory, type SearchResult } from '$lib/commands/git';
  import Spinner from '$lib/components/ui/Spinner.svelte';
  import { relTime, timeTip } from '$lib/util/time';
  import { handleListKeydown, focusListItem } from '$lib/util/listNav';
  import { describeError } from '$lib/errors';

  let { repo, active = $bindable(false) }: { repo: RepoStore; active?: boolean } = $props();

  const PAGE = 100;
  let text = $state('');
  let path = $state('');
  let content = $state('');
  let regex = $state(false);
  let allBranches = $state(true);
  let options = $state(false);
  let limit = $state(PAGE);

  let result = $state<SearchResult | null>(null);
  let searching = $state(false);
  let error = $state<string | null>(null);
  let cursor = $state(0);
  let textEl = $state<HTMLInputElement>();
  let listEl = $state<HTMLElement>();

  const asked = $derived(!!(text.trim() || path.trim() || content));
  $effect(() => {
    active = asked;
  });

  // Each change waits a moment for the next keystroke, then searches; an
  // older search's answer is dropped.
  let seq = 0;
  $effect(() => {
    const spec = {
      text,
      path,
      content,
      regex,
      allBranches,
      limit,
    };
    if (!asked) {
      result = null;
      error = null;
      searching = false;
      return;
    }
    const mine = ++seq;
    searching = true;
    const timer = setTimeout(async () => {
      try {
        const r = await searchHistory(repo.path, spec);
        if (mine !== seq) return;
        result = r;
        error = null;
      } catch (e) {
        if (mine !== seq) return;
        error = describeError(e).message;
      } finally {
        if (mine === seq) searching = false;
      }
    }, 250);
    return () => clearTimeout(timer);
  });
  // A new question starts from the first page and the first result.
  $effect(() => {
    void [text, path, content, regex, allBranches];
    limit = PAGE;
    cursor = 0;
  });

  const commits = $derived(result?.commits ?? []);

  function clear() {
    text = '';
    path = '';
    content = '';
    regex = false;
  }

  async function show(c: CommitInfo) {
    clear();
    await tick();
    await repo.history.revealCommit(c.oid);
  }

  function onFieldKeydown(e: KeyboardEvent) {
    if (e.key === 'ArrowDown' && commits.length) {
      e.preventDefault();
      cursor = 0;
      focusListItem(listEl, 0);
    } else if (e.key === 'Enter' && commits.length) {
      e.preventDefault();
      void show(commits[0]);
    } else if (e.key === 'Escape') {
      if (asked) {
        e.preventDefault();
        e.stopPropagation();
        clear();
      } else (e.currentTarget as HTMLElement).blur();
    }
  }

  function onListKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      textEl?.focus();
      return;
    }
    if (e.key === 'ArrowUp' && cursor === 0) {
      e.preventDefault();
      textEl?.focus();
      return;
    }
    handleListKeydown(e, {
      count: commits.length,
      index: cursor,
      select: (i) => {
        cursor = i;
        focusListItem(listEl, i);
      },
      activate: (i) => void show(commits[i]),
    });
  }
</script>

<div class="search">
  <div class="bar">
    <input
      bind:this={textEl}
      class="field grow"
      type="search"
      placeholder="Search commits: message, author or SHA"
      aria-label="Search commits"
      data-region-filter
      autocomplete="off"
      spellcheck="false"
      bind:value={text}
      onkeydown={onFieldKeydown}
    />
    <button
      class="opts"
      class:on={options || !!path || !!content}
      aria-expanded={options}
      title="Search by a file or folder, or by changed text"
      onclick={() => (options = !options)}>Path & content</button
    >
  </div>
  {#if options}
    <div class="bar">
      <input
        class="field mono"
        placeholder="File or folder, e.g. src/api/"
        aria-label="Changed a file or folder"
        autocomplete="off"
        spellcheck="false"
        bind:value={path}
        onkeydown={onFieldKeydown}
      />
      <input
        class="field mono grow"
        placeholder={regex ? 'Pattern a changed line matches' : 'Text added or removed'}
        aria-label="Changed text"
        autocomplete="off"
        spellcheck="false"
        bind:value={content}
        onkeydown={onFieldKeydown}
      />
      <label class="check" title="Match added or removed lines against a pattern (git log -G)">
        <input type="checkbox" bind:checked={regex} /> Pattern
      </label>
      <label class="check" title="Every branch, not only this one's history">
        <input type="checkbox" bind:checked={allBranches} /> All branches
      </label>
    </div>
  {/if}
</div>

{#if asked}
  <section class="results" aria-label="Search results">
    <div class="summary" aria-live="polite">
      {#if error}
        <span class="error" role="alert">{error}</span>
      {:else if result}
        {result.more ? `First ${commits.length}` : commits.length}
        {commits.length === 1 ? 'commit matches' : 'commits match'}
        <span class="muted">· {result.scanned.toLocaleString()} looked at</span>
      {/if}
      {#if searching}<Spinner size={11} label="Searching" />{/if}
    </div>
    {#if commits.length}
      <ul
        class="rows"
        role="listbox"
        aria-label="Matching commits"
        bind:this={listEl}
        onkeydown={onListKeydown}
      >
        {#each commits as c, i (c.oid)}
          <li
            class="row"
            role="option"
            aria-selected={cursor === i}
            data-nav-index={i}
            tabindex={cursor === i ? 0 : -1}
            title="Enter to show it in History"
            onclick={() => void show(c)}
            onkeydown={() => {}}
            onfocus={() => (cursor = i)}
          >
            <span class="sha mono">{c.shortOid}</span>
            <span class="msg">{c.summary}</span>
            <span class="who">{c.author}</span>
            <span class="when" title={timeTip(c.timestamp)}>{relTime(c.timestamp)}</span>
          </li>
        {/each}
      </ul>
      {#if result?.more}
        <button class="more" disabled={searching} onclick={() => (limit += PAGE)}>Show more</button>
      {/if}
    {:else if result && !searching && !error}
      <p class="empty">No commits match.</p>
    {/if}
  </section>
{/if}

<style>
  .search {
    display: flex;
    flex-direction: column;
    gap: var(--spacing-2);
  }
  .bar {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
  }
  .field {
    height: var(--control-height-sm);
    padding: 0 var(--spacing-2);
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-md);
    background: var(--color-bg-control);
    color: var(--color-text-primary);
    font-size: var(--font-size-sm);
    min-width: 160px;
  }
  .grow {
    flex: 1;
  }
  .mono {
    font-family: var(--font-family-mono);
  }
  .opts {
    height: var(--control-height-sm);
    padding: 0 var(--spacing-3);
    border: 1px solid var(--color-border-strong);
    border-radius: 999px;
    background: var(--color-bg-control);
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
    white-space: nowrap;
  }
  .opts.on {
    border-color: var(--color-accent);
    color: var(--color-accent);
  }
  .check {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
    white-space: nowrap;
  }
  .results {
    display: flex;
    flex-direction: column;
    min-height: 0;
    flex: 1;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-lg);
    background: var(--color-bg-primary);
    overflow: auto;
  }
  .summary {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    padding: var(--spacing-2) var(--spacing-3);
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
    border-bottom: 1px solid var(--color-border);
  }
  .muted {
    color: var(--color-text-muted);
  }
  .error {
    color: var(--color-danger);
  }
  .rows {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .row {
    display: flex;
    align-items: center;
    gap: var(--spacing-3);
    padding: 0 var(--spacing-3);
    min-height: var(--row-height);
    font-size: var(--font-size-sm);
    cursor: pointer;
    outline: none;
  }
  .row:hover,
  .row:focus {
    background: var(--color-bg-hover);
  }
  .sha {
    color: var(--color-text-muted);
    font-size: var(--font-size-xs);
  }
  .msg {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--color-text-primary);
  }
  .who,
  .when {
    color: var(--color-text-tertiary);
    font-size: var(--font-size-xs);
    white-space: nowrap;
  }
  .more {
    margin: var(--spacing-2) var(--spacing-3);
    align-self: flex-start;
    padding: 1px var(--spacing-3);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-sm);
    font-size: var(--font-size-xs);
  }
  .empty {
    padding: var(--spacing-4);
    color: var(--color-text-muted);
    font-size: var(--font-size-sm);
  }
</style>
