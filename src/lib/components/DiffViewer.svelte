<script lang="ts">
  import { onDragEnd } from '$lib/util/pointer';
  import type { DiffHunk, DiffLine, DiffViewerActions, FileDiff } from '$lib/types';
  import { languageForPath, highlightBlock } from '$lib/highlight';
  import ContextMenu from '$lib/components/ui/ContextMenu.svelte';
  import CtxItem from '$lib/components/ui/CtxItem.svelte';
  import CtxSep from '$lib/components/ui/CtxSep.svelte';
  import ConfirmDialog from '$lib/components/ui/ConfirmDialog.svelte';
  import CheckIcon from '$lib/components/icons/CheckIcon.svelte';
  import ActionButton from '$lib/components/ui/ActionButton.svelte';
  import Kbd from '$lib/components/ui/Kbd.svelte';
  import ImageDiff from './ImageDiff.svelte';
  import { imageMime } from '$lib/util/image';
  import { usePreferences } from '$lib/stores/preferences.svelte';
  import { useKeybindings } from '$lib/stores/keybindings.svelte';
  import { copyText } from '$lib/util/os';
  import { fileParts } from '$lib/util/wording';
  import { handleListKeydown, focusListItem, moveRegionFocus } from '$lib/util/listNav';

  const prefs = usePreferences();

  let {
    diff,
    view = 'unified',
    actions = null,
    busy = false,
    showHeader = true,
    onClose,
    onEscape,
    onOpen,
    openLabel = 'Open',
    openChord = null,
    repoPath = null,
  }: {
    diff: FileDiff | null;
    view?: 'unified' | 'split';
    actions?: DiffViewerActions | null;
    busy?: boolean;
    /** The file-name header. Off where the selected file is already shown
     *  (history); a rename's old → new path still shows. */
    showHeader?: boolean;
    /** The Changes view's diff panel (SPEC §3.4): with this set, the header
     *  becomes the panel header (path, staged-lines count, Close) and Esc
     *  closes the panel. Unified / split is a setting (⌘⇧D). */
    onClose?: () => void;
    /** Esc out of the diff, for a diff with no panel header of its own (one
     *  inside another panel, which closes then). */
    onEscape?: () => void;
    /** The panel header's Open button: the file in its app. */
    onOpen?: () => void;
    /** Its tooltip ("Open in Visual Studio Code"). */
    openLabel?: string;
    openChord?: string | null;
    /** The repository the diff is from: with it, a changed image shows as
     *  pictures to compare (2-up, swipe, onion skin, difference). */
    repoPath?: string | null;
  } = $props();
  const kb = useKeybindings();

  const language = $derived(diff ? languageForPath(diff.path) : null);
  /** A file that's all new or all gone: every line would be green (or red),
   *  which says nothing, so its lines are drawn plain. */
  /** Each hunk's lines as highlighted HTML, by line index. Each side (old:
   *  context and removed lines, new: context and added) is highlighted as one
   *  block, so a comment or string over several lines stays coloured. */
  const highlighted = $derived.by(() => {
    if (!diff) return [];
    const lang = language;
    return diff.hunks.map((hunk, hi) => {
      // Not drawn yet (past Show more): nothing to highlight.
      if (!shownInHunk[hi]) return [];
      const text = (l: DiffLine) => l.content.replace(/\n$/, '');
      const oldIdx: number[] = [];
      const newIdx: number[] = [];
      hunk.lines.forEach((l, i) => {
        if (l.kind !== 'addition') oldIdx.push(i);
        if (l.kind !== 'deletion') newIdx.push(i);
      });
      const out: string[] = new Array(hunk.lines.length).fill('');
      const oldHtml = highlightBlock(
        oldIdx.map((i) => text(hunk.lines[i])),
        lang,
      );
      oldIdx.forEach((i, k) => (out[i] = oldHtml[k]));
      const newHtml = highlightBlock(
        newIdx.map((i) => text(hunk.lines[i])),
        lang,
      );
      newIdx.forEach((i, k) => (out[i] = newHtml[k]));
      return out;
    });
  });
  const wholeFile = $derived(diff?.status === 'new' || diff?.status === 'deleted');

  // Line-number columns are sized to the widest number in this file (digits in
  // the monospace font), not a fixed width, so the gutter stays compact.
  /** The unified view's line-number columns: a new file has only new line
   *  numbers and a deleted one only old ones, so it gets the one column
   *  instead of an empty one beside it. */
  const unifiedNumbers = $derived<'old' | 'new' | 'both'>(
    diff?.status === 'new' ? 'new' : diff?.status === 'deleted' ? 'old' : 'both',
  );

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

  function hunkState(
    hi: number,
    hunk: DiffHunk,
  ): { all: boolean; some: boolean; staged: number; total: number } {
    let total = 0;
    let staged = 0;
    hunk.lines.forEach((line, li) => {
      if (!isChange(line)) return;
      total += 1;
      if (shownStaged(hi, li, line)) staged += 1;
    });
    return {
      all: total > 0 && staged === total,
      some: staged > 0 && staged < total,
      staged,
      total,
    };
  }

  /** "12 of 16 changed lines staged", for the panel header. */
  const stagedSummary = $derived.by(() => {
    let staged = 0;
    let total = 0;
    diff?.hunks.forEach((hunk, hi) => {
      const st = hunkState(hi, hunk);
      staged += st.staged;
      total += st.total;
    });
    return { staged, total };
  });

  /** S / U: stage or unstage every change in a hunk. */
  function setHunkStaged(thi: number, target: boolean) {
    if (!actions) return;
    applyStaged((hi, _li, shown) => (hi === thi ? target : shown));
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

  function gutterDown(e: PointerEvent, hi: number, li: number, line: DiffLine, navKey: string) {
    // Primary button only (`button` is 0 for it; secondary opens the menu).
    if (!actions || !isChange(line) || e.button > 0) return;
    e.preventDefault(); // don't start a text selection from the gutter
    // ⇧-click: stage (or unstage) every change from the cursor to here.
    if (e.shiftKey && cursorKey && navIndex.has(navKey)) {
      const from = navIndex.get(cursorKey) ?? 0;
      const to = navIndex.get(navKey) ?? 0;
      const [a, b] = from < to ? [from, to] : [to, from];
      anchorKey = cursorKey;
      cursorKey = navKey;
      toggleLines(
        navItems.slice(a, b + 1).flatMap((n) => n.changed.map((l) => ({ hi: n.hi, li: l }))),
      );
      return;
    }
    drag = { target: !shownStaged(hi, li, line), keys: new Set([key(hi, li)]) };
    stopDrag?.();
    stopDrag = onDragEnd(endDrag, () => (drag = null));
  }

  function gutterEnter(hi: number, li: number, line: DiffLine) {
    if (!drag || !isChange(line)) return;
    const k = key(hi, li);
    if (drag.keys.has(k)) return;
    drag = { target: drag.target, keys: new Set(drag.keys).add(k) };
  }

  /** Stops listening for the end of the drag under way. */
  let stopDrag: (() => void) | null = null;

  function endDrag() {
    const d = drag;
    if (!d) return;
    // Apply before clearing the drag, so the pending state takes over from the
    // preview in the same update — no frame showing the old state.
    applyStaged((hi, li, shown) => (d.keys.has(key(hi, li)) ? d.target : shown));
    drag = null;
  }

  /** A changed line that isn't going in the commit: drawn faded. */
  function isUnstaged(hi: number, cell: { line: DiffLine; index: number } | null): boolean {
    return !!actions && !!cell && isChange(cell.line) && !shownStaged(hi, cell.index, cell.line);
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
    /** Several rows to discard at once: the ⇧-range the click is in, or the
     *  rows a text selection spans. Null for just this line. */
    rows: NavItem[] | null;
  } | null>(null);

  const changedCount = (rows: NavItem[]) => rows.reduce((n, r) => n + r.changed.length, 0);

  /** The rows a mouse text selection runs across (two or more), if any. */
  function selectedRows(sel: Selection | null): NavItem[] | null {
    if (!sel || sel.isCollapsed || !diffEl) return null;
    const rows = navItems.filter((n) => {
      const el = diffEl!.querySelector(`[data-nav-key="${n.key}"]`);
      return !!el && sel.containsNode(el, true);
    });
    return rows.length > 1 ? rows : null;
  }

  function openLineMenu(e: MouseEvent, hi: number, li: number, line: DiffLine) {
    e.preventDefault();
    const sel = window.getSelection();
    const nk = (e.currentTarget as HTMLElement | null)?.closest<HTMLElement>('[data-nav-key]')
      ?.dataset.navKey;
    const rows =
      range && nk && inRange(nk) ? navItems.slice(range[0], range[1] + 1) : selectedRows(sel);
    lineMenu = {
      x: e.clientX,
      y: e.clientY,
      hi,
      li,
      line,
      selection: sel?.toString() ?? '',
      rows: rows && changedCount(rows) > 1 ? rows : null,
    };
  }

  /** Discard every change on the given rows. */
  function discardRows(rows: NavItem[]) {
    const byHunk = new Map<number, number[]>();
    for (const r of rows) {
      if (r.changed.length) byHunk.set(r.hi, [...(byHunk.get(r.hi) ?? []), ...r.changed]);
    }
    const sels = [...byHunk].map(([hunk, lines]) => ({ hunk, lines }));
    const n = changedCount(rows);
    anchorKey = null;
    requestDiscard(sels, n === 1 ? 'this line' : `these ${n} changed lines`);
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

  // ── Keyboard navigation ──────────────────────────────────────────────────────
  // Both views share one model: a flat list of navigable rows — each line in
  // unified view, each side-by-side row in split view — that are roving-focus
  // items. Keys:
  //   ↑ / ↓          move row by row          Space   stage / unstage the row
  //   ⇧↑ / ⇧↓        extend a range            Space   …or the whole range
  //   [ / ]          previous / next hunk      h       stage / unstage the hunk
  //   Esc            clear the range, else back to the file list
  interface NavItem {
    hi: number;
    /** Line indices (within the hunk) shown on this row. */
    lines: number[];
    /** The changed ones among them — what Space stages. */
    changed: number[];
    key: string;
  }

  let diffEl = $state<HTMLElement>();
  // Long lines › Scroll sideways: the code scrolls inside its column, the line
  // numbers and hunk headers staying put — in split view each side on its own
  // (one shared scrollbar would carry the new side's code under the old
  // side's line numbers). A trackpad swipe or ⇧-scroll moves it.
  const scrollMode = $derived(prefs.current.diffLongLines === 'scroll');
  let sideScroll = $state({ old: 0, new: 0 });
  // Back to column 0 for another file or layout, not when the same file's
  // diff is reloaded (a watcher event, staging a line). Reading the props in
  // the effect would re-run it whenever they're passed again (a reload is a
  // new `diff` object); a $derived string only passes on a real change.
  const scrollKey = $derived(`${diff?.path ?? ''}\u0000${view}`);
  $effect(() => {
    void scrollKey;
    sideScroll = { old: 0, new: 0 };
  });
  /** How far each side's longest drawn line runs past its cell (at no
   *  sideways scroll): measured on the first sideways scroll, again after the
   *  diff, the rows drawn or the panel's size change, not on every wheel tick. */
  let overflow: { old: number | null; new: number | null } = { old: null, new: null };
  $effect(() => {
    void diff;
    void view;
    void rowLimit;
    void prefs.current.diffLongLines;
    overflow = { old: null, new: null };
  });
  $effect(() => {
    if (!diffEl || typeof ResizeObserver === 'undefined') return;
    const ro = new ResizeObserver(() => (overflow = { old: null, new: null }));
    ro.observe(diffEl);
    return () => ro.disconnect();
  });
  function onDiffWheel(e: WheelEvent) {
    if (!scrollMode || !diffEl) return;
    const dx = e.deltaX || (e.shiftKey ? e.deltaY : 0);
    // A mostly-up/down swipe scrolls the diff as usual.
    if (!dx || (!e.shiftKey && Math.abs(e.deltaY) > Math.abs(e.deltaX) * 2)) return;
    // Unified view's code moves by the `new` offset.
    let side: 'old' | 'new' = 'new';
    let cells = '.line-row > td.line';
    if (view === 'split') {
      const cell = (e.target as Element | null)?.closest?.('.line-row > td');
      const row = cell?.parentElement;
      if (cell && row) side = Array.from(row.children).indexOf(cell) < 2 ? 'old' : 'new';
      else {
        const box = diffEl.getBoundingClientRect();
        side = e.clientX < box.left + box.width / 2 ? 'old' : 'new';
      }
      cells = `.line-row > td:nth-child(${side === 'old' ? 2 : 4})`;
    }
    // How far the longest (rendered) line runs past its cell.
    let max = overflow[side];
    if (max === null) {
      max = 0;
      for (const td of diffEl.querySelectorAll<HTMLElement>(cells))
        max = Math.max(max, td.scrollWidth + sideScroll[side] - td.clientWidth);
      overflow = { ...overflow, [side]: max };
    }
    const next = Math.min(Math.max(0, sideScroll[side] + dx), Math.max(0, max));
    e.preventDefault();
    if (next !== sideScroll[side]) sideScroll = { ...sideScroll, [side]: next };
  }
  let cursorKey = $state<string | null>(null);
  /** Where a ⇧-arrow range started; null when there's no range. */
  let anchorKey = $state<string | null>(null);
  let lastPath: string | null = null;

  /** Each hunk's split-view rows, worked out once per diff. */
  const splitByHunk = $derived(
    view === 'split' && diff ? diff.hunks.map((h) => splitRows(h.lines)) : [],
  );

  // A huge diff (a generated file, a lockfile) draws its first rows, with
  // Show more for the rest: thousands of table rows at once freeze the panel.
  const ROW_CHUNK = 2000;
  let rowLimit = $state(ROW_CHUNK);
  $effect(() => {
    void diff?.path;
    rowLimit = ROW_CHUNK;
  });

  /** Every row (split) or line (unified) a cursor can be on, in order. */
  const allNavItems = $derived.by<NavItem[]>(() => {
    const out: NavItem[] = [];
    diff?.hunks.forEach((hunk, hi) => {
      if (view === 'split') {
        (splitByHunk[hi] ?? []).forEach((row, ri) => {
          const lines = [
            ...new Set([row.left?.index, row.right?.index].filter((x) => x !== undefined)),
          ] as number[];
          out.push({
            hi,
            lines,
            changed: lines.filter((li) => isChange(hunk.lines[li])),
            key: `${hi}:r${ri}`,
          });
        });
      } else {
        hunk.lines.forEach((line, li) =>
          out.push({ hi, lines: [li], changed: isChange(line) ? [li] : [], key: `${hi}:${li}` }),
        );
      }
    });
    return out;
  });
  /** The rows drawn: the first `rowLimit`. */
  const navItems = $derived(
    allNavItems.length > rowLimit ? allNavItems.slice(0, rowLimit) : allNavItems,
  );
  const hiddenRows = $derived(allNavItems.length - navItems.length);
  /** How many of each hunk's rows are drawn. */
  const shownInHunk = $derived.by(() => {
    const n: number[] = [];
    for (const item of navItems) n[item.hi] = (n[item.hi] ?? 0) + 1;
    return n;
  });
  const navIndex = $derived(new Map(navItems.map((n, i) => [n.key, i])));
  const cursorIndex = $derived(cursorKey ? (navIndex.get(cursorKey) ?? -1) : -1);
  const anchorIndex = $derived(anchorKey ? (navIndex.get(anchorKey) ?? -1) : -1);
  /** The ⇧-arrow range as [from, to] nav indices, or null. */
  const range = $derived(
    anchorIndex >= 0 && cursorIndex >= 0 && anchorIndex !== cursorIndex
      ? ([Math.min(anchorIndex, cursorIndex), Math.max(anchorIndex, cursorIndex)] as const)
      : null,
  );
  const inRange = (key: string) => {
    if (!range) return false;
    const i = navIndex.get(key) ?? -1;
    return i >= range[0] && i <= range[1];
  };

  function firstChangeFrom(start: number, hi?: number): number {
    for (let i = start; i < navItems.length; i += 1) {
      if (hi !== undefined && navItems[i].hi !== hi) break;
      if (navItems[i].changed.length) return i;
    }
    return -1;
  }

  // On a new file (or a switch between unified and split, which changes the
  // rows), put the cursor on the first change so entering the diff lands
  // somewhere useful. Staging reloads the diff with the same path and rows,
  // so the cursor stays put.
  $effect(() => {
    const p = diff?.path ?? null;
    const known = cursorKey !== null && navIndex.has(cursorKey);
    if (p === lastPath && known) return;
    lastPath = p;
    anchorKey = null;
    const first = firstChangeFrom(0);
    const idx = first >= 0 ? first : 0;
    cursorKey = navItems[idx]?.key ?? null;
  });

  function moveTo(i: number) {
    const item = navItems[i];
    if (!item) return;
    cursorKey = item.key;
    focusListItem(diffEl, i);
  }

  /** Stage the given changed lines, or unstage them if they're all staged. */
  function toggleLines(target: { hi: number; li: number }[]) {
    if (!actions || !diff || target.length === 0) return;
    const keys = new Set(target.map((t) => key(t.hi, t.li)));
    const allStaged = target.every((t) => shownStaged(t.hi, t.li, diff!.hunks[t.hi].lines[t.li]));
    applyStaged((hi, li, shown) => (keys.has(key(hi, li)) ? !allStaged : shown));
  }

  /** Move to the next / previous hunk; false when there isn't one. */
  function jumpHunk(dir: 1 | -1): boolean {
    const cur = navItems[cursorIndex];
    if (!cur || !diff) return false;
    const target = cur.hi + dir;
    if (target < 0 || target >= diff.hunks.length) return false;
    const start = navItems.findIndex((n) => n.hi === target);
    const change = firstChangeFrom(start, target);
    moveTo(change >= 0 ? change : start);
    return true;
  }

  /** Esc out of the diff: back to the panel on the left (file / commit list). */
  function stepBack() {
    const workspace = diffEl?.closest<HTMLElement>('.workspace');
    if (workspace) moveRegionFocus(workspace, document.activeElement, -1);
  }

  function onDiffKeydown(e: KeyboardEvent) {
    if (navItems.length === 0) return;
    const mod = e.metaKey || e.ctrlKey || e.altKey;

    if (e.key === 'Escape' && !mod) {
      e.preventDefault();
      if (anchorKey) anchorKey = null;
      else {
        stepBack();
        (onClose ?? onEscape)?.();
      }
      return;
    }
    // S / U: stage / unstage the whole hunk under the cursor (scoped to the
    // diff, so they never fire while typing).
    const letter = e.key.toLowerCase();
    if (!mod && !e.shiftKey && (letter === 's' || letter === 'u') && actions) {
      const cur = navItems[cursorIndex];
      if (cur) {
        e.preventDefault();
        setHunkStaged(cur.hi, letter === 's');
      }
      return;
    }
    // Past the first / last hunk the key is left to the page (History moves
    // on to the commit's previous / next file).
    const step = kb.is(e, 'next-hunk') ? 1 : kb.is(e, 'previous-hunk') ? -1 : 0;
    if (step) {
      if (jumpHunk(step)) e.preventDefault();
      return;
    }
    // ⇧Space stages / unstages the whole hunk (plain Space does the line). With
    // a range selected it still does the range, below, since Shift is often
    // still held from extending it. (h is the History panel key.)
    if (!mod && e.shiftKey && e.key === ' ' && !range && actions && diff) {
      const cur = navItems[cursorIndex];
      if (cur) {
        e.preventDefault();
        toggleHunkStaged(cur.hi, diff.hunks[cur.hi]);
      }
      return;
    }
    // ⇧↑ / ⇧↓ grow or shrink a range from where it started.
    if (e.shiftKey && !mod && (e.key === 'ArrowUp' || e.key === 'ArrowDown')) {
      e.preventDefault();
      if (!anchorKey) anchorKey = cursorKey;
      const next = cursorIndex + (e.key === 'ArrowDown' ? 1 : -1);
      if (next >= 0 && next < navItems.length) moveTo(next);
      return;
    }
    // Space with a range stages (or unstages) every change in it.
    if (e.key === ' ' && !mod && actions && range) {
      e.preventDefault();
      const lines = navItems
        .slice(range[0], range[1] + 1)
        .flatMap((n) => n.changed.map((li) => ({ hi: n.hi, li })));
      toggleLines(lines);
      return;
    }
    // ⌘⌫ discards the range, else the line under the cursor; ⌘⇧⌫ the hunk.
    // (Every destructive key takes ⌘, so a stray ⌫ can't.)
    if (
      (e.key === 'Backspace' || e.key === 'Delete') &&
      (e.metaKey || e.ctrlKey) &&
      !e.altKey &&
      actions &&
      diff
    ) {
      const cur = navItems[cursorIndex];
      e.preventDefault();
      if (range) discardRows(navItems.slice(range[0], range[1] + 1));
      else if (cur && e.shiftKey) discardHunk(cur.hi);
      else if (cur?.changed.length) discardRows([cur]);
      return;
    }
    // Plain movement ends a range.
    if (['ArrowUp', 'ArrowDown', 'Home', 'End'].includes(e.key)) anchorKey = null;
    handleListKeydown(e, {
      count: navItems.length,
      index: cursorIndex,
      select: moveTo,
      // Only when staging is available, so read-only diffs keep native Space.
      toggle: actions
        ? (i) => {
            const n = navItems[i];
            toggleLines(n.changed.map((li) => ({ hi: n.hi, li })));
          }
        : undefined,
    });
  }

  /** Keep the cursor on whichever row gets focus (e.g. by clicking it). */
  function onDiffFocusin(e: FocusEvent) {
    const row = (e.target as Element | null)?.closest<HTMLElement>('[data-nav-key]');
    if (row?.dataset.navKey) cursorKey = row.dataset.navKey;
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
  class="diff-viewer code-hl selectable"
  class:stageable={!!actions}
  class:whole-file={wholeFile}
  class:no-wrap={scrollMode}
  class:split-view={view === 'split'}
  style:--sx-old="{sideScroll.old}px"
  style:--sx-new="{sideScroll.new}px"
  style:--digits={numberDigits}
  role="region"
  aria-label={diff ? `Diff for ${diff.path}` : 'Diff viewer'}
  tabindex="-1"
  data-focus-target
  bind:this={diffEl}
  onkeydown={onDiffKeydown}
  onfocusin={onDiffFocusin}
  onwheel={onDiffWheel}
>
  <!-- The panel's header stays put whatever the panel shows (path, Split, Close). -->
  {#if onClose}
    {@const parts = diff ? fileParts(diff.path) : null}
    <div class="panel-head">
      {#if diff && parts}
        <span
          class="panel-path mono"
          title={diff.oldPath ? `${diff.oldPath} → ${diff.path}` : diff.path}
        >
          {#if parts.dir}<span class="dir">{parts.dir}/</span>{/if}<b>{parts.name}</b>
        </span>
        {#if wholeFile}<span class="whole-note"
            >{diff.status === 'new' ? 'New file' : 'Deleted'}</span
          >{/if}
      {/if}
      {#if diff && actions && stagedSummary.total}
        <span class="panel-count">
          {stagedSummary.staged} of {stagedSummary.total} changed lines staged
        </span>
      {/if}
      <span class="panel-spacer"></span>
      {#if diff && onOpen && diff.status !== 'deleted'}
        <ActionButton chord={openChord} title={openLabel} onclick={onOpen}>Open</ActionButton>
      {/if}
      <ActionButton chord="Escape" title="Close the diff panel" onclick={onClose}
        >Close</ActionButton
      >
    </div>
  {/if}
  {#if !diff}
    <div class="placeholder">Select a file to view its diff.</div>
  {:else if diff.binary && repoPath && imageMime(diff.path)}
    <ImageDiff {diff} {repoPath} />
  {:else if diff.binary}
    <div class="placeholder">Binary file — no textual diff available.</div>
  {:else if diff.hunks.length === 0}
    <div class="placeholder">No changes to display.</div>
  {:else}
    {#if !onClose && diff.oldPath && diff.oldPath !== diff.path}
      <div class="diff-header">
        <span class="mono">{diff.oldPath} → {diff.path}</span>
      </div>
    {:else if !onClose && showHeader}
      <div class="diff-header">
        <span class="mono">{diff.path}</span>
        {#if wholeFile}<span class="whole-note"
            >{diff.status === 'new' ? 'New file' : 'Deleted'}</span
          >{/if}
      </div>
    {/if}

    <!-- The hunks share one width: with long lines scrolling sideways, the
         widest hunk's, so every row and hunk header spans the whole scroll. -->
    <div class="hunks">
      {#each diff.hunks as hunk, hi (hi)}
        {@const shown = shownInHunk[hi] ?? 0}
        {#if shown > 0}
          <div class="hunk">
            {#if actions}
              {@const st = hunkState(hi, hunk)}
              <div class="hunk-bar stageable">
                <button
                  class="box hunk-box"
                  class:on={st.all}
                  class:some={st.some}
                  role="checkbox"
                  aria-checked={st.some ? 'mixed' : st.all}
                  aria-label={st.all
                    ? `Unstage all changes in hunk ${hi + 1}`
                    : `Stage all changes in hunk ${hi + 1}`}
                  tabindex="-1"
                  onclick={() => toggleHunkStaged(hi, hunk)}
                >
                  {#if st.all}
                    <CheckIcon width={10} height={10} strokeWidth={3.5} />
                  {:else if st.some}
                    <span class="dash"></span>
                  {/if}
                </button>
                <span class="hunk-title mono">{hunk.header.trimEnd()}</span>
                <span class="hunk-count">{st.staged} of {st.total} lines staged</span>
                <button
                  class="hunk-discard"
                  type="button"
                  tabindex="-1"
                  disabled={busy}
                  title="Throw away this hunk's changes (⌘⇧⌫)"
                  aria-label="Discard hunk {hi + 1}"
                  onclick={() => discardHunk(hi)}>Discard</button
                >
              </div>
            {:else}
              <div class="hunk-bar">
                <span class="hunk-title mono">{hunk.header.trimEnd()}</span>
              </div>
            {/if}

            {#if view === 'split'}
              {@const rows = (splitByHunk[hi] ?? []).slice(0, shown)}
              <table class="diff-table split">
                <tbody>
                  {#each rows as row, ri (ri)}
                    {@const nk = `${hi}:r${ri}`}
                    <tr
                      class="line-row"
                      class:in-range={inRange(nk)}
                      data-nav-key={nk}
                      data-nav-index={navIndex.get(nk)}
                      tabindex={cursorIndex === navIndex.get(nk) ? 0 : -1}
                      aria-label={`Row ${row.left?.line.oldLineno ?? ''} / ${row.right?.line.newLineno ?? ''}`}
                    >
                      {@render gutter(hi, row.left, 'old', nk)}
                      <td
                        class="line {row.left?.line.kind ?? 'empty'}"
                        class:unstaged={isUnstaged(hi, row.left)}
                        oncontextmenu={(e) =>
                          row.left && openLineMenu(e, hi, row.left.index, row.left.line)}
                        >{#if row.left}{@html highlighted[hi]?.[row.left.index] ?? ''}{/if}</td
                      >
                      {@render gutter(hi, row.right, 'new', nk)}
                      <td
                        class="line {row.right?.line.kind ?? 'empty'}"
                        class:unstaged={isUnstaged(hi, row.right)}
                        oncontextmenu={(e) =>
                          row.right && openLineMenu(e, hi, row.right.index, row.right.line)}
                        >{#if row.right}{@html highlighted[hi]?.[row.right.index] ?? ''}{/if}</td
                      >
                    </tr>
                  {/each}
                </tbody>
              </table>
            {:else}
              <table class="diff-table">
                <tbody>
                  {#each shown < hunk.lines.length ? hunk.lines.slice(0, shown) : hunk.lines as line, li (li)}
                    {@const nk = `${hi}:${li}`}
                    <tr
                      class="line-row {line.kind}"
                      class:unstaged={isUnstaged(hi, { line, index: li })}
                      class:in-range={inRange(nk)}
                      data-nav-key={nk}
                      data-nav-index={navIndex.get(nk)}
                      tabindex={cursorIndex === navIndex.get(nk) ? 0 : -1}
                      aria-label={`${
                        line.kind === 'addition'
                          ? 'Added'
                          : line.kind === 'deletion'
                            ? 'Removed'
                            : ''
                      } line ${line.newLineno ?? line.oldLineno ?? ''}${
                        actions && isChange(line)
                          ? line.staged
                            ? ', staged, press Space to unstage'
                            : ', press Space to stage'
                          : ''
                      }`}
                      oncontextmenu={(e) => openLineMenu(e, hi, li, line)}
                    >
                      {@render gutter(hi, { line, index: li }, unifiedNumbers, nk)}
                      <td class="line">{@html highlighted[hi]?.[li] ?? ''}</td>
                    </tr>
                  {/each}
                </tbody>
              </table>
            {/if}
          </div>
        {/if}
      {/each}

      {#if hiddenRows > 0}
        <div class="more-rows">
          <span>{hiddenRows.toLocaleString()} more lines not shown yet.</span>
          <button type="button" class="more-btn" onclick={() => (rowLimit += ROW_CHUNK * 2)}
            >Show more</button
          >
          <button type="button" class="more-btn" onclick={() => (rowLimit = Infinity)}
            >Show all</button
          >
        </div>
      {/if}

      <!-- Fills the panel below a short diff with the same columns (built from
         the same cells, so the dividers line up exactly), so the gutter runs
         the full height instead of stopping partway down. -->
      <div class="diff-fill" aria-hidden="true">
        <table class="diff-table" class:split={view === 'split'}>
          <tbody>
            <tr>
              <!-- The same (empty) gutter cells as the rows above, so the
                 column lines continue exactly in line with them. -->
              {@render gutter(-1, null, view === 'split' ? 'old' : unifiedNumbers, '')}
              <td class="line"></td>
              {#if view === 'split'}
                {@render gutter(-1, null, 'new', '')}
                <td class="line"></td>
              {/if}
            </tr>
          </tbody>
        </table>
      </div>
    </div>
    {#if actions && onClose}
      <div class="shortcut-strip" aria-label="Diff panel keys">
        <span><Kbd single chord="ArrowUp" /> <Kbd single chord="ArrowDown" /> Move line</span>
        <span><Kbd single chord="Space" /> Stage / unstage line</span>
        <span><Kbd single chord="Shift+Click" /> Stage / unstage range</span>
        <span><Kbd single chord="s" /> / <Kbd single chord="u" /> Stage / unstage hunk</span>
        <span><Kbd single chord="Mod+Backspace" /> Discard line / range</span>
      </div>
    {/if}
  {/if}

  <!-- A line's gutter: line number(s) plus, for a changed line in a stageable
       diff, the staging control (filled + ✓ when staged). -->
  {#snippet gutter(
    hi: number,
    cell: { line: DiffLine; index: number } | null,
    numbers: 'old' | 'new' | 'both',
    navKey: string,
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
          ? 'Click to unstage · drag or ⇧-click for more lines · Space'
          : 'Click to stage · drag or ⇧-click for more lines · Space'
        : undefined}
      onpointerdown={(e) => cell && gutterDown(e, hi, cell.index, cell.line, navKey)}
      onpointerenter={() => cell && gutterEnter(hi, cell.index, cell.line)}
    >
      <span class="mark" aria-hidden="true">
        {#if stageable}
          <span class="box" class:on={staged}>
            {#if staged}<CheckIcon width={9} height={9} strokeWidth={3.5} />{/if}
          </span>
        {/if}
      </span>
      {#if numbers !== 'new'}<span class="no">{cell?.line.oldLineno ?? ''}</span>{/if}
      {#if numbers !== 'old'}<span class="no">{cell?.line.newLineno ?? ''}</span>{/if}
      <span class="sgn">{cell ? sign(cell.line.kind) : ''}</span>
    </td>
  {/snippet}

  {#if lineMenu}
    {@const m = lineMenu}
    <ContextMenu x={m.x} y={m.y} open onclose={() => (lineMenu = null)}>
      {#if actions && m.rows}
        {@const rows = m.rows}
        <CtxItem danger disabled={busy} shortcut="Mod+Backspace" onclick={() => discardRows(rows)}
          >Discard {changedCount(rows)} selected lines</CtxItem
        >
      {/if}
      {#if actions && isChange(m.line)}
        {#if !m.rows}
          <CtxItem
            danger
            disabled={busy}
            shortcut="Mod+Backspace"
            onclick={() => discardLine(m.hi, m.li)}>Discard line</CtxItem
          >
        {/if}
        <CtxItem
          danger
          disabled={busy}
          shortcut="Mod+Shift+Backspace"
          onclick={() => discardHunk(m.hi)}>Discard hunk</CtxItem
        >
      {/if}
      {#if actions && (m.rows || isChange(m.line))}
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
  .hunk-discard {
    align-self: center;
    margin: 0 var(--spacing-2);
    padding: 1px 8px;
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    background: none;
    color: var(--color-text-tertiary);
    font: inherit;
    font-size: var(--font-size-xs);
    cursor: pointer;
    opacity: 0;
    transition: opacity var(--transition-fast);
  }
  .hunk:hover .hunk-discard,
  .hunk:focus-within .hunk-discard,
  .hunk-discard:focus-visible {
    opacity: 1;
  }
  .hunk-discard:hover:not(:disabled) {
    color: var(--color-danger);
    border-color: var(--color-danger);
  }
  .diff-viewer {
    position: relative;
    display: flex;
    flex-direction: column;
    height: 100%;
    overflow: auto;
    /* No background of its own: the panel's shows through the whole diff.
       Nothing here paints the window's background either, so no part of it
       shows up as a patch of a different colour. */
    font-family: var(--font-family-mono);
    font-size: var(--font-size-sm);
  }
  /* Keyboard-focus styling (entered via ← / → panel navigation) is defined
     globally in base.css via [data-focus-target]. That draws a left bar, which
     on the whole viewer (focused when there's no file or no rows) reads as a
     stray border; its rows show focus themselves. */
  .diff-viewer:focus-visible {
    box-shadow: none;
  }
  /* Long lines wrap (the default), so nothing should be wider than the
     panel: it never scrolls sideways, even if something here can't shrink. */
  .diff-viewer:not(.no-wrap) {
    overflow-x: hidden;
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
    /* See-through, with what scrolls beneath blurred away. */
    background: transparent;
    -webkit-backdrop-filter: blur(18px);
    backdrop-filter: blur(18px);
    border-bottom: 1px solid var(--color-border);
    color: var(--color-text-secondary);
    z-index: 2;
  }

  /* Gutter widths: a staging mark plus one (split) or two (unified) line-number
     columns. */
  .diff-viewer {
    --mark-w: 14px;
    /* Digits of the widest line number (set inline) plus a little padding. */
    --no-w: calc(var(--digits, 3) * 1ch + 10px);
    --sign-w: 12px;
    /* Gutter widths: unified (two number columns) and split (one per side). */
    --gutter-both: calc(var(--mark-w) + 2 * var(--no-w) + var(--sign-w));
    --gutter-one: calc(var(--mark-w) + var(--no-w) + var(--sign-w));
  }

  /* Hunks off screen skip layout and paint until scrolled near (a big diff
     otherwise lays out every row before showing anything). */
  .hunk {
    content-visibility: auto;
    contain-intrinsic-size: auto 400px;
  }
  .hunk-bar {
    display: flex;
    align-items: stretch;
    background: var(--color-diff-hunk-header-bg);
    color: var(--color-diff-hunk-header-text);
  }
  /* The staging diff gets a roomier gutter (its checkbox column) and hunk
     rows with their own checkbox, count and button. */
  .diff-viewer.stageable {
    --mark-w: 30px;
  }
  .hunk-bar.stageable {
    align-items: center;
    gap: 10px;
    padding: 6px 12px 6px calc((var(--mark-w) - 16px) / 2);
    border-top: 1px solid var(--color-border);
    border-bottom: 1px solid var(--color-border);
  }
  .hunk + .hunk .hunk-bar.stageable {
    margin-top: 14px;
  }
  .hunk-bar.stageable .hunk-title {
    padding: 0;
    color: var(--color-text-faint);
  }
  .hunk-count {
    flex-shrink: 0;
    font-family: var(--font-family-ui);
    font-size: var(--font-size-sm);
    color: var(--color-text-muted);
    white-space: nowrap;
  }

  /* ── The Changes view's panel header and key strip (SPEC §3.4) ── */
  .panel-head {
    position: sticky;
    top: 0;
    /* With long lines scrolling sideways, the header and key strip stay put. */
    left: 0;
    z-index: 2;
    display: flex;
    align-items: center;
    gap: var(--spacing-3);
    flex-shrink: 0;
    min-height: 46px;
    padding: 0 14px;
    /* See-through, with the lines scrolling beneath blurred away. */
    background: transparent;
    -webkit-backdrop-filter: blur(18px);
    backdrop-filter: blur(18px);
    border-bottom: 1px solid var(--color-border);
    font-family: var(--font-family-ui);
  }
  .panel-head,
  .panel-head * {
    -webkit-user-select: none;
    user-select: none;
  }
  .panel-path {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-sm);
    color: var(--color-text-primary);
  }
  .panel-path .dir {
    color: var(--color-text-faint);
  }
  /* Shrinks (to an ellipsis) before Open / Close do, so a narrow panel never
     has to scroll sideways to reach them. */
  .panel-count {
    flex-shrink: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    font-size: var(--font-size-sm);
    color: var(--color-accent-text);
    white-space: nowrap;
  }
  .panel-head > :global(button) {
    flex-shrink: 0;
  }
  .panel-spacer {
    flex: 1;
  }
  .shortcut-strip {
    position: sticky;
    bottom: 0;
    left: 0;
    z-index: 2;
    display: flex;
    flex-wrap: wrap;
    gap: var(--spacing-1) var(--spacing-4);
    flex-shrink: 0;
    padding: 9px 14px;
    /* See-through, with the lines scrolling beneath blurred away. */
    background: transparent;
    -webkit-backdrop-filter: blur(18px);
    backdrop-filter: blur(18px);
    border-top: 1px solid var(--color-border);
    font-family: var(--font-family-ui);
    font-size: var(--font-size-sm);
    color: var(--color-text-muted);
    -webkit-user-select: none;
    user-select: none;
  }
  .shortcut-strip > span {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    white-space: nowrap;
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
  .hunks {
    display: flex;
    flex-direction: column;
    flex: 1 0 auto;
  }
  .more-rows {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    padding: var(--spacing-2) var(--spacing-3);
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
    border-top: 1px solid var(--color-border);
  }
  .more-btn {
    padding: 1px var(--spacing-2);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-sm);
    background: var(--color-bg-primary);
    color: var(--color-text-primary);
    font-size: var(--font-size-xs);
    cursor: pointer;
  }
  .more-btn:hover {
    background: var(--color-bg-hover);
  }
  .diff-fill {
    flex: 1 0 0;
    min-height: 0;
  }
  .diff-fill .diff-table {
    height: 100%;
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
    /* Line numbers are read: text contrast (≥ 4.5:1), not the disabled grey. */
    color: var(--color-text-faint);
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
  }

  /* ── Checkboxes (SPEC §3.4): a 14px box per changed line, 16px per hunk —
     ✓ on accent when staged, – when a hunk is partly staged, else an empty
     outline. ── */
  .box {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    width: 14px;
    height: 14px;
    border: 1.5px solid var(--color-line);
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--color-text-on-accent);
    transition:
      background-color var(--duration-state) var(--ease-out),
      border-color var(--duration-state) var(--ease-out);
  }
  .box.on {
    background: var(--color-accent);
    border-color: var(--color-accent);
  }
  .box.some {
    background: var(--color-accent-strong);
    border-color: var(--color-accent);
    color: var(--color-accent-text);
  }
  .box .dash {
    width: 8px;
    height: 2px;
    border-radius: 1px;
    background: currentColor;
  }
  .gutter.stageable:hover .box:not(.on) {
    border-color: var(--color-accent);
  }
  .hunk-box {
    width: 16px;
    height: 16px;
    padding: 0;
    cursor: pointer;
  }
  .hunk-box:hover:not(.on) {
    border-color: var(--color-accent);
  }

  /* A changed line that isn't going in the commit: faded, on the unstaged
     diff colours, so what will be committed reads at a glance. */
  /* Only a staging diff changes its lines in place (staging fades them). */
  .stageable .line-row > td,
  .stageable .line,
  .stageable .split .line-row .gutter {
    transition:
      opacity var(--duration-state) var(--ease-out),
      background-color var(--duration-state) var(--ease-out);
  }
  .line-row.unstaged > td,
  .line.unstaged,
  .split .line-row .gutter:has(+ .line.unstaged) {
    opacity: 0.5;
  }
  .line-row.unstaged:hover > td {
    opacity: 0.8;
  }
  .line-row.addition.unstaged,
  .line.addition.unstaged {
    background: var(--color-diff-added-bg-unstaged);
  }
  .line-row.deletion.unstaged,
  .line.deletion.unstaged {
    background: var(--color-diff-removed-bg-unstaged);
  }

  /* The code cell: just code, clear of the gutter. Wrapped lines continue
     flush under the code. */
  /* `anywhere`, not just break-word: a long word (a string, a URL) may break
     when the table works out its column widths too, so it can't push the
     table wider than the panel. */
  .line {
    white-space: pre-wrap;
    word-break: break-word;
    overflow-wrap: anywhere;
    padding: 0 var(--spacing-3);
    color: var(--color-diff-context-text);
  }

  .split .line {
    width: 50%;
  }

  /* Settings › Diff & editor › Long lines › Scroll sideways: each line stays
     on one line, and the diff scrolls sideways (the table grows to fit the
     longest line). */
  .no-wrap .line {
    white-space: pre;
    word-break: normal;
  }
  /* The table stays the panel's width and each line's code scrolls inside
     its own cell (by --sx-old / --sx-new, set from the wheel; in split view
     each side on its own), so the line numbers and hunk headers stay put
     without anything having to be painted over the code. */
  .no-wrap .diff-table .line {
    max-width: 0;
    overflow: hidden;
  }
  .no-wrap .diff-table:not(.split) .line {
    width: 100%;
  }
  .no-wrap .diff-table:not(.split) .line-row > .line {
    text-indent: calc(-1 * var(--sx-new, 0px));
  }
  .no-wrap .diff-table.split .line-row > .line:nth-child(2) {
    text-indent: calc(-1 * var(--sx-old, 0px));
  }
  .no-wrap .diff-table.split .line-row > .line:nth-child(4) {
    text-indent: calc(-1 * var(--sx-new, 0px));
  }

  .diff-viewer.no-wrap .diff-header {
    left: 0;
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

  /* Keyboard-focused line (↑/↓ navigation) — an accent bar on the code's left
     edge plus a soft tint layered over the added/removed colour. It sits on the
     code cell, not the row, so it never collides with the gutter's staged
     strip. Space stages/unstages this line. */
  .diff-viewer .line-row:focus {
    outline: none;
  }
  /* A ⇧-arrow range: tinted so you can see what Space will stage. */
  .diff-viewer .line-row.in-range .line,
  .diff-viewer .line-row.in-range .gutter {
    background-image: linear-gradient(var(--color-accent-subtle), var(--color-accent-subtle));
  }
  /* Only for keyboard focus: clicking a line focuses its row (so arrows and
     Space keep working) but shouldn't paint a highlight. */
  .diff-viewer .line-row:focus-visible .line,
  :global(:root[data-input='keyboard']) .diff-viewer .line-row:focus .line {
    box-shadow: inset 2px 0 0 var(--color-accent);
    background-image: linear-gradient(var(--color-accent-subtle), var(--color-accent-subtle));
  }

  .line-row.addition,
  .line.addition {
    background: var(--color-diff-added-bg);
  }
  /* The text keeps its own (syntax) colours: the tint and the +/− mark say
     what changed. */
  .line-row.addition .line,
  .line.addition,
  .line-row.deletion .line,
  .line.deletion {
    color: var(--color-diff-changed-text);
  }

  .line-row.deletion,
  .line.deletion {
    background: var(--color-diff-removed-bg);
  }

  .line.empty {
    background: var(--color-bg-secondary);
  }
  .whole-note {
    flex: none;
    margin-left: var(--spacing-2);
    padding: 1px 6px;
    border-radius: var(--radius-sm);
    background: var(--color-bg-control);
    color: var(--color-text-tertiary);
    font-family: var(--font-family-ui);
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-medium);
  }

  /* A wholly new or deleted file: no green or red on every line. The header
     says what happened; the lines stay plain, with just the +/− marks in green
     or red (fading still marks what isn't staged). */
  .whole-file .line-row.addition,
  .whole-file .line-row.deletion,
  .whole-file .line.addition,
  .whole-file .line.deletion,
  .whole-file .gutter.addition,
  .whole-file .gutter.deletion {
    background: transparent;
  }
  .whole-file .line-row.addition .line,
  .whole-file .line-row.deletion .line,
  .whole-file .line.addition,
  .whole-file .line.deletion {
    color: var(--color-diff-context-text);
  }

  .mono {
    font-family: var(--font-family-mono);
  }
</style>
