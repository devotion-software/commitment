<script lang="ts">
  import type { RepoStore } from '$lib/stores/repo.svelte';
  import type { FileDiff } from '$lib/types';
  import CommitGraph from './CommitGraph.svelte';
  import DiffViewer from './DiffViewer.svelte';
  import RebaseDialog from './RebaseDialog.svelte';
  import SegmentedControl from '$lib/components/ui/SegmentedControl.svelte';
  import Spinner from '$lib/components/ui/Spinner.svelte';
  import ContextMenu from '$lib/components/ui/ContextMenu.svelte';
  import CtxItem from '$lib/components/ui/CtxItem.svelte';
  import CtxSep from '$lib/components/ui/CtxSep.svelte';
  import KeyIcon from '$lib/components/icons/KeyIcon.svelte';
  import { copyText } from '$lib/util/os';
  import { handleListKeydown, focusListItem, mayGrabFocus } from '$lib/util/listNav';
  import { onMount } from 'svelte';
  import PanelResizer from '$lib/components/ui/PanelResizer.svelte';
  import { usePanels } from '$lib/stores/panels.svelte';

  let { repo }: { repo: RepoStore } = $props();

  const ROW_HEIGHT = 28;
  /** Lane width in the graph (CommitGraph's default). */
  const GRAPH_COL_WIDTH = 14;

  const panels = usePanels();

  let graphMode = $state<'graph' | 'list'>('graph');
  let selectedFile = $state<string | null>(null);
  let rebaseBase = $state<string | null>(null);

  // DOM refs + one-shot focus grab for arrow-key navigation.
  let commitListEl = $state<HTMLUListElement>();
  let filesEl = $state<HTMLDivElement>();
  let grabFocus = $state(false);
  onMount(() => (grabFocus = true));

  let commitMenu = $state<{
    x: number;
    y: number;
    oid: string;
    shortOid: string;
    summary: string;
  } | null>(null);
  let fileMenu = $state<{ x: number; y: number; path: string } | null>(null);

  function openCommitMenu(e: MouseEvent, oid: string, shortOid: string, summary: string) {
    e.preventDefault();
    fileMenu = null;
    commitMenu = { x: e.clientX, y: e.clientY, oid, shortOid, summary };
  }
  function openFileMenu(e: MouseEvent, path: string) {
    e.preventDefault();
    commitMenu = null;
    fileMenu = { x: e.clientX, y: e.clientY, path };
  }

  const commits = $derived(repo.graph?.commits ?? []);
  // In graph mode each row's content starts just past the graph's lanes.
  const graphWidth = $derived(
    graphMode === 'graph' && repo.graph ? (repo.graph.columns + 1) * GRAPH_COL_WIDTH : 0,
  );
  const detail = $derived(repo.commitDetail);

  const currentDiff = $derived<FileDiff | null>(
    detail && selectedFile ? (detail.diffs.find((d) => d.path === selectedFile) ?? null) : null,
  );

  function fmtDate(ts: number): string {
    return new Date(ts * 1000).toLocaleString();
  }

  async function pick(oid: string) {
    selectedFile = null;
    await repo.selectCommit(oid);
    // Auto-select the first changed file for convenience.
    selectedFile = repo.commitDetail?.diffs[0]?.path ?? null;
  }

  // ── Keyboard navigation (GitFox-style arrow movement) ───────────────────────
  const commitIndex = $derived(commits.findIndex((c) => c.oid === repo.selectedCommit));
  const fileIndex = $derived(detail ? detail.diffs.findIndex((d) => d.path === selectedFile) : -1);

  function onCommitKeydown(e: KeyboardEvent) {
    handleListKeydown(e, {
      count: commits.length,
      index: commitIndex,
      select: (i) => {
        pick(commits[i].oid);
        focusListItem(commitListEl, i);
      },
    });
  }

  function onFileKeydown(e: KeyboardEvent) {
    if (!detail) return;
    handleListKeydown(e, {
      count: detail.diffs.length,
      index: fileIndex,
      select: (i) => {
        selectedFile = detail.diffs[i].path;
        focusListItem(filesEl, i);
      },
    });
  }

  // Grab focus for the commit list once it first has rows, so arrow keys work
  // as soon as the history view appears (never while typing elsewhere).
  $effect(() => {
    if (grabFocus && commits.length > 0) {
      grabFocus = false;
      if (mayGrabFocus()) {
        focusListItem(commitListEl, commitIndex >= 0 ? commitIndex : 0);
      }
    }
  });
