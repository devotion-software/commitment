<script lang="ts">
  import type { DiffHunk, DiffLine, DiffViewerActions, FileDiff } from '$lib/types';
  import { languageForPath, highlightLine } from '$lib/highlight';
  import ContextMenu from '$lib/components/ui/ContextMenu.svelte';
  import CtxItem from '$lib/components/ui/CtxItem.svelte';
  import CtxSep from '$lib/components/ui/CtxSep.svelte';
  import ConfirmDialog from '$lib/components/ui/ConfirmDialog.svelte';
  import CheckIcon from '$lib/components/icons/CheckIcon.svelte';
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

  // Line-number columns are sized to the widest number in this file (digits in
  // the monospace font), not a fixed width, so the gutter stays compact.
  const numberDigits = $derived.by(() => {
    let max = 0;
    for (const h of diff?.hunks ?? []) {
      for (const l of h.lines) max = Math.max(max, l.oldLineno ?? 0, l.newLineno ?? 0);
    }
    return Math.max(2, String(max).length);
  });

  function isChange(line: DiffLine): boolean {
    return line.kind === 'addition' || line.kind === 'deletion';
  }

  function sign(kind: string): string {
    return kind === 'addition' ? '+' : kind === 'deletion' ? '-' : ' ';
  }

  const key = (h: number, l: number) => `${h}:${l}`;

  // ── GitHub Desktop-style gutter staging ──────────────────────────────────────
  // The line-number gutter is the staging control: a changed line whose gutter
  // is filled (accent, with a check) is staged. Click the gutter to toggle one
  // line, drag down the gutter to set a run of lines, or click the hunk
  // header's gutter to toggle the whole hunk. The code itself is plain,
  // selectable text — there is no separate click-to-select.
  //
  // State is the line's `staged` flag from the combined diff (plus any pending
  // change, below); toggling sends the full desired selection and the backend
  // rebuilds the index as HEAD + checked, so rows never move.

  // ── Optimistic state ─────────────────────────────────────────────────────────
  // A staging change takes a round trip (rebuild the index, reload the diff).
  // To avoid the gutter snapping back to the old state in the meantime — the
  // flicker — the requested states are held in `pending` and drawn until every
  // in-flight request has finished, by which point the reloaded diff matches.
  let pending = $state<Map<string, boolean> | null>(null);
  let inFlight = 0;

  // A different file clears anything pending for the previous one.
  $effect.pre(() => {
    void diff?.path;
    pending = null;
  });

  /** The staged state to draw for a line: a drag preview, else a pending
   *  request, else the diff's own flag. */
  function shownStaged(hi: number, li: number, line: DiffLine): boolean {
    const k = key(hi, li);
    if (drag && drag.keys.has(k)) return drag.target;
    const p = pending?.get(k);
    return p ?? line.staged;
  }

  /** Send a new staged selection: `want` decides each changed line, starting
   *  from what's currently shown (so quick successive clicks build on each
   *  other rather than on a stale diff). */
  function applyStaged(want: (_hi: number, _li: number, _shown: boolean) => boolean) {
    if (!actions || !diff) return;
    const next = new Map(pending ?? []);
    const sels: { hunk: number; lines: number[] }[] = [];
    diff.hunks.forEach((hunk, hi) => {
      const lines: number[] = [];
      hunk.lines.forEach((line, li) => {
        if (!isChange(line)) return;
        const shown = shownStaged(hi, li, line);
        const staged = want(hi, li, shown);
        if (staged !== line.staged) next.set(key(hi, li), staged);
        else next.delete(key(hi, li));
        if (staged) lines.push(li);
      });
      if (lines.length) sels.push({ hunk: hi, lines });
    });
    pending = next;
    inFlight += 1;
    Promise.resolve(actions.setStaged(sels))
      .catch(() => {})
      .finally(() => {
        inFlight -= 1;
        // Once nothing is outstanding the reloaded diff is authoritative.
        if (inFlight === 0) pending = null;
      });
  }

  function toggleLineStaged(thi: number, tli: number, line: DiffLine) {
    if (!actions || !isChange(line)) return;
    applyStaged((hi, li, shown) => (hi === thi && li === tli ? !shown : shown));
  }

  function hunkState(hi: number, hunk: DiffHunk): { all: boolean; some: boolean } {
    let total = 0;
    let staged = 0;
    hunk.lines.forEach((line, li) => {
      if (!isChange(line)) return;
      total += 1;
      if (shownStaged(hi, li, line)) staged += 1;
    });
    return { all: total > 0 && staged === total, some: staged > 0 && staged < total };
  }

  function toggleHunkStaged(thi: number, hunk: DiffHunk) {
    if (!actions) return;
    const target = !hunkState(thi, hunk).all;
    applyStaged((hi, _li, shown) => (hi === thi ? target : shown));
  }

  // Drag-to-stage: pressing on a changed line's gutter sets the target state
  // (the opposite of that line's), and every changed gutter the pointer passes
  // over while held previews that state. Releasing applies it in one update.
  let drag = $state<{ target: boolean; keys: Set<string> } | null>(null);

  function gutterDown(e: PointerEvent, hi: number, li: number, line: DiffLine) {
    // Primary button only (`button` is 0 for it; secondary opens the menu).
    if (!actions || !isChange(line) || e.button > 0) return;
    e.preventDefault(); // don't start a text selection from the gutter
    drag = { target: !shownStaged(hi, li, line), keys: new Set([key(hi, li)]) };
    window.addEventListener('pointerup', endDrag, { once: true });
  }

  function gutterEnter(hi: number, li: number, line: DiffLine) {
    if (!drag || !isChange(line)) return;
    const k = key(hi, li);
    if (drag.keys.has(k)) return;
    drag = { target: drag.target, keys: new Set(drag.keys).add(k) };
  }

  function endDrag() {
    const d = drag;
    if (!d) return;
    // Apply before clearing the drag, so the pending state takes over from the
    // preview in the same update — no frame showing the old state.
    applyStaged((hi, li, shown) => (d.keys.has(key(hi, li)) ? d.target : shown));
    drag = null;
  }

  function gutterLabel(line: DiffLine, staged: boolean): string {
    const which =
      line.kind === 'deletion' ? `removed line ${line.oldLineno}` : `added line ${line.newLineno}`;
    return `${staged ? 'Unstage' : 'Stage'} ${which}`;
  }

  // ── Context menu: discard and copy ───────────────────────────────────────────
  let lineMenu = $state<{
    x: number;
    y: number;
    hi: number;
    li: number;
    line: DiffLine;
    selection: string;
  } | null>(null);

  function openLineMenu(e: MouseEvent, hi: number, li: number, line: DiffLine) {
    e.preventDefault();
    lineMenu = {
      x: e.clientX,
      y: e.clientY,
      hi,
      li,
      line,
      selection: window.getSelection()?.toString() ?? '',
    };
  }

  // Lines awaiting discard confirmation.
  let pendingDiscard = $state<{ sels: { hunk: number; lines: number[] }[]; what: string } | null>(
    null,
  );

  function requestDiscard(sels: { hunk: number; lines: number[] }[], what: string) {
    lineMenu = null;
    if (!actions || busy || sels.length === 0) return;
    if (prefs.current.confirmBeforeDiscard) pendingDiscard = { sels, what };
    else actions.discardLines(sels);
  }

  function discardLine(hi: number, li: number) {
    requestDiscard([{ hunk: hi, lines: [li] }], 'this line');
  }

  function discardHunk(hi: number) {
    if (!diff) return;
    const lines = diff.hunks[hi].lines.flatMap((l, li) => (isChange(l) ? [li] : []));
    requestDiscard([{ hunk: hi, lines }], `the ${lines.length} changed lines in this hunk`);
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
  style:--digits={numberDigits}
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
          <span class="hunk-title mono">{hunk.header.trimEnd()}</span>
        </div>

        {#if view === 'split'}
          {@const rows = splitRows(hunk.lines)}
          <table class="diff-table split">
            <tbody>
              {#each rows as row, ri (ri)}
                <tr>
                  {#if ri === 0}{@render hunkCol(hi, hunk, rows.length)}{/if}
                  {@render gutter(hi, row.left, 'old')}
                  <td
                    class="line {row.left?.line.kind ?? 'empty'}"
                    oncontextmenu={(e) =>
                      row.left && openLineMenu(e, hi, row.left.index, row.left.line)}
                    >{#if row.left}{@html highlightLine(
                        row.left.line.content.replace(/\n$/, ''),
                        language,
                      )}{/if}</td
                  >
                  {@render gutter(hi, row.right, 'new')}
                  <td
                    class="line {row.right?.line.kind ?? 'empty'}"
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
                  oncontextmenu={(e) => openLineMenu(e, hi, li, line)}
                >
                  {#if li === 0}{@render hunkCol(hi, hunk, hunk.lines.length)}{/if}
                  {@render gutter(hi, { line, index: li }, 'both')}
                  <td class="line"
                    >{@html highlightLine(line.content.replace(/\n$/, ''), language)}</td
                  >
                </tr>
              {/each}
            </tbody>
          </table>
        {/if}
      </div>
    {/each}

    <!-- Fills the panel below a short diff with the same columns (built from
         the same cells, so the dividers line up exactly), so the gutter runs
         the full height instead of stopping partway down. -->
    <div class="diff-fill" aria-hidden="true">
      <table class="diff-table" class:split={view === 'split'}>
        <tbody>
          <tr>
            {#if actions}<td class="hunk-col filler"></td>{/if}
            <td class="gutter gutter--{view === 'split' ? 'old' : 'both'}"></td>
            <td class="line"></td>
            {#if view === 'split'}
              <td class="gutter gutter--new"></td>
              <td class="line"></td>
            {/if}
          </tr>
        </tbody>
      </table>
    </div>
  {/if}

  <!-- The hunk column, GitHub Desktop-style: a strip to the left of the line
       ticks spanning the whole hunk. Click anywhere on it to stage/unstage
       every change in the hunk. Styled like a line's gutter: tinted with a
       check when all of it is staged, lighter with a dash when some is. -->
  {#snippet hunkCol(hi: number, hunk: DiffHunk, span: number)}
    {#if actions}
      {@const st = hunkState(hi, hunk)}
      <td
        class="hunk-col"
        class:staged={st.all}
        class:partial={st.some}
        rowspan={span}
        role="checkbox"
        aria-checked={st.some ? 'mixed' : st.all}
        aria-label={st.all
          ? `Unstage all changes in hunk ${hi + 1}`
          : `Stage all changes in hunk ${hi + 1}`}
        tabindex="-1"
        title={st.all ? 'Unstage this hunk' : 'Stage this hunk'}
        onpointerdown={(e) => {
          if (e.button > 0) return;
          e.preventDefault();
          toggleHunkStaged(hi, hunk);
        }}
      >
        <span class="hunk-mark" aria-hidden="true">
          {#if st.all}
            <CheckIcon width={10} height={10} strokeWidth={3.5} />
          {:else if st.some}
            <span class="dash"></span>
          {/if}
        </span>
      </td>
    {/if}
  {/snippet}

  <!-- A line's gutter: line number(s) plus, for a changed line in a stageable
       diff, the staging control (filled + ✓ when staged). -->
  {#snippet gutter(
    hi: number,
    cell: { line: DiffLine; index: number } | null,
    numbers: 'old' | 'new' | 'both',
  )}
    {@const stageable = !!actions && !!cell && isChange(cell.line)}
    {@const staged = !!cell && stageable && shownStaged(hi, cell.index, cell.line)}
    <td
      class="gutter gutter--{numbers} {cell?.line.kind ?? 'empty'}"
      class:stageable
      class:staged
      role={stageable ? 'checkbox' : undefined}
      aria-checked={stageable ? staged : undefined}
      aria-label={stageable && cell ? gutterLabel(cell.line, staged) : undefined}
      tabindex={stageable ? -1 : undefined}
      title={stageable
        ? staged
          ? 'Click to unstage · drag for more lines'
          : 'Click to stage · drag for more lines'
        : undefined}
      onpointerdown={(e) => cell && gutterDown(e, hi, cell.index, cell.line)}
      onpointerenter={() => cell && gutterEnter(hi, cell.index, cell.line)}
    >
      <span class="mark" aria-hidden="true">
        {#if stageable}<CheckIcon width={10} height={10} strokeWidth={3.5} />{/if}
      </span>
      {#if numbers !== 'new'}<span class="no">{cell?.line.oldLineno ?? ''}</span>{/if}
      {#if numbers !== 'old'}<span class="no">{cell?.line.newLineno ?? ''}</span>{/if}
      <span class="sgn">{cell ? sign(cell.line.kind) : ''}</span>
    </td>
  {/snippet}

  {#if lineMenu}
    {@const m = lineMenu}
    <ContextMenu x={m.x} y={m.y} open onclose={() => (lineMenu = null)}>
      {#if actions && isChange(m.line)}
        <CtxItem danger disabled={busy} onclick={() => discardLine(m.hi, m.li)}
          >Discard line</CtxItem
        >
        <CtxItem danger disabled={busy} onclick={() => discardHunk(m.hi)}>Discard hunk</CtxItem>
        <CtxSep />
      {/if}
      {#if m.selection}
        <CtxItem
          onclick={() => {
            copyText(m.selection, 'Copied');
            lineMenu = null;
          }}>Copy selection</CtxItem
        >
      {/if}
      <CtxItem
        onclick={() => {
          copyText(m.line.content.replace(/\n$/, ''), 'Line copied');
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
    {@const p = pendingDiscard}
    <ConfirmDialog
      title="Discard changes"
      message={`Discard ${p.what}? This reverts it to the last committed state and cannot be undone.`}
      confirmText="Discard"
      danger
      onconfirm={() => {
        actions?.discardLines(p.sels);
        pendingDiscard = null;
      }}
      oncancel={() => (pendingDiscard = null)}
    />
  {/if}
</div>

<style>
  .diff-viewer {
    position: relative;
    display: flex;
    flex-direction: column;
    height: 100%;
    overflow: auto;
    /* Transparent so the center panel's themed glass shows through. */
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
    /* The lightest surface tint plus a blur: enough to keep the path legible
       over lines scrolling beneath without reading as a white band. */
    background: var(--color-bg-tertiary);
    -webkit-backdrop-filter: var(--glass-blur);
    backdrop-filter: var(--glass-blur);
    border-bottom: 1px solid var(--color-border);
    color: var(--color-text-secondary);
    z-index: 2;
  }

  /* Gutter widths: a staging mark plus one (split) or two (unified) line-number
     columns. The hunk handle spans the same width so it sits over the gutter. */
  .diff-viewer {
    --hunk-w: 18px;
    --mark-w: 14px;
    /* Digits of the widest line number (set inline) plus a little padding. */
    --no-w: calc(var(--digits, 3) * 1ch + 10px);
    --sign-w: 12px;
    /* Gutter widths: unified (two number columns) and split (one per side). */
    --gutter-both: calc(var(--mark-w) + 2 * var(--no-w) + var(--sign-w));
    --gutter-one: calc(var(--mark-w) + var(--no-w) + var(--sign-w));
  }

  .hunk-bar {
    display: flex;
    align-items: stretch;
    background: var(--color-diff-hunk-header-bg);
    color: var(--color-diff-hunk-header-text);
  }
  /* @@ header: from the left edge, selectable like the code. */
  .hunk-title {
    padding: 3px var(--spacing-2);
    line-height: 20px;
  }

  /* Content keeps its natural height; the filler takes what's left. */
  .hunk,
  .diff-header {
    flex-shrink: 0;
  }
  .diff-fill {
    flex: 1 0 0;
    min-height: 0;
  }
  .diff-fill .diff-table {
    height: 100%;
  }
  .hunk-col.filler,
  .hunk-col.filler:hover {
    cursor: default;
    background: none;
  }

  /* ── Hunk column ──────────────────────────────────────────────────────────── */
  .hunk-col {
    width: var(--hunk-w);
    min-width: var(--hunk-w);
    vertical-align: top;
    text-align: center;
    cursor: pointer;
    color: var(--color-accent);
    border-right: 1px solid var(--color-border);
    -webkit-user-select: none;
    user-select: none;
    transition: background-color var(--transition-fast);
  }
  .hunk-col:hover {
    background-color: var(--color-accent-subtle);
  }
  /* Same language as a staged line's gutter. */
  .hunk-col.staged {
    background-color: color-mix(in srgb, var(--color-accent) 30%, transparent);
  }
  .hunk-col.partial {
    background-color: color-mix(in srgb, var(--color-accent) 14%, transparent);
  }
  .hunk-col.staged:hover {
    background-color: color-mix(in srgb, var(--color-accent) 38%, transparent);
  }
  .hunk-col.partial:hover {
    background-color: color-mix(in srgb, var(--color-accent) 22%, transparent);
  }
  .hunk-mark {
    position: sticky;
    top: 40px;
    display: flex;
    align-items: center;
    justify-content: center;
    height: 20px;
  }
  .hunk-mark .dash {
    width: 8px;
    height: 2px;
    border-radius: 1px;
    background: currentColor;
  }
  /* Hovering the hunk column previews which lines it affects. */
  .hunk:has(.hunk-col:hover) .gutter.stageable {
    background-image: linear-gradient(var(--color-accent-subtle), var(--color-accent-subtle));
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
  /* One consistent row height for gutter and code, with a little air. */
  .diff-table td {
    line-height: 20px;
  }

  /* ── Gutter (line numbers + staging control) ─────────────────────────────── */
  /* The gutter and file header aren't selectable — including their
     children, which `.selectable *` (base.css) would otherwise make selectable
     directly. The @@ hunk headers stay selectable. (The path is still
     copyable from the right-click menu.) */
  .gutter,
  .gutter *,
  .diff-header,
  .diff-header * {
    -webkit-user-select: none;
    user-select: none;
  }
  .gutter {
    white-space: nowrap;
    vertical-align: top;
    color: var(--color-text-disabled);
    border-right: 1px solid var(--color-border);
  }
  .gutter--both {
    width: var(--gutter-both);
  }
  .gutter--old,
  .gutter--new {
    width: var(--gutter-one);
  }
  .gutter .mark {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: var(--mark-w);
    height: 1em;
    vertical-align: -1px;
    color: var(--color-accent);
    opacity: 0;
    transition: opacity var(--transition-fast);
  }
  .gutter .no {
    display: inline-block;
    width: var(--no-w);
    padding-right: 6px;
    text-align: right;
    font-variant-numeric: tabular-nums;
  }
  .gutter.addition {
    background-color: var(--color-diff-added-gutter);
  }
  .gutter.deletion {
    background-color: var(--color-diff-removed-gutter);
  }
  .gutter.stageable {
    cursor: pointer;
    color: var(--color-text-muted);
    transition:
      box-shadow var(--transition-fast),
      color var(--transition-fast);
  }
  /* Hover: a soft tint, with a faint check previewing what a click does. */
  .gutter.stageable:hover {
    background-image: linear-gradient(var(--color-accent-subtle), var(--color-accent-subtle));
  }
  .gutter.stageable:hover .mark {
    opacity: 0.35;
  }
  /* Staged: an accent-tinted gutter with a strip down its edge (runs of staged
     lines join into one continuous bar), a check, and darker line numbers —
     clearly "in" at a glance without a solid block of colour. */
  .gutter.staged,
  .gutter.staged.addition,
  .gutter.staged.deletion {
    background-color: color-mix(in srgb, var(--color-accent) 30%, transparent);
    box-shadow: inset 3px 0 0 var(--color-accent);
    color: var(--color-text-primary);
    font-weight: var(--font-weight-medium);
  }
  .gutter.staged:hover {
    background-image: none;
    background-color: color-mix(in srgb, var(--color-accent) 38%, transparent);
  }
  .gutter.staged .mark,
  .gutter.staged:hover .mark {
    opacity: 1;
  }

  /* The code cell: just code, clear of the gutter. Wrapped lines continue
     flush under the code. */
  .line {
    white-space: pre-wrap;
    word-break: break-word;
    padding: 0 var(--spacing-3);
    color: var(--color-diff-context-text);
  }

  .split .line {
    width: 50%;
  }
  .split .gutter--new {
    border-left: 1px solid var(--color-border);
  }

  /* The +/− marker: the gutter's last column, next to the line numbers, so
     the code column holds only code. */
  .gutter .sgn {
    display: inline-block;
    width: var(--sign-w);
    text-align: center;
    font-weight: var(--font-weight-semibold);
  }
  .gutter.addition .sgn {
    color: var(--color-diff-added-text);
  }
  .gutter.deletion .sgn {
    color: var(--color-diff-removed-text);
  }
  .gutter.staged .sgn {
    color: inherit;
  }

  /* Keyboard-focused line (↑/↓ navigation) — an accent bar on the code's left
     edge plus a soft tint layered over the added/removed colour. It sits on the
     code cell, not the row, so it never collides with the gutter's staged
     strip. Space stages/unstages this line. */
  .diff-viewer .line-row:focus {
    outline: none;
  }
  /* Only for keyboard focus: clicking a line focuses its row (so arrows and
     Space keep working) but shouldn't paint a highlight. */
  .diff-viewer .line-row:focus-visible .line {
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
