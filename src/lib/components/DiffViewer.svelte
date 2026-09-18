<script lang="ts">
  import type { DiffLine, DiffViewerActions, FileDiff } from '$lib/types';
  import { languageForPath, highlightLine } from '$lib/highlight';
  import ContextMenu from '$lib/components/ui/ContextMenu.svelte';
  import CtxItem from '$lib/components/ui/CtxItem.svelte';
  import CtxSep from '$lib/components/ui/CtxSep.svelte';
  import { copyText } from '$lib/util/os';

  let lineMenu = $state<{ x: number; y: number; content: string } | null>(null);

  function openLineMenu(e: MouseEvent, line: DiffLine) {
    e.preventDefault();
    lineMenu = { x: e.clientX, y: e.clientY, content: line.content.replace(/\n$/, '') };
  }

  let {
    diff,
    view = 'unified',
    actions = null,
  }: {
    diff: FileDiff | null;
    view?: 'unified' | 'split';
    actions?: DiffViewerActions | null;
  } = $props();

  const language = $derived(diff ? languageForPath(diff.path) : null);
  const primaryLabel = $derived(actions?.side === 'staged' ? 'Unstage' : 'Stage');

  // Selected changed lines, keyed `${hunkIndex}:${lineIndex}`.
  let selected = $state<Set<string>>(new Set());

  // Reset selection whenever the shown file/side changes.
  $effect(() => {
    // Touch the identifying fields so the effect re-runs on change.
    void diff?.path;
    void actions?.side;
    selected = new Set();
  });

  const key = (h: number, l: number) => `${h}:${l}`;

  const selectedCount = $derived(selected.size);

  function isChange(line: DiffLine): boolean {
    return line.kind === 'addition' || line.kind === 'deletion';
  }

  function toggleLine(h: number, l: number, line: DiffLine) {
    if (!actions || !isChange(line)) return;
    const k = key(h, l);
    const next = new Set(selected);
    if (next.has(k)) next.delete(k);
    else next.add(k);
    selected = next;
  }

  /** Group the current selection into { hunkIndex → lineIndices[] }. */
  function selectionByHunk(): Map<number, number[]> {
    const map = new Map<number, number[]>();
    for (const k of selected) {
      const [h, l] = k.split(':').map(Number);
      const arr = map.get(h) ?? [];
      arr.push(l);
      map.set(h, arr);
    }
    return map;
  }

  function applySelected(discard: boolean) {
    if (!actions) return;
    const byHunk = selectionByHunk();
    for (const [h, lines] of byHunk) {
      if (discard) actions.onDiscardLines?.(h, lines);
      else actions.onLines(h, lines);
    }
    selected = new Set();
  }

  function sign(kind: string): string {
    return kind === 'addition' ? '+' : kind === 'deletion' ? '-' : ' ';
  }

  interface SplitRow {
    left: { line: DiffLine; index: number } | null;
    right: { line: DiffLine; index: number } | null;
  }

  /** Build side-by-side rows for a hunk, pairing deletions with additions. */
  function splitRows(lines: DiffLine[]): SplitRow[] {
    const rows: SplitRow[] = [];
    let i = 0;
    while (i < lines.length) {
      const line = lines[i];
      if (line.kind === 'context') {
        rows.push({ left: { line, index: i }, right: { line, index: i } });
        i += 1;
        continue;
      }
      // Collect a run of deletions then additions.
      const dels: { line: DiffLine; index: number }[] = [];
      const adds: { line: DiffLine; index: number }[] = [];
      while (i < lines.length && lines[i].kind === 'deletion') {
        dels.push({ line: lines[i], index: i });
        i += 1;
      }
      while (i < lines.length && lines[i].kind === 'addition') {
        adds.push({ line: lines[i], index: i });
        i += 1;
      }
      const n = Math.max(dels.length, adds.length);
      for (let k = 0; k < n; k += 1) {
        rows.push({ left: dels[k] ?? null, right: adds[k] ?? null });
      }
    }
    return rows;
  }
</script>

<div
  class="diff-viewer selectable"
  role="region"
  aria-label={diff ? `Diff for ${diff.path}` : 'Diff viewer'}
