<script lang="ts">
  import type { RepoStore } from '$lib/stores/repo.svelte';
  import type { MergeMethod } from '$lib/types';
  import { open as openShell } from '@tauri-apps/plugin-shell';
  import DiffViewer from './DiffViewer.svelte';
  import Select from '$lib/components/ui/Select.svelte';
  import Spinner from '$lib/components/ui/Spinner.svelte';
  import ArrowIcon from '$lib/components/icons/ArrowIcon.svelte';
  import ExternalLinkIcon from '$lib/components/icons/ExternalLinkIcon.svelte';
  import RefreshIcon from '$lib/components/icons/RefreshIcon.svelte';
  import PanelResizer from '$lib/components/ui/PanelResizer.svelte';
  import { usePanels } from '$lib/stores/panels.svelte';
  import { handleListKeydown, focusListItem } from '$lib/util/listNav';

  let { repo }: { repo: RepoStore } = $props();

  const panels = usePanels();

  let commentDraft = $state('');
  let mergeMethod = $state<MergeMethod>('merge');

  const pr = $derived(repo.selectedPr);
  const ci = $derived(repo.prCiStatus);

  // ── Keyboard navigation (GitFox-style arrow movement) ───────────────────────
  // PR list: arrows move a highlight, Enter opens (loads the PR is expensive, so
  // we don't fetch on every keypress).
  let prListEl = $state<HTMLUListElement>();
  let prCursor = $state(0);
  const prCursorClamped = $derived(Math.min(prCursor, Math.max(0, repo.pullRequests.length - 1)));
  function onPrListKeydown(e: KeyboardEvent) {
    handleListKeydown(e, {
      count: repo.pullRequests.length,
      index: prCursorClamped,
      select: (i) => {
        prCursor = i;
        focusListItem(prListEl, i);
      },
      activate: (i) => repo.selectPr(repo.pullRequests[i]),
    });
  }

  // PR files: selection is cheap (picks from already-loaded diffs), so arrows
  // load the diff immediately.
  let prFilesEl = $state<HTMLUListElement>();
  const prFileIndex = $derived(repo.prDiffs.findIndex((d) => d.path === repo.prSelectedFile));
  function onPrFilesKeydown(e: KeyboardEvent) {
    handleListKeydown(e, {
      count: repo.prDiffs.length,
      index: prFileIndex,
      select: (i) => {
        repo.prSelectedFile = repo.prDiffs[i].path;
        focusListItem(prFilesEl, i);
      },
    });
  }

  // Load PRs once the first time the panel is shown for a forge repo. Gated on
  // `prLoaded` (not list length) so a repo with zero open PRs doesn't re-fetch
  // in a loop.
  $effect(() => {
    if (repo.hasForge && !repo.prLoaded && !repo.prLoading) {
      repo.loadPullRequests();
    }
  });

  function fmtDate(s: string): string {
    const d = new Date(s);
    return isNaN(d.getTime()) ? s : d.toLocaleDateString();
  }

  async function submitComment() {
    const body = commentDraft.trim();
    if (!body) return;
    try {
      await repo.postPrComment(body);
      commentDraft = '';
    } catch {
      // The store surfaces the error via repo.error / the status bar; keep the
      // draft so the user can retry.
    }
  }

  async function openExternal(url: string) {
    try {
      await openShell(url);
    } catch {
      // Ignore if the shell opener is unavailable.
    }
  }
</script>

<aside
  class="pr-panel"
  class:collapsed={panels.collapsed.pr}
  class:no-anim={panels.dragging}
  data-focus-region="pr"
