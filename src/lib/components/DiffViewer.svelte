<script lang="ts">
  import type { DiffHunk, DiffLine, DiffViewerActions, FileDiff } from '$lib/types';
  import { languageForPath, highlightLine } from '$lib/highlight';
  import ContextMenu from '$lib/components/ui/ContextMenu.svelte';
  import CtxItem from '$lib/components/ui/CtxItem.svelte';
  import CtxSep from '$lib/components/ui/CtxSep.svelte';
  import Checkbox from '$lib/components/ui/Checkbox.svelte';
  import ConfirmDialog from '$lib/components/ui/ConfirmDialog.svelte';
  import { usePreferences } from '$lib/stores/preferences.svelte';
  import { copyText } from '$lib/util/os';
  import { handleListKeydown, focusListItem } from '$lib/util/listNav';

  const prefs = usePreferences();

  let {
    diff,
    view = 'unified',
    actions = null,
    busy = false,
  }: {
    diff: FileDiff | null;
    view?: 'unified' | 'split';
    actions?: DiffViewerActions | null;
    busy?: boolean;
  } = $props();

  const language = $derived(diff ? languageForPath(diff.path) : null);

  let lineMenu = $state<{ x: number; y: number; content: string } | null>(null);

  function isChange(line: DiffLine): boolean {
    return line.kind === 'addition' || line.kind === 'deletion';
  }

  // ── Line selection (for context-menu discard) ────────────────────────────────
  // Independent of the staging checkboxes: click changed lines to select a range,
  // then right-click → Discard. Keyed `${hunkIndex}:${lineIndex}`.
  let selected = $state<Set<string>>(new Set());
  const key = (h: number, l: number) => `${h}:${l}`;
  const selectedCount = $derived(selected.size);

  // Clear the selection whenever the shown file changes.
  $effect(() => {
    void diff?.path;
    selected = new Set();
  });

  function toggleSelect(h: number, l: number, line: DiffLine) {
    if (!actions || !isChange(line)) return;
    const k = key(h, l);
    const next = new Set(selected);
    if (next.has(k)) next.delete(k);
    else next.add(k);
    selected = next;
  }

  function openLineMenu(e: MouseEvent, h: number, l: number, line: DiffLine) {
    e.preventDefault();
    // Right-clicking a changed line that isn't part of the selection targets just
    // that line (GitHub Desktop-style); an existing selection is kept otherwise.
    if (isChange(line) && !selected.has(key(h, l))) {
      selected = new Set([key(h, l)]);
    }
    lineMenu = { x: e.clientX, y: e.clientY, content: line.content.replace(/\n$/, '') };
  }

  /** Group the current line selection into per-hunk ordinals. */
  function selectionByHunk(): { hunk: number; lines: number[] }[] {
    const byHunk = new Map<number, number[]>();
    for (const k of selected) {
      const [h, l] = k.split(':').map(Number);
      const arr = byHunk.get(h) ?? [];
      arr.push(l);
      byHunk.set(h, arr);
    }
    return [...byHunk].map(([hunk, lines]) => ({ hunk, lines }));
  }

  // A snapshot of the selection awaiting discard confirmation.
  let pendingDiscard = $state<{ hunk: number; lines: number[] }[] | null>(null);
  const pendingDiscardCount = $derived(
    pendingDiscard?.reduce((n, s) => n + s.lines.length, 0) ?? 0,
  );

  function discardSelected() {
    if (!actions || busy || selected.size === 0) return;
    const sels = selectionByHunk();
    lineMenu = null;
    if (prefs.current.confirmBeforeDiscard) pendingDiscard = sels;
    else applyDiscard(sels);
  }

  function applyDiscard(sels: { hunk: number; lines: number[] }[]) {
    actions?.discardLines(sels);
    selected = new Set();
    pendingDiscard = null;
  }

  function sign(kind: string): string {
    return kind === 'addition' ? '+' : kind === 'deletion' ? '-' : ' ';
  }

  // ── GitHub Desktop-style per-line staging ────────────────────────────────────
  // The checkbox state is the line's `staged` flag from the combined diff; there
  // is no separate local selection. Toggling sends the full desired selection and
  // the backend rebuilds the index as HEAD + checked, so rows never move.

  /** Build the full staged selection, deciding each changed line via `want`. */
  function buildSelections(
    want: (_hi: number, _li: number, _line: DiffLine) => boolean,
  ): { hunk: number; lines: number[] }[] {
    const out: { hunk: number; lines: number[] }[] = [];
    if (!diff) return out;
    diff.hunks.forEach((hunk, hi) => {
      const lines: number[] = [];
      hunk.lines.forEach((line, li) => {
        if (isChange(line) && want(hi, li, line)) lines.push(li);
      });
      if (lines.length) out.push({ hunk: hi, lines });
    });
    return out;
  }

  function toggleLineStaged(thi: number, tli: number, line: DiffLine) {
    if (!actions || busy || !isChange(line)) return;
    const sels = buildSelections((hi, li, l) => (hi === thi && li === tli ? !l.staged : l.staged));
    actions.setStaged(sels);
  }

  function changedLines(hunk: DiffHunk): DiffLine[] {
    return hunk.lines.filter(isChange);
  }
  function hunkChecked(hunk: DiffHunk): boolean {
    const c = changedLines(hunk);
    return c.length > 0 && c.every((l) => l.staged);
  }
  function hunkIndeterminate(hunk: DiffHunk): boolean {
    const c = changedLines(hunk);
    const n = c.filter((l) => l.staged).length;
    return n > 0 && n < c.length;
  }

  function toggleHunkStaged(thi: number, hunk: DiffHunk) {
    if (!actions || busy) return;
    const target = !hunkChecked(hunk);
    const sels = buildSelections((hi, li, l) => (hi === thi ? target : l.staged));
    actions.setStaged(sels);
  }

  // ── Keyboard line navigation (unified view) ──────────────────────────────────
  // Lines are roving-focus items so you can move with ↑/↓ and stage the focused
  // line with Space. Split view keeps whole-panel focus (no per-line nav).
  let diffEl = $state<HTMLElement>();
  let cursor = $state<{ hi: number; li: number } | null>(null);
  let lastPath = $state<string | null>(null);

  const navLines = $derived.by(() => {
    const out: { hi: number; li: number; line: DiffLine }[] = [];
    diff?.hunks.forEach((hunk, hi) => hunk.lines.forEach((line, li) => out.push({ hi, li, line })));
    return out;
  });
  // Flat index of the first line of each hunk, so a (hi, li) maps to a nav index.
  const hunkOffsets = $derived.by(() => {
    const offs: number[] = [];
    let acc = 0;
    diff?.hunks.forEach((h, hi) => {
      offs[hi] = acc;
      acc += h.lines.length;
    });
    return offs;
  });
  const cursorIndex = $derived.by(() => {
    const c = cursor;
    return c ? navLines.findIndex((n) => n.hi === c.hi && n.li === c.li) : -1;
  });
  const navIndexOf = (hi: number, li: number) => (hunkOffsets[hi] ?? 0) + li;

  // On file change, place the cursor on the first changed line (else the top),
  // so entering the diff lands somewhere useful. Guarded by path so staging a
  // line (which reloads the diff) doesn't yank the cursor back to the top.
  $effect(() => {
    const p = diff?.path ?? null;
    if (p === lastPath) return;
    lastPath = p;
    const first = navLines.findIndex((n) => isChange(n.line));
    const idx = first >= 0 ? first : 0;
    cursor = navLines[idx] ? { hi: navLines[idx].hi, li: navLines[idx].li } : null;
  });

  function onDiffKeydown(e: KeyboardEvent) {
    if (view !== 'unified' || navLines.length === 0) return;
    handleListKeydown(e, {
      count: navLines.length,
      index: cursorIndex,
      select: (i) => {
        cursor = { hi: navLines[i].hi, li: navLines[i].li };
        focusListItem(diffEl, i);
      },
      // Space stages/unstages the focused line — only when staging is available,
      // so read-only diffs keep Space's native scroll.
      toggle: actions
        ? (i) => {
            const n = navLines[i];
            if (isChange(n.line)) toggleLineStaged(n.hi, n.li, n.line);
          }
        : undefined,
    });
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

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div
  class="diff-viewer selectable"
  role="region"
  aria-label={diff ? `Diff for ${diff.path}` : 'Diff viewer'}
  tabindex="-1"
  data-focus-target
  bind:this={diffEl}
  onkeydown={onDiffKeydown}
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
          {#if actions}
            <span class="hunk-check">
              <Checkbox
                size="sm"
                checked={hunkChecked(hunk)}
                indeterminate={hunkIndeterminate(hunk)}
                disabled={busy}
                aria-label={`Stage all changes in hunk ${hi + 1}`}
                onchange={() => toggleHunkStaged(hi, hunk)}
              />
            </span>
          {/if}
          <span class="hunk-title mono">{hunk.header.trimEnd()}</span>
        </div>

        {#if view === 'split'}
          <table class="diff-table split">
            <tbody>
              {#each splitRows(hunk.lines) as row, ri (ri)}
                <tr>
                  {#if actions}
                    <td class="check-cell">
                      {#if row.left && isChange(row.left.line)}
                        <Checkbox
                          size="sm"
                          checked={row.left.line.staged}
                          disabled={busy}
                          aria-label={`Stage line ${row.left.line.oldLineno ?? ''}`}
                          onchange={() =>
                            row.left && toggleLineStaged(hi, row.left.index, row.left.line)}
                        />
                      {/if}
                    </td>
                  {/if}
                  <td class="lineno">{row.left?.line.oldLineno ?? ''}</td>
                  <td
                    class="line {row.left?.line.kind ?? 'empty'}"
                    class:selected={row.left && selected.has(key(hi, row.left.index))}
                    class:selectable-line={actions && row.left && isChange(row.left.line)}
                    onclick={() => row.left && toggleSelect(hi, row.left.index, row.left.line)}
                    oncontextmenu={(e) =>
                      row.left && openLineMenu(e, hi, row.left.index, row.left.line)}
                    >{#if row.left}{@html highlightLine(
                        row.left.line.content.replace(/\n$/, ''),
                        language,
                      )}{/if}</td
                  >
                  {#if actions}
                    <td class="check-cell">
                      {#if row.right && isChange(row.right.line)}
                        <Checkbox
                          size="sm"
                          checked={row.right.line.staged}
                          disabled={busy}
                          aria-label={`Stage line ${row.right.line.newLineno ?? ''}`}
                          onchange={() =>
                            row.right && toggleLineStaged(hi, row.right.index, row.right.line)}
                        />
                      {/if}
                    </td>
                  {/if}
                  <td class="lineno">{row.right?.line.newLineno ?? ''}</td>
                  <td
                    class="line {row.right?.line.kind ?? 'empty'}"
                    class:selected={row.right && selected.has(key(hi, row.right.index))}
                    class:selectable-line={actions && row.right && isChange(row.right.line)}
                    onclick={() => row.right && toggleSelect(hi, row.right.index, row.right.line)}
                    oncontextmenu={(e) =>
                      row.right && openLineMenu(e, hi, row.right.index, row.right.line)}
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
                  data-nav-index={navIndexOf(hi, li)}
                  tabindex={cursorIndex === navIndexOf(hi, li) ? 0 : -1}
                  aria-label={`${
                    line.kind === 'addition' ? 'Added' : line.kind === 'deletion' ? 'Removed' : ''
                  } line ${line.newLineno ?? line.oldLineno ?? ''}${
                    actions && isChange(line)
                      ? line.staged
                        ? ', staged, press Space to unstage'
                        : ', press Space to stage'
                      : ''
                  }`}
                  onclick={() => toggleSelect(hi, li, line)}
                  oncontextmenu={(e) => openLineMenu(e, hi, li, line)}
                >
                  {#if actions}
                    <td class="check-cell" onclick={(e) => e.stopPropagation()}>
                      {#if isChange(line)}
                        <Checkbox
                          size="sm"
                          checked={line.staged}
                          disabled={busy}
                          aria-label={`Stage line ${line.newLineno ?? line.oldLineno ?? ''}`}
                          onchange={() => toggleLineStaged(hi, li, line)}
                        />
                      {/if}
                    </td>
                  {/if}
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
      {#if actions && selectedCount > 0}
        <CtxItem danger disabled={busy} onclick={discardSelected}>
          Discard {selectedCount} line{selectedCount === 1 ? '' : 's'}
        </CtxItem>
        <CtxSep />
      {/if}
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

  {#if pendingDiscard}
    {@const sels = pendingDiscard}
    <ConfirmDialog
      title="Discard lines"
      message={`Discard ${pendingDiscardCount} selected line${
        pendingDiscardCount === 1 ? '' : 's'
      }? This reverts them to their last committed state and cannot be undone.`}
      confirmText="Discard"
      danger
      onconfirm={() => applyDiscard(sels)}
      oncancel={() => (pendingDiscard = null)}
    />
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
  /* Keyboard-focus styling (entered via ← / → panel navigation) is defined
     globally in base.css via [data-focus-target]. */

  .placeholder {
    padding: var(--spacing-6);
    color: var(--color-text-muted);
    font-family: var(--font-family-ui);
  }

  .diff-header {
    position: sticky;
    top: 0;
    padding: var(--spacing-2) var(--spacing-3);
    background: var(--color-bg-primary);
    -webkit-backdrop-filter: var(--glass-blur);
    backdrop-filter: var(--glass-blur);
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
  .hunk-check {
    display: inline-flex;
    align-items: center;
  }
  .hunk-title {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .diff-table {
    width: 100%;
    border-collapse: collapse;
  }

  .check-cell {
    width: 26px;
    min-width: 26px;
    padding: 1px 0 0 var(--spacing-2);
    text-align: center;
    vertical-align: top;
    user-select: none;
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

  /* Keyboard-focused line (↑/↓ navigation) — a left accent bar plus a soft tint
     that layers over the added/removed colours (the row keeps its diff colour
     underneath), matching the app's list-selection style. No harsh outline box.
     Space stages/unstages this line. */
  .diff-viewer .line-row:focus {
    outline: none;
    box-shadow: inset 2px 0 0 var(--color-accent);
    background-image: linear-gradient(var(--color-accent-subtle), var(--color-accent-subtle));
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
