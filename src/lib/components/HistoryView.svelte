<script lang="ts">
  import type { RepoStore } from '$lib/stores/repo.svelte';
  import type { FileDiff } from '$lib/types';
  import CommitGraph from './CommitGraph.svelte';
  import DiffViewer from './DiffViewer.svelte';
  import RebaseDialog from './RebaseDialog.svelte';

  let { repo }: { repo: RepoStore } = $props();

  const ROW_HEIGHT = 28;

  let graphMode = $state<'graph' | 'list'>('graph');
  let selectedFile = $state<string | null>(null);
  let rebaseBase = $state<string | null>(null);

  const commits = $derived(repo.graph?.commits ?? []);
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
</script>

<div class="history">
  <div class="commit-pane">
    <div class="history-toolbar">
      <div class="mode-toggle" role="group" aria-label="History layout">
        <button class:active={graphMode === 'graph'} onclick={() => (graphMode = 'graph')}>
          Graph
        </button>
        <button class:active={graphMode === 'list'} onclick={() => (graphMode = 'list')}>
          List
        </button>
      </div>
      {#if repo.graphLoading}<span class="loading">Loading…</span>{/if}
    </div>

    <div class="commit-scroll">
      {#if commits.length === 0 && !repo.graphLoading}
        <div class="placeholder">No commits yet.</div>
      {:else}
        <div class="commit-rows" style={`position: relative;`}>
          {#if graphMode === 'graph' && repo.graph}
            <div class="graph-layer">
              <CommitGraph graph={repo.graph} rowHeight={ROW_HEIGHT} />
            </div>
          {/if}
          <ul class="rows" class:with-graph={graphMode === 'graph'} aria-label="Commit history">
            {#each commits as commit (commit.oid)}
              <li>
                <button
                  class="commit-row"
                  class:selected={repo.selectedCommit === commit.oid}
                  aria-label={`Commit ${commit.shortOid}: ${commit.summary}, by ${commit.author}`}
                  aria-pressed={repo.selectedCommit === commit.oid}
                  style={`height: ${ROW_HEIGHT}px`}
                  onclick={() => pick(commit.oid)}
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
  </div>

  <div class="detail-pane">
    {#if detail}
      <div class="detail-header selectable">
        <div class="detail-summary">
          {detail.info.summary}
          {#if detail.signature?.signed}
            <span class="sig-badge" title={`Signed (${detail.signature.kind ?? 'unknown'})`}
              >🔑 {detail.signature.kind ?? 'signed'}</span
            >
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
      <div class="detail-files">
        {#each detail.diffs as d (d.path)}
          <button
            class="detail-file"
            class:selected={selectedFile === d.path}
            onclick={() => (selectedFile = d.path)}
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

<RebaseDialog {repo} bind:base={rebaseBase} />

<style>
  .history {
    display: flex;
    height: 100%;
    min-height: 0;
  }

  .commit-pane {
    display: flex;
    flex-direction: column;
    width: 44%;
    min-width: 320px;
    border-right: 1px solid var(--color-border);
  }

  .history-toolbar {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    padding: var(--spacing-2) var(--spacing-3);
    border-bottom: 1px solid var(--color-border);
  }

  .mode-toggle {
    display: flex;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-sm);
    overflow: hidden;
  }
  .mode-toggle button {
    padding: 2px var(--spacing-3);
    font-size: var(--font-size-sm);
    color: var(--color-text-muted);
  }
  .mode-toggle button.active {
    background: var(--color-accent);
    color: var(--color-text-on-accent);
  }

  .loading {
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
    /* Leave room for the graph overlay; padding computed generously. */
    padding-left: 8px;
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
  .commit-row.selected {
    background: var(--list-row-selected);
  }

  .rows.with-graph {
    /* Shift text right of the graph via a spacer margin. */
    margin-left: 0;
  }
  .rows.with-graph .summary {
    margin-left: 90px;
  }

  .summary {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-sm);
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
    font-size: var(--font-size-sm);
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
  .detail-file.selected {
    background: var(--list-row-selected);
  }
  .detail-file-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-sm);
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
