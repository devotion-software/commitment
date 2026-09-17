<script lang="ts">
  import type { FileDiff } from '$lib/types';

  let { diff }: { diff: FileDiff | null } = $props();
</script>

<div class="diff-viewer selectable">
  {#if !diff}
    <div class="placeholder">Select a file to view its diff.</div>
  {:else if diff.binary}
    <div class="placeholder">Binary file — no textual diff available.</div>
  {:else if diff.hunks.length === 0}
    <div class="placeholder">No changes to display.</div>
  {:else}
    <div class="diff-header">
      {#if diff.oldPath && diff.oldPath !== diff.path}
        <span class="mono">{diff.oldPath} → {diff.path}</span>
      {:else}
        <span class="mono">{diff.path}</span>
      {/if}
    </div>
    <table class="diff-table">
      <tbody>
        {#each diff.hunks as hunk, hi (hi)}
          <tr class="hunk-header">
            <td class="lineno" aria-hidden="true"></td>
            <td class="lineno" aria-hidden="true"></td>
            <td class="line">{hunk.header.trimEnd()}</td>
          </tr>
          {#each hunk.lines as line, li (li)}
            <tr class="line-row {line.kind}">
              <td class="lineno">{line.oldLineno ?? ''}</td>
              <td class="lineno">{line.newLineno ?? ''}</td>
              <td class="line"
                ><span class="sign"
                  >{line.kind === 'addition' ? '+' : line.kind === 'deletion' ? '-' : ' '}</span
                >{line.content.replace(/\n$/, '')}</td
              >
            </tr>
          {/each}
        {/each}
      </tbody>
    </table>
  {/if}
</div>

<style>
  .diff-viewer {
    height: 100%;
    overflow: auto;
    background: var(--color-bg-primary);
    font-family: var(--font-family-mono);
    font-size: var(--font-size-sm);
  }

  .placeholder {
    padding: var(--spacing-6);
    color: var(--color-text-muted);
    font-family: var(--font-family-ui);
  }

  .diff-header {
    position: sticky;
    top: 0;
    padding: var(--spacing-2) var(--spacing-3);
    background: var(--color-bg-secondary);
    border-bottom: 1px solid var(--color-border);
    color: var(--color-text-secondary);
    z-index: 1;
  }

  .diff-table {
    width: 100%;
    border-collapse: collapse;
  }

  .lineno {
    width: 48px;
    min-width: 48px;
    text-align: right;
    padding: 0 var(--spacing-2);
    color: var(--color-text-disabled);
    user-select: none;
    vertical-align: top;
  }

  .line {
    white-space: pre-wrap;
    word-break: break-word;
    padding-right: var(--spacing-3);
    color: var(--color-diff-context-text);
  }

  .sign {
    display: inline-block;
    width: 1ch;
    user-select: none;
    opacity: 0.7;
  }

  .hunk-header .line {
    background: var(--color-diff-hunk-header-bg);
    color: var(--color-diff-hunk-header-text);
  }

  .line-row.addition {
    background: var(--color-diff-added-bg);
  }
  .line-row.addition .line {
    color: var(--color-diff-added-text);
  }
  .line-row.addition .lineno {
    background: var(--color-diff-added-gutter);
  }

  .line-row.deletion {
    background: var(--color-diff-removed-bg);
  }
  .line-row.deletion .line {
    color: var(--color-diff-removed-text);
  }
  .line-row.deletion .lineno {
    background: var(--color-diff-removed-gutter);
  }
</style>
