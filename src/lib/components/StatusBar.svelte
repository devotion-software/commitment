<script lang="ts">
  import type { RepoStore } from '$lib/stores/repo.svelte';
  import ArrowIcon from '$lib/components/icons/ArrowIcon.svelte';

  let { repo }: { repo: RepoStore } = $props();

  const status = $derived(repo.status);
</script>

<div class="status-bar">
  <span class="branch">
    <span class="glyph">⎇</span>
    {status?.branch ?? (status?.detached ? 'detached HEAD' : '—')}
  </span>
  {#if status?.upstream}
    <span class="divergence" title={`Upstream: ${status.upstream}`}>
      {#if status.ahead > 0}<span class="ahead"
          ><ArrowIcon direction="up" width={10} height={10} />{status.ahead}</span
        >{/if}
      {#if status.behind > 0}<span class="behind"
          ><ArrowIcon direction="down" width={10} height={10} />{status.behind}</span
        >{/if}
      {#if status.ahead === 0 && status.behind === 0}<span class="synced">in sync</span>{/if}
    </span>
  {/if}

  {#if repo.inConflict}
    <span class="conflict-tag"
      >{repo.operation.kind} · {repo.operation.conflicted.length} conflicts</span
    >
  {/if}

  <span class="spacer"></span>

  {#if repo.busy}
    <span class="working">Working…</span>
  {:else if repo.error}
    <span class="err" title={repo.error}>{repo.error}</span>
  {/if}
</div>

<style>
  .status-bar {
    display: flex;
    align-items: center;
    gap: var(--spacing-3);
    height: var(--statusbar-height);
    padding: 0 var(--spacing-3);
    background: var(--color-bg-secondary);
    border-top: 1px solid var(--color-border);
    font-size: var(--font-size-xs);
    color: var(--color-text-muted);
  }

  .branch {
    display: flex;
    align-items: center;
    gap: var(--spacing-1);
    color: var(--color-text-secondary);
  }
  .glyph {
    opacity: 0.7;
  }

  .divergence {
    display: flex;
    gap: var(--spacing-1);
  }
  .ahead {
    display: inline-flex;
    align-items: center;
    gap: 1px;
    color: var(--color-success);
  }
  .behind {
    display: inline-flex;
    align-items: center;
    gap: 1px;
    color: var(--color-warning);
  }

  .spacer {
    flex: 1;
  }

  .conflict-tag {
    padding: 0 var(--spacing-2);
    border-radius: var(--radius-sm);
    background: var(--color-warning-subtle);
    color: var(--color-warning);
    text-transform: capitalize;
  }

  .working {
    color: var(--color-accent);
  }
  .err {
    color: var(--color-danger);
    max-width: 50%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
