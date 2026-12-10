<!--
  InlinePreview — the first few lines of a file's diff, unfolded under its row
  in the Changes view when the diff panel is closed (SPEC §3.3), with a button
  to open the full diff.
-->
<script lang="ts">
  import type { FileDiff, DiffLine } from '$lib/types';
  import ActionButton from '$lib/components/ui/ActionButton.svelte';
  import { highlightBlock, languageForPath } from '$lib/highlight';

  interface Props {
    /** The file's diff, or null while it loads. */
    diff: FileDiff | null;
    /** "Open full diff" (its button shows only when given). */
    onOpenFull?: () => void;
  }

  let { diff, onOpenFull }: Props = $props();

  /** How many diff lines the preview shows. */
  const PREVIEW_LINES = 5;

  /** Lines from just before the first change, so the preview starts where
   *  something happened rather than on unchanged context. */
  const lines = $derived.by<DiffLine[]>(() => {
    if (!diff) return [];
    const all = diff.hunks.flatMap((h) => h.lines);
    const first = all.findIndex((l) => l.kind !== 'context');
    const start = Math.max(0, first - 1);
    return all.slice(start, start + PREVIEW_LINES);
  });

  const html = $derived(
    highlightBlock(
      lines.map((l) => l.content.replace(/\n$/, '')),
      diff ? languageForPath(diff.path) : null,
    ),
  );
  /** A wholly new or deleted file: its lines stay plain, not all green. */
  const wholeFile = $derived(diff?.status === 'new' || diff?.status === 'deleted');

  const marker = (l: DiffLine) => (l.kind === 'addition' ? '+' : l.kind === 'deletion' ? '−' : ' ');
</script>

<div class="preview">
  {#if !diff}
    <p class="note">Loading…</p>
  {:else if diff.binary}
    <p class="note">Binary file — no line changes to show.</p>
  {:else if lines.length === 0}
    <p class="note">No line changes.</p>
  {:else}
    <div class="code code-hl" class:whole-file={wholeFile} aria-label="Diff preview">
      {#each lines as line, i (i)}
        <div class="line {line.kind}">
          <span class="mark" aria-hidden="true">{marker(line)}</span>
          <span class="text">{@html html[i]}</span>
        </div>
      {/each}
    </div>
  {/if}
  {#if onOpenFull}
    <div class="foot">
      <ActionButton chord="Shift+Enter" onclick={onOpenFull}>Open full diff</ActionButton>
    </div>
  {/if}
</div>

<style>
  .preview {
    padding: 6px 0 var(--spacing-1);
    background: var(--color-bg-tertiary);
    border-top: 1px solid var(--color-border);
    border-bottom: 1px solid var(--color-border);
  }

  .code {
    font-family: var(--font-family-mono);
    font-size: var(--font-size-sm);
    line-height: 1.65;
    overflow-x: auto;
  }
  .line {
    display: flex;
    gap: 6px;
    padding: 0 var(--spacing-4);
    color: var(--color-diff-context-text);
  }
  /* The tint and the mark say what changed; the code keeps its colours. */
  .line.addition {
    background: var(--color-diff-added-bg);
    color: var(--color-diff-changed-text);
  }
  .line.deletion {
    background: var(--color-diff-removed-bg);
    color: var(--color-diff-changed-text);
  }
  .mark {
    width: 14px;
    flex-shrink: 0;
  }
  .line.addition .mark {
    color: var(--color-diff-added-text);
  }
  .line.deletion .mark {
    color: var(--color-diff-removed-text);
  }
  .whole-file .line.addition,
  .whole-file .line.deletion {
    background: none;
    color: var(--color-diff-context-text);
  }
  .text {
    white-space: pre;
  }

  .note {
    margin: 0;
    padding: 2px 18px;
    font-size: var(--font-size-sm);
    color: var(--color-text-faint);
  }

  .foot {
    display: flex;
    gap: var(--spacing-2);
    padding: var(--spacing-2) 18px var(--spacing-1);
  }
</style>