</script>

<div class="history">
  <div class="commit-pane" style:width="{panels.widths.history}px" data-focus-region="commits">
    <div class="history-toolbar">
      <SegmentedControl
        options={[
          { value: 'graph', label: 'Graph' },
          { value: 'list', label: 'List' },
        ]}
        value={graphMode}
        onchange={(v) => (graphMode = v as 'graph' | 'list')}
      />
      {#if repo.graphLoading}
        <span class="loading"><Spinner size={12} /> Loading…</span>
      {/if}
    </div>

    <div class="commit-scroll">
      {#if commits.length === 0 && !repo.graphLoading}
        <div class="placeholder">No commits yet.</div>
      {:else}
        <div class="commit-rows" style={`position: relative;`}>
          {#if graphMode === 'graph' && repo.graph}
            <div class="graph-layer">
              <CommitGraph graph={repo.graph} rowHeight={ROW_HEIGHT} colWidth={GRAPH_COL_WIDTH} />
            </div>
          {/if}
          <ul
            class="rows"
            class:with-graph={graphMode === 'graph'}
            style:--graph-w="{graphWidth}px"
            role="listbox"
            aria-label="Commit history"
            bind:this={commitListEl}
            onkeydown={onCommitKeydown}
          >
            {#each commits as commit, i (commit.oid)}
              <li>
                <button
                  class="commit-row"
                  class:selected={repo.selectedCommit === commit.oid}
                  role="option"
                  aria-label={`Commit ${commit.shortOid}: ${commit.summary}, by ${commit.author}`}
                  aria-selected={repo.selectedCommit === commit.oid}
                  data-nav-index={i}
                  tabindex={(commitIndex < 0 ? i === 0 : commitIndex === i) ? 0 : -1}
                  style={`height: ${ROW_HEIGHT}px`}
                  onclick={() => pick(commit.oid)}
                  oncontextmenu={(e) =>
                    openCommitMenu(e, commit.oid, commit.shortOid, commit.summary)}
                >
                  {#each commit.refs as ref (ref.name)}
                    <span class="ref {ref.kind}">{ref.name}</span>
                  {/each}
                  <span class="summary">{commit.summary}</span>
                  <span class="meta">{commit.shortOid}</span>
                </button>
              </li>
            {/each}
          </ul>
        </div>
      {/if}
    </div>
    <PanelResizer panel="history" edge="right" label="Resize commit list" />
  </div>

  <div class="detail-pane" data-focus-region="detail">
    {#if detail}
      <div class="detail-header selectable">
        <div class="detail-summary">
          {detail.info.summary}
          {#if detail.signature?.signed}
            <span class="sig-badge" title={`Signed (${detail.signature.kind ?? 'unknown'})`}>
              <KeyIcon width={11} height={11} />
              {detail.signature.kind ?? 'signed'}
            </span>
          {/if}
        </div>
        <div class="detail-meta">
          {detail.info.author} &lt;{detail.info.authorEmail}&gt; · {fmtDate(detail.info.timestamp)}
        </div>
        <div class="detail-oid mono">{detail.info.oid}</div>
        {#if detail.info.body}<pre class="detail-body">{detail.info.body}</pre>{/if}
        <div class="detail-ops">
          <button
            class="op-btn"
            disabled={repo.busy}
            title="Cherry-pick this commit onto the current branch"
            onclick={() => repo.cherryPick(detail.info.oid)}>Cherry-pick</button
          >
          <button
            class="op-btn"
            disabled={repo.busy}
            title="Interactively rebase the commits after this one"
            onclick={() => (rebaseBase = detail.info.oid)}>Rebase children…</button
          >
        </div>
      </div>
      <div
        class="detail-files"
        role="listbox"
        aria-label="Commit files"
        tabindex="-1"
        bind:this={filesEl}
        onkeydown={onFileKeydown}
      >
        {#each detail.diffs as d, i (d.path)}
          <button
            class="detail-file"
            class:selected={selectedFile === d.path}
            role="option"
            aria-selected={selectedFile === d.path}
            data-nav-index={i}
            tabindex={(fileIndex < 0 ? i === 0 : fileIndex === i) ? 0 : -1}
            onclick={() => (selectedFile = d.path)}
            oncontextmenu={(e) => openFileMenu(e, d.path)}
          >
            <span class="glyph {d.status}">{d.status[0].toUpperCase()}</span>
            <span class="detail-file-name">{d.path}</span>
          </button>
        {/each}
      </div>
      <div class="detail-diff"><DiffViewer diff={currentDiff} /></div>
    {:else}
      <div class="placeholder">Select a commit to view its changes.</div>
    {/if}
  </div>
</div>

{#if commitMenu}
  {@const m = commitMenu}
  <ContextMenu x={m.x} y={m.y} open onclose={() => (commitMenu = null)}>
    <CtxItem
      disabled={repo.busy}
      onclick={() => {
        repo.cherryPick(m.oid);
        commitMenu = null;
      }}>Cherry-pick onto current</CtxItem
    >
    <CtxItem
      disabled={repo.busy}
      onclick={() => {
        rebaseBase = m.oid;
        commitMenu = null;
      }}>Rebase children…</CtxItem
    >
    <CtxSep />
    <CtxItem
      onclick={() => {
        copyText(m.oid, 'Commit SHA copied');
        commitMenu = null;
      }}>Copy SHA</CtxItem
    >
    <CtxItem
      onclick={() => {
        copyText(m.shortOid, 'Short SHA copied');
        commitMenu = null;
      }}>Copy short SHA</CtxItem
    >
    <CtxItem
      onclick={() => {
        copyText(m.summary, 'Summary copied');
        commitMenu = null;
      }}>Copy summary</CtxItem
    >
  </ContextMenu>
{/if}

{#if fileMenu}
  {@const m = fileMenu}
  <ContextMenu x={m.x} y={m.y} open onclose={() => (fileMenu = null)}>
    <CtxItem
      onclick={() => {
        copyText(m.path, 'Path copied');
        fileMenu = null;
      }}>Copy path</CtxItem
    >
  </ContextMenu>
{/if}

<RebaseDialog {repo} bind:base={rebaseBase} />

<style>
  .history {
    display: flex;
    height: 100%;
    min-height: 0;
  }

  .commit-pane {
    position: relative;
    display: flex;
    flex-direction: column;
    flex-shrink: 0;
    /* Width is the user's (resizable, remembered); always leave the commit
       detail some room. */
    max-width: calc(100% - 240px);
    /* Same treatment as the changes file list: themed background, divided
       from the commit detail by a line. */
    border-right: 1px solid var(--color-border);
  }

  .history-toolbar {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    padding: var(--spacing-2) var(--spacing-3);
    border-bottom: 1px solid var(--color-border);
  }

  .loading {
    display: inline-flex;
    align-items: center;
    gap: var(--spacing-1);
    font-size: var(--font-size-xs);
    color: var(--color-text-muted);
  }

  .commit-scroll {
    flex: 1;
    overflow: auto;
  }

  .commit-rows {
    position: relative;
  }

  .graph-layer {
    position: absolute;
    top: 0;
    left: var(--spacing-2);
    pointer-events: none;
  }

  .rows {
    list-style: none;
  }
  .rows.with-graph .commit-row {
    /* Content starts just past the graph (which sits at spacing-2 from the
       left), so ref badges never sit under it and messages line up. */
    padding-left: calc(var(--spacing-2) + var(--graph-w, 0px) + var(--spacing-1));
  }

  .commit-row {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    width: 100%;
    padding: 0 var(--spacing-3);
    text-align: left;
  }
  .commit-row:hover {
    background: var(--list-row-hover);
  }
  /* Selected-row styling is centralised in base.css (role/aria-selected). */

  .summary {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-md);
  }
  .meta {
    flex-shrink: 0;
    font-family: var(--font-family-mono);
    font-size: var(--font-size-xs);
    color: var(--color-text-muted);
  }

  .ref {
    flex-shrink: 0;
    padding: 0 5px;
    border-radius: var(--radius-sm);
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-medium);
  }
  .ref.head {
    background: var(--color-success-subtle);
    color: var(--color-success);
  }
  .ref.localBranch {
    background: var(--color-ref-branch-bg);
    color: var(--color-ref-branch-text);
  }
  .ref.remoteBranch {
    background: var(--color-ref-remote-bg);
    color: var(--color-ref-remote-text);
  }
  .ref.tag {
    background: var(--color-ref-tag-bg);
    color: var(--color-ref-tag-text);
  }

  .detail-pane {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-width: 0;
  }

  .detail-header {
    padding: var(--spacing-3);
    border-bottom: 1px solid var(--color-border);
  }
  .detail-summary {
    font-weight: var(--font-weight-semibold);
    font-size: var(--font-size-md);
  }
  .sig-badge {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    margin-left: var(--spacing-2);
    padding: 0 6px;
    border-radius: var(--radius-sm);
    background: var(--color-success-subtle);
    color: var(--color-success);
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-normal);
  }
  .detail-meta {
    color: var(--color-text-muted);
    font-size: var(--font-size-sm);
    margin-top: var(--spacing-1);
  }
  .detail-oid {
    color: var(--color-text-disabled);
    font-size: var(--font-size-xs);
    margin-top: var(--spacing-1);
  }
  .detail-body {
    margin-top: var(--spacing-2);
    white-space: pre-wrap;
    font-family: var(--font-family-mono);
    font-size: var(--font-size-md);
    color: var(--color-text-secondary);
  }

  .detail-ops {
    display: flex;
    gap: var(--spacing-2);
    margin-top: var(--spacing-3);
  }
  .op-btn {
    padding: var(--spacing-1) var(--spacing-3);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-sm);
    background: var(--color-bg-primary);
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .op-btn:hover:not(:disabled) {
    background: var(--color-bg-hover);
    color: var(--color-text-primary);
  }
  .op-btn:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }

  .detail-files {
    max-height: 30%;
    overflow-y: auto;
    border-bottom: 1px solid var(--color-border);
  }
  .detail-file {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    width: 100%;
    height: var(--row-height);
    padding: 0 var(--spacing-3);
    text-align: left;
  }
  .detail-file:hover {
    background: var(--list-row-hover);
  }
  /* Selected-row styling is centralised in base.css (role/aria-selected). */
  .detail-file-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-md);
  }
  .glyph {
    width: 14px;
    text-align: center;
    font-family: var(--font-family-mono);
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
  }
  .glyph.new {
    color: var(--color-success);
  }
  .glyph.modified {
    color: var(--color-warning);
  }
  .glyph.deleted {
    color: var(--color-danger);
  }

  .detail-diff {
    flex: 1;
    min-height: 0;
  }

  .placeholder {
    padding: var(--spacing-6);
    color: var(--color-text-muted);
  }

  .mono {
    font-family: var(--font-family-mono);
  }
</style>