>
  {#if pr}
    <!-- PR detail -->
    <header class="pr-detail-head">
      <button class="back" onclick={() => repo.closePr()}>
        <ArrowIcon direction="left" width={13} height={13} /> PRs
      </button>
      <span class="pr-num">#{pr.number}</span>
    </header>
    <div class="pr-detail selectable">
      <h3 class="pr-title">{pr.title}</h3>
      <div class="pr-meta">
        <span class="pr-state {pr.state}">{pr.state}</span>
        {pr.author} · <span class="mono">{pr.sourceBranch} → {pr.targetBranch}</span>
      </div>
      {#if pr.body}<p class="pr-body">{pr.body}</p>{/if}
      <button class="link" onclick={() => openExternal(pr.webUrl)}>
        Open in browser <ExternalLinkIcon width={12} height={12} />
      </button>

      {#if ci}
        <div class="ci">
          <div class="ci-head">
            <span class="ci-state {ci.state}">CI: {ci.state}</span>
          </div>
          {#each ci.checks as check (check.name)}
            <div class="ci-check">
              <span class="ci-dot {check.status}"></span>
              <span class="ci-name">{check.name}</span>
              {#if check.url}
                <button
                  class="ci-link"
                  aria-label="Open check in browser"
                  onclick={() => openExternal(check.url ?? '')}
                >
                  <ExternalLinkIcon width={11} height={11} />
                </button>
              {/if}
            </div>
          {/each}
        </div>
      {/if}

      <div class="files">
        <div class="files-head">
          Files
          {#if repo.prDiffs.length > 0}<span class="files-count">{repo.prDiffs.length}</span>{/if}
        </div>
        {#if repo.prDiffLoading}
          <div class="empty loading-row"><Spinner size={14} /> Loading diff…</div>
        {:else if repo.prDiffs.length === 0}
          <div class="empty">No file changes</div>
        {:else}
          <ul
            class="file-list"
            role="listbox"
            aria-label="Pull request files"
            bind:this={prFilesEl}
            onkeydown={onPrFilesKeydown}
          >
            {#each repo.prDiffs as fd, i (fd.path)}
              <li>
                <button
                  class="file-row"
                  class:selected={repo.prSelectedFile === fd.path}
                  role="option"
                  aria-selected={repo.prSelectedFile === fd.path}
                  data-nav-index={i}
                  tabindex={(prFileIndex < 0 ? i === 0 : prFileIndex === i) ? 0 : -1}
                  onclick={() => (repo.prSelectedFile = fd.path)}
                >
                  <span class="file-glyph {fd.status}">{fd.status[0].toUpperCase()}</span>
                  <span class="file-name">{fd.path}</span>
                </button>
              </li>
            {/each}
          </ul>
          <div class="pr-diff">
            <DiffViewer diff={repo.prCurrentDiff} />
          </div>
        {/if}
      </div>

      <div class="comments">
        <div class="comments-head">Comments</div>
        {#each repo.prComments as c (c.id)}
          <div class="comment">
            <div class="comment-head">
              <span class="comment-author">{c.author}</span>
              <span class="comment-date">{fmtDate(c.createdAt)}</span>
            </div>
            <div class="comment-body">{c.body}</div>
          </div>
        {:else}
          <div class="empty">No comments</div>
        {/each}
        <div class="comment-form">
          <textarea bind:value={commentDraft} placeholder="Add a comment" rows="2"></textarea>
          <button class="mini" disabled={!commentDraft.trim()} onclick={submitComment}>
            Comment
          </button>
        </div>
      </div>

      {#if pr.state === 'open' || pr.state === 'draft'}
        <div class="merge-bar">
          <Select
            size="sm"
            aria-label="Merge method"
            value={mergeMethod}
            onchange={(v) => (mergeMethod = v as MergeMethod)}
            options={[
              { value: 'merge', label: 'Merge commit' },
              { value: 'squash', label: 'Squash' },
              { value: 'rebase', label: 'Rebase' },
            ]}
            style="flex:1"
          />
          <button class="merge-btn" disabled={repo.busy} onclick={() => repo.mergePr(mergeMethod)}>
            Merge
          </button>
        </div>
      {/if}
    </div>
  {:else}
    <!-- PR list -->
    <header class="pr-list-head">
      <span>Pull Requests</span>
      <button
        class="refresh"
        title="Refresh"
        aria-label="Refresh pull requests"
        onclick={() => repo.loadPullRequests()}><RefreshIcon width={14} height={14} /></button
      >
    </header>
    {#if repo.prLoading}
      <div class="empty loading-row"><Spinner size={14} /> Loading…</div>
    {:else}
      <ul
        class="pr-list"
        role="listbox"
        aria-label="Pull requests"
        bind:this={prListEl}
        onkeydown={onPrListKeydown}
      >
        {#each repo.pullRequests as p, i (p.number)}
          <li>
            <button
              class="pr-row"
              role="option"
              aria-selected={prCursorClamped === i}
              data-nav-index={i}
              tabindex={prCursorClamped === i ? 0 : -1}
              onclick={() => repo.selectPr(p)}
            >
              <span class="pr-row-num">#{p.number}</span>
              <span class="pr-row-main">
                <span class="pr-row-title">{p.title}</span>
                <span class="pr-row-branch mono">{p.sourceBranch}</span>
              </span>
              <span class="pr-state {p.state}">{p.state}</span>
            </button>
          </li>
        {:else}
          <li class="empty">No open pull requests</li>
        {/each}
      </ul>
    {/if}
  {/if}
  {#if !panels.collapsed.pr}
    <PanelResizer panel="pr" edge="left" label="Resize PR panel" />
  {/if}
</aside>

<style>
  .pr-panel {
    position: relative;
    display: flex;
    flex-direction: column;
    width: var(--right-sidebar-width);
    flex-shrink: 0;
    background: var(--color-bg-secondary);
    border: 1px solid var(--color-border);
    border-radius: var(--panel-radius);
    -webkit-backdrop-filter: var(--glass-blur);
    backdrop-filter: var(--glass-blur);
    opacity: var(--panel-opacity);
    overflow: hidden;
    transition:
      width var(--transition-md) ease,
      margin var(--transition-md) ease;
  }
  .pr-panel.collapsed {
    width: 0;
    border-width: 0;
    margin-left: calc(-1 * var(--panel-spacing));
  }
  .pr-panel.no-anim {
    transition: none;
  }
  .pr-list-head,
  .pr-detail-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: var(--spacing-2) var(--spacing-3);
    border-bottom: 1px solid var(--color-border);
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-semibold);
  }
  .refresh,
  .back {
    display: inline-flex;
    align-items: center;
    gap: var(--spacing-1);
    color: var(--color-text-muted);
    font-size: var(--font-size-sm);
  }
  .back:hover,
  .refresh:hover {
    color: var(--color-text-primary);
  }
  .pr-num {
    color: var(--color-text-muted);
    font-family: var(--font-family-mono);
  }
  .pr-list {
    list-style: none;
    overflow-y: auto;
    padding: 0 var(--spacing-1);
  }
  .pr-row {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    width: 100%;
    padding: var(--spacing-2) var(--spacing-3);
    text-align: left;
    border-radius: var(--radius-md);
  }
  .pr-row:hover {
    background: var(--list-row-hover);
  }
  .pr-row-num {
    color: var(--color-text-muted);
    font-family: var(--font-family-mono);
    font-size: var(--font-size-xs);
  }
  .pr-row-main {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .pr-row-title {
    font-size: var(--font-size-md);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .pr-row-branch {
    font-size: var(--font-size-xs);
    color: var(--color-text-muted);
  }
  .pr-state {
    flex-shrink: 0;
    padding: 0 5px;
    border-radius: var(--radius-sm);
    font-size: var(--font-size-xs);
    text-transform: capitalize;
  }
  .pr-state.open {
    background: var(--color-success-subtle);
    color: var(--color-success);
  }
  .pr-state.draft {
    background: var(--color-bg-active);
    color: var(--color-text-muted);
  }
  .pr-state.merged {
    background: var(--color-ref-remote-bg);
    color: var(--color-ref-remote-text);
  }
  .pr-state.closed {
    background: var(--color-danger-subtle);
    color: var(--color-danger);
  }
  .pr-detail {
    overflow-y: auto;
    padding: var(--spacing-3);
  }
  .pr-title {
    font-size: var(--font-size-md);
    margin-bottom: var(--spacing-1);
  }
  .pr-meta {
    font-size: var(--font-size-xs);
    color: var(--color-text-muted);
    display: flex;
    align-items: center;
    gap: var(--spacing-1);
    margin-bottom: var(--spacing-2);
  }
  .pr-body {
    font-size: var(--font-size-md);
    color: var(--color-text-secondary);
    white-space: pre-wrap;
    margin-bottom: var(--spacing-2);
  }
  .link,
  .ci-link {
    display: inline-flex;
    align-items: center;
    gap: var(--spacing-1);
    color: var(--color-accent);
    font-size: var(--font-size-sm);
  }
  .ci {
    margin: var(--spacing-3) 0;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-md);
    padding: var(--spacing-2);
  }
  .ci-head {
    margin-bottom: var(--spacing-1);
  }
  .ci-state {
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
    text-transform: capitalize;
  }
  .ci-state.success {
    color: var(--color-pr-status-success);
  }
  .ci-state.failure {
    color: var(--color-pr-status-failure);
  }
  .ci-state.pending {
    color: var(--color-pr-status-pending);
  }
  .ci-check {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    padding: 1px 0;
    font-size: var(--font-size-xs);
  }
  .ci-dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    flex-shrink: 0;
  }
  .ci-dot.success {
    background: var(--color-pr-status-success);
  }
  .ci-dot.failure {
    background: var(--color-pr-status-failure);
  }
  .ci-dot.pending {
    background: var(--color-pr-status-pending);
  }
  .ci-dot.skipped {
    background: var(--color-text-disabled);
  }
  .ci-name {
    flex: 1;
  }
  .files {
    margin-top: var(--spacing-3);
  }
  .files-head {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
    text-transform: uppercase;
    color: var(--color-text-muted);
    margin-bottom: var(--spacing-1);
  }
  .files-count {
    color: var(--color-text-disabled);
  }
  .file-list {
    list-style: none;
    max-height: 160px;
    overflow-y: auto;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-sm) var(--radius-sm) 0 0;
  }
  .file-row {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    width: 100%;
    padding: 2px var(--spacing-2);
    text-align: left;
  }
  .file-row:hover {
    background: var(--list-row-hover);
  }
  /* Selected-row styling is centralised in base.css (role/aria-selected). */
  .file-glyph {
    width: 12px;
    text-align: center;
    font-family: var(--font-family-mono);
    font-size: 9px;
    font-weight: var(--font-weight-semibold);
  }
  .file-glyph.new {
    color: var(--color-success);
  }
  .file-glyph.modified {
    color: var(--color-warning);
  }
  .file-glyph.deleted {
    color: var(--color-danger);
  }
  .file-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-xs);
    font-family: var(--font-family-mono);
  }
  .pr-diff {
    height: 300px;
    border: 1px solid var(--color-border);
    border-top: none;
    border-radius: 0 0 var(--radius-sm) var(--radius-sm);
    overflow: hidden;
  }

  .comments {
    margin-top: var(--spacing-3);
  }
  .comments-head {
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
    text-transform: uppercase;
    color: var(--color-text-muted);
    margin-bottom: var(--spacing-2);
  }
  .comment {
    margin-bottom: var(--spacing-2);
    padding: var(--spacing-2);
    background: var(--color-bg-primary);
    border-radius: var(--radius-sm);
  }
  .comment-head {
    display: flex;
    justify-content: space-between;
    margin-bottom: 2px;
  }
  .comment-author {
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-medium);
  }
  .comment-date {
    font-size: var(--font-size-xs);
    color: var(--color-text-muted);
  }
  .comment-body {
    font-size: var(--font-size-sm);
    white-space: pre-wrap;
  }
  .comment-form {
    display: flex;
    flex-direction: column;
    gap: var(--spacing-1);
  }
  textarea {
    resize: none;
    padding: var(--spacing-2);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-sm);
    background: var(--color-bg-primary);
    -webkit-user-select: text;
    user-select: text;
    font-size: var(--font-size-sm);
  }
  textarea:focus {
    outline: none;
    border-color: var(--color-accent);
  }
  .merge-bar {
    display: flex;
    gap: var(--spacing-2);
    margin-top: var(--spacing-3);
  }
  .merge-btn {
    padding: var(--spacing-1) var(--spacing-4);
    background: var(--color-success);
    color: var(--color-text-on-accent);
    border-radius: var(--radius-sm);
    font-weight: var(--font-weight-medium);
  }
  .merge-btn:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }
  .mini {
    align-self: flex-end;
    padding: 2px var(--spacing-3);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-sm);
    background: var(--color-bg-primary);
    font-size: var(--font-size-xs);
  }
  .mini:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }
  .empty {
    padding: var(--spacing-3);
    color: var(--color-text-disabled);
    font-size: var(--font-size-sm);
  }
  .loading-row {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    color: var(--color-text-muted);
  }
  .mono {
    font-family: var(--font-family-mono);
  }
</style>