>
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

    {#each diff.hunks as hunk, hi (hi)}
      <div class="hunk">
        <div class="hunk-bar">
          <span class="hunk-title mono">{hunk.header.trimEnd()}</span>
          {#if actions}
            <span class="hunk-actions">
              <button class="mini" onclick={() => actions.onHunk(hi)}>{primaryLabel} hunk</button>
              {#if actions.onDiscardHunk}
                <button class="mini danger" onclick={() => actions.onDiscardHunk?.(hi)}
                  >Discard hunk</button
                >
              {/if}
            </span>
          {/if}
        </div>

        {#if view === 'split'}
          <table class="diff-table split">
            <tbody>
              {#each splitRows(hunk.lines) as row, ri (ri)}
                <tr>
                  <td class="lineno">{row.left?.line.oldLineno ?? ''}</td>
                  <td
                    class="line {row.left?.line.kind ?? 'empty'}"
                    class:selected={row.left && selected.has(key(hi, row.left.index))}
                    class:selectable-line={row.left && isChange(row.left.line)}
                    onclick={() => row.left && toggleLine(hi, row.left.index, row.left.line)}
                    oncontextmenu={(e) => row.left && openLineMenu(e, row.left.line)}
                    >{#if row.left}{@html highlightLine(
                        row.left.line.content.replace(/\n$/, ''),
                        language,
                      )}{/if}</td
                  >
                  <td class="lineno">{row.right?.line.newLineno ?? ''}</td>
                  <td
                    class="line {row.right?.line.kind ?? 'empty'}"
                    class:selected={row.right && selected.has(key(hi, row.right.index))}
                    class:selectable-line={row.right && isChange(row.right.line)}
                    onclick={() => row.right && toggleLine(hi, row.right.index, row.right.line)}
                    oncontextmenu={(e) => row.right && openLineMenu(e, row.right.line)}
                    >{#if row.right}{@html highlightLine(
                        row.right.line.content.replace(/\n$/, ''),
                        language,
                      )}{/if}</td
                  >
                </tr>
              {/each}
            </tbody>
          </table>
        {:else}
          <table class="diff-table">
            <tbody>
              {#each hunk.lines as line, li (li)}
                <tr
                  class="line-row {line.kind}"
                  class:selected={selected.has(key(hi, li))}
                  class:selectable-line={actions && isChange(line)}
                  onclick={() => toggleLine(hi, li, line)}
                  oncontextmenu={(e) => openLineMenu(e, line)}
                >
                  <td class="lineno">{line.oldLineno ?? ''}</td>
                  <td class="lineno">{line.newLineno ?? ''}</td>
                  <td class="line"
                    ><span class="sign">{sign(line.kind)}</span>{@html highlightLine(
                      line.content.replace(/\n$/, ''),
                      language,
                    )}</td
                  >
                </tr>
              {/each}
            </tbody>
          </table>
        {/if}
      </div>
    {/each}
  {/if}

  {#if lineMenu}
    {@const m = lineMenu}
    <ContextMenu x={m.x} y={m.y} open onclose={() => (lineMenu = null)}>
      <CtxItem
        onclick={() => {
          copyText(m.content, 'Line copied');
          lineMenu = null;
        }}>Copy line</CtxItem
      >
      {#if diff}
        <CtxSep />
        <CtxItem
          onclick={() => {
            copyText(diff.path, 'Path copied');
            lineMenu = null;
          }}>Copy file path</CtxItem
        >
      {/if}
    </ContextMenu>
  {/if}

  {#if actions && selectedCount > 0}
    <div class="selection-bar">
      <span>{selectedCount} line{selectedCount === 1 ? '' : 's'} selected</span>
      <button class="mini" onclick={() => applySelected(false)}>{primaryLabel} lines</button>
      {#if actions.onDiscardLines}
        <button class="mini danger" onclick={() => applySelected(true)}>Discard lines</button>
      {/if}
      <button class="mini" onclick={() => (selected = new Set())}>Clear</button>
    </div>
  {/if}
</div>

<style>
  .diff-viewer {
    position: relative;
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
    z-index: 2;
  }

  .hunk-bar {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    padding: 2px var(--spacing-3);
    background: var(--color-diff-hunk-header-bg);
    color: var(--color-diff-hunk-header-text);
  }
  .hunk-title {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .hunk-actions {
    display: flex;
    gap: var(--spacing-1);
  }

  .mini {
    padding: 1px var(--spacing-2);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-sm);
    background: var(--color-bg-primary);
    font-size: var(--font-size-xs);
    color: var(--color-text-secondary);
    font-family: var(--font-family-ui);
  }
  .mini:hover {
    background: var(--color-bg-hover);
    color: var(--color-text-primary);
  }
  .mini.danger:hover {
    color: var(--color-danger);
    border-color: var(--color-danger);
  }

  .diff-table {
    width: 100%;
    border-collapse: collapse;
  }

  .lineno {
    width: 44px;
    min-width: 44px;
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

  .split .line {
    border-left: 1px solid var(--color-border);
    width: 50%;
  }

  .sign {
    display: inline-block;
    width: 1ch;
    user-select: none;
    opacity: 0.7;
  }

  .selectable-line {
    cursor: pointer;
  }
  .selectable-line:hover {
    outline: 1px solid var(--color-accent-subtle);
    outline-offset: -1px;
  }
  .selected {
    box-shadow: inset 2px 0 0 var(--color-accent);
    background: var(--color-accent-subtle) !important;
  }

  .line-row.addition,
  .line.addition {
    background: var(--color-diff-added-bg);
  }
  .line-row.addition .line,
  .line.addition {
    color: var(--color-diff-added-text);
  }

  .line-row.deletion,
  .line.deletion {
    background: var(--color-diff-removed-bg);
  }
  .line-row.deletion .line,
  .line.deletion {
    color: var(--color-diff-removed-text);
  }

  .line.empty {
    background: var(--color-bg-secondary);
  }

  .selection-bar {
    position: sticky;
    bottom: 0;
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    padding: var(--spacing-2) var(--spacing-3);
    background: var(--color-bg-overlay);
    border-top: 1px solid var(--color-border-strong);
    font-family: var(--font-family-ui);
    font-size: var(--font-size-sm);
    z-index: 2;
  }

  .mono {
    font-family: var(--font-family-mono);
  }

  /* highlight.js token colours mapped onto our theme tokens. */
  :global(.diff-viewer .hljs-keyword),
  :global(.diff-viewer .hljs-selector-tag),
  :global(.diff-viewer .hljs-built_in) {
    color: var(--color-accent);
  }
  :global(.diff-viewer .hljs-string),
  :global(.diff-viewer .hljs-attr) {
    color: var(--color-success);
  }
  :global(.diff-viewer .hljs-number),
  :global(.diff-viewer .hljs-literal) {
    color: var(--color-warning);
  }
  :global(.diff-viewer .hljs-comment) {
    color: var(--color-text-muted);
    font-style: italic;
  }
  :global(.diff-viewer .hljs-title),
  :global(.diff-viewer .hljs-function .hljs-title),
  :global(.diff-viewer .hljs-type) {
    color: var(--color-ref-remote-text);
  }
</style>
