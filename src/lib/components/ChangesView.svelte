<script lang="ts">
  import { onDragEnd } from '$lib/util/pointer';
  import { undoLastCommitWithNotice } from '$lib/util/undoNotice';
  import Kbd from '$lib/components/ui/Kbd.svelte';
  import { reveal } from '$lib/util/motion';
  /**
   * The Changes view (SPEC §3): a centred column of four cards with a down
   * arrow between each — Changed ↓ Staged ↓ Committed ↓ On <forge> — showing
   * where work is. Each file row unfolds an inline diff preview while the diff
   * panel is closed; with it open, choosing a file shows it there.
   */
  import type { RepoStore, ChangesSection } from '$lib/stores/repo.svelte';
  import type { StatusEntry } from '$lib/types';
  import ConfirmDialog from '$lib/components/ui/ConfirmDialog.svelte';
  import MoveCommitsDialog from '$lib/components/MoveCommitsDialog.svelte';
  import type { MovedCommits } from '$lib/commands/advanced';
  import ContextMenu from '$lib/components/ui/ContextMenu.svelte';
  import CtxItem from '$lib/components/ui/CtxItem.svelte';
  import CtxSep from '$lib/components/ui/CtxSep.svelte';
  import ActionButton from '$lib/components/ui/ActionButton.svelte';
  import SectionCard from '$lib/components/changes/SectionCard.svelte';
  import InlinePreview from '$lib/components/changes/InlinePreview.svelte';
  import ScrollRows from '$lib/components/changes/ScrollRows.svelte';
  import CommitComposer from '$lib/components/changes/CommitComposer.svelte';
  import CheckboxCheckIcon from '$lib/components/icons/CheckboxCheckIcon.svelte';
  import { useToast } from '$lib/stores/toast.svelte';
  import { usePreferences } from '$lib/stores/preferences.svelte';
  import { usePanels } from '$lib/stores/panels.svelte';
  import { useKeybindings } from '$lib/stores/keybindings.svelte';
  import { useOpenWith } from '$lib/stores/openWith.svelte';
  import { copyText, revealPath } from '$lib/util/os';
  import {
    handleListKeydown,
    focusListItem,
    isTextEntry,
    mayGrabFocus,
    cycleRegionFocus,
  } from '$lib/util/listNav';
  import { fileParts, plural, remoteLabel, statusWord } from '$lib/util/wording';
  import { fullTime, relTime, shortTime, timeTip } from '$lib/util/time';
  import { tooltip } from '$lib/actions/tooltip';
  import { displayChord } from '$lib/keybindings/keymap';
  import { onMount, tick, untrack } from 'svelte';

  let {
    repo,
    onManageAccounts,
  }: {
    repo: RepoStore;
    /** Open Settings › Accounts (from the composer's account menu). */
    onManageAccounts?: () => void;
  } = $props();

  const prefs = usePreferences();
  const panels = usePanels();
  const kb = useKeybindings();
  const openWith = useOpenWith();
  onMount(() => {
    if (!openWith.loaded) void openWith.load();
  });

  /** Files waiting for the discard confirmation. */
  let pendingDiscard = $state<{ files: StatusEntry[]; stagedToo: boolean; all: boolean } | null>(
    null,
  );
  /** The ▾ beside Stash for later: the other ways to stash (git stash
   *  --staged / --keep-index), which are also palette commands. */
  let stashMenu = $state<{ x: number; y: number } | null>(null);
  function openStashMenu(e: MouseEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    stashMenu = { x: r.left, y: r.bottom + 2 };
  }
  let fileMenu = $state<{
    x: number;
    y: number;
    path: string;
    side: Side;
    /** The range's files when the clicked row is in it (else null). */
    range: StatusEntry[] | null;
    inStaged: boolean;
    inUnstaged: boolean;
  } | null>(null);

  /**
   * Discard files, asking first unless the user opted out (Discard all always
   * asks). From Changed only their unstaged edits go; `stagedToo` (Staged, or
   * Discard all) throws away everything uncommitted in them.
   */
  function requestDiscard(files: StatusEntry[], stagedToo = false, all = false) {
    if (!files.length || repo.busy) return;
    if (prefs.current.confirmBeforeDiscard || all) pendingDiscard = { files, stagedToo, all };
    else void runDiscard(files, stagedToo);
  }

  function runDiscard(files: StatusEntry[], stagedToo: boolean): Promise<void> {
    range = null;
    allRange = null;
    if (files.length === 1 && !stagedToo) return repo.discard(files[0].path);
    // A rename's old path goes back too.
    const paths = [
      ...new Set(files.flatMap((e) => (stagedToo && e.origPath ? [e.path, e.origPath] : [e.path]))),
    ];
    return repo.discardFiles(paths, stagedToo);
  }

  function discardTitle(p: { files: StatusEntry[]; stagedToo: boolean; all: boolean }): string {
    if (p.all) return 'Discard all changes?';
    return p.files.length === 1 ? 'Discard changes' : `Discard changes to ${p.files.length} files?`;
  }
  function discardMessage(p: { files: StatusEntry[]; stagedToo: boolean; all: boolean }): string {
    const n = p.files.length;
    const added = p.files.some((e) => e.status === 'new');
    const gone = added ? ' New files are deleted.' : '';
    if (p.all)
      return `Throws away every uncommitted change — staged or not — in ${plural(n, 'file')}, back to the last commit.${gone} This cannot be undone. (Stash keeps them for later instead.)`;
    if (n === 1 && !p.stagedToo)
      return `Discard all changes to “${p.files[0].path}”? This reverts the file to its last committed state and cannot be undone.`;
    if (p.stagedToo)
      return `Throws away everything uncommitted in ${n === 1 ? `“${p.files[0].path}”` : `these ${n} files`}, staged or not.${gone} This cannot be undone.`;
    return `Throws away the unstaged changes in these ${n} files (anything staged is kept).${gone} This cannot be undone.`;
  }

  // ── The two file lists ─────────────────────────────────────────────────────

  type Side = 'changed' | 'staged';
  /** A file list: one of the two, or One list's (`all`). */
  type ListKey = Side | 'all';
  /** Path order, 2 before 10 (one collator: `localeCompare` makes a new one
   *  per comparison). */
  const byPath = new Intl.Collator(undefined, { numeric: true });

  const changed = $derived(repo.status?.unstaged ?? []);
  const staged = $derived(repo.status?.staged ?? []);
  const changedByPath = $derived(new Map(changed.map((e) => [e.path, e])));
  const stagedByPath = $derived(new Map(staged.map((e) => [e.path, e])));
  /** Every file with uncommitted changes, once each (a partly staged one is
   *  in both lists). */
  /** Whether the last commit has a file at `path` (Blame shows it as
   *  committed): not a new file, or a rename's new name. A deleted one is
   *  still there. */
  function inLastCommit(path: string): boolean {
    const s = stagedByPath.get(path);
    if (s) return s.status !== 'new' && s.status !== 'renamed';
    return changedByPath.get(path)?.status !== 'new';
  }
  const everything = $derived([...staged, ...changed.filter((e) => !stagedByPath.has(e.path))]);

  const entries = (side: Side) => (side === 'changed' ? changed : staged);

  // ── One list (Settings › One List for Changes) ─────────────────────────────
  // Every file once, in path order, with a tick for staged (a dash when only
  // some of it is). A row shows its unstaged change while it has one, else
  // what's staged; Space or the tick stages or unstages the whole file.

  const combined = $derived(prefs.current.combineChangeLists);
  const allFiles = $derived([...everything].sort((a, b) => byPath.compare(a.path, b.path)));
  const stageState = (path: string): 'staged' | 'partly' | 'unstaged' =>
    stagedByPath.has(path) ? (changedByPath.has(path) ? 'partly' : 'staged') : 'unstaged';
  /** The list a file's row stands for: where its diff and actions come from. */
  const sideOf = (path: string): Side => (changedByPath.has(path) ? 'changed' : 'staged');
  const combinedIdx = $derived(allFiles.findIndex((e) => repo.selection?.file === e.path));
  const combinedEl = () => rootEl?.querySelector<HTMLElement>('[data-file-list="all"]') ?? null;

  async function selectCombined(i: number, keepRange = false) {
    const e = allFiles[i];
    if (!e) return;
    range = null;
    if (!keepRange) allRange = null;
    // Only waits when the row has to be scrolled into view first.
    const scrolled = focusCombined(i);
    if (scrolled) await scrolled;
    await repo.select(e.path, sideOf(e.path) === 'staged');
    await tick();
    void focusCombined(i);
  }

  // Several files at once, as in the two lists: ⇧↑ / ⇧↓ / ⇧-click grow a
  // range from where it started, ⌘A takes every file; Space ticks or unticks
  // them all, ⌘⌫ discards them. A plain move or click ends it.
  let allRange = $state<number | null>(null);
  const allBounds = $derived.by((): [number, number] | null => {
    if (allRange === null || combinedIdx < 0 || combinedIdx === allRange) return null;
    return [Math.min(allRange, combinedIdx), Math.max(allRange, combinedIdx)];
  });
  const allRangeEntries = $derived(
    allBounds ? allFiles.slice(allBounds[0], allBounds[1] + 1) : null,
  );
  const inAllRange = (i: number) => !!allBounds && i >= allBounds[0] && i <= allBounds[1];
  /** Untick them all when every one is staged, else tick them all. */
  const allRangeStaged = $derived(!!allRangeEntries?.every((e) => stageState(e.path) === 'staged'));
  async function toggleRange() {
    const files = allRangeEntries?.map((e) => e.path);
    if (!files || repo.busy) return;
    if (allRangeStaged) await repo.unstageAll(files);
    else await repo.stageAll(files);
  }
  function extendCombined(i: number) {
    if (combinedIdx < 0) return void selectCombined(i);
    if (allRange === null) allRange = combinedIdx;
    void selectCombined(i, true);
  }
  function selectAllCombined() {
    if (!allFiles.length) return;
    allRange = allFiles.length > 1 ? 0 : null;
    void selectCombined(allFiles.length - 1, true);
  }

  // Drag down the ticks, as down the diff's line ticks: pressing one sets
  // what they'll all be (the opposite of that file's), every tick the pointer
  // passes over while held shows it, and letting go applies it in one go.
  let tickDrag = $state<{ stage: boolean; paths: Set<string> } | null>(null);
  /** The click that follows a press-and-release was handled by the drag. */
  let tickClickDone = false;
  let stopTickDrag: (() => void) | null = null;
  const shownState = (path: string) =>
    tickDrag?.paths.has(path) ? (tickDrag.stage ? 'staged' : 'unstaged') : stageState(path);
  function tickDown(ev: PointerEvent, path: string) {
    if (ev.button > 0 || repo.busy) return;
    ev.preventDefault(); // no text selection, and the row keeps its focus
    tickDrag = { stage: stageState(path) !== 'staged', paths: new Set([path]) };
    stopTickDrag?.();
    stopTickDrag = onDragEnd(endTickDrag, () => (tickDrag = null));
  }
  function tickEnter(path: string) {
    if (!tickDrag || tickDrag.paths.has(path)) return;
    tickDrag = { stage: tickDrag.stage, paths: new Set(tickDrag.paths).add(path) };
  }
  async function endTickDrag() {
    const d = tickDrag;
    if (!d) return;
    tickClickDone = true;
    setTimeout(() => (tickClickDone = false));
    const paths = [...d.paths].filter((p) =>
      d.stage ? stageState(p) !== 'staged' : stageState(p) !== 'unstaged',
    );
    try {
      if (paths.length === 1) await toggleStaged(paths[0]);
      else if (paths.length && d.stage) await repo.stageAll(paths);
      else if (paths.length) await repo.unstageAll(paths);
    } finally {
      tickDrag = null;
    }
  }
  function tickClick(ev: MouseEvent, path: string) {
    ev.stopPropagation();
    if (tickClickDone) return;
    void toggleStaged(path);
  }

  /** Tick or untick: stage the whole file, or unstage it all. */
  async function toggleStaged(path: string) {
    if (repo.busy) return;
    if (stageState(path) === 'staged') await repo.unstage(path);
    else await repo.stage(path);
  }

  function onCombinedKeydown(e: KeyboardEvent) {
    if (e.key === 'Tab' && !e.shiftKey && !e.metaKey && !e.ctrlKey && !e.altKey) {
      if (composer?.focusSummary()) e.preventDefault();
      return;
    }
    const i = combinedIdx;
    const cur = allFiles[i];
    const plain = !e.metaKey && !e.ctrlKey && !e.altKey && !e.shiftKey;
    if (isSelectAll(e)) {
      e.preventDefault();
      selectAllCombined();
      return;
    }
    if (cur && e.key === 'Enter' && e.shiftKey) {
      e.preventDefault();
      openFull(sideOf(cur.path), cur);
      return;
    }
    const shiftOnly = e.shiftKey && !e.metaKey && !e.ctrlKey && !e.altKey;
    if (cur && shiftOnly && (e.key === 'ArrowDown' || e.key === 'ArrowUp')) {
      e.preventDefault();
      const next = i + (e.key === 'ArrowDown' ? 1 : -1);
      if (next >= 0 && next < allFiles.length) extendCombined(next);
      return;
    }
    if ((e.key === ' ' || e.key === 'Spacebar') && allRangeEntries) {
      e.preventDefault();
      void toggleRange();
      return;
    }
    if (e.key === 'Escape' && allRange !== null) {
      e.preventDefault();
      allRange = null;
      return;
    }
    if (cur && isDiscardKey(e) && !repo.busy) {
      e.preventDefault();
      const files = allRangeEntries ?? [cur];
      requestDiscard(
        files,
        files.some((f) => stagedByPath.has(f.path)),
      );
      return;
    }
    if (plain && e.key === 'ArrowDown' && i === allFiles.length - 1 && commitsOpen) {
      e.preventDefault();
      enterCommits(0);
      return;
    }
    handleListKeydown(e, {
      count: allFiles.length,
      index: i,
      select: (j) => void selectCombined(j),
      toggle: (j) => void toggleStaged(allFiles[j].path),
      activate: (j) => choose(sideOf(allFiles[j].path), allFiles[j]),
    });
  }
  const isStagedSide = (side: Side) => side === 'staged';

  /** Mirrors SectionCard's rule, for moving between the two lists. */
  const isOpen = (id: ChangesSection, hasAction: boolean) => repo.sectionOverrides[id] ?? hasAction;

  /** A partly staged file is in both lists; say how much is on this side. */
  function partialText(side: Side, e: StatusEntry): string | null {
    if (side === 'changed') {
      if (!stagedByPath.has(e.path)) return null;
      return `${plural(e.additions + e.deletions, 'line')} not staged`;
    }
    const rest = changedByPath.get(e.path);
    if (!rest) return null;
    const here = e.additions + e.deletions;
    return `${here} of ${here + rest.additions + rest.deletions} lines`;
  }

  function isSelected(side: Side, e: StatusEntry): boolean {
    return repo.selection?.file === e.path && repo.selection?.staged === isStagedSide(side);
  }

  /** The selected row in each list, found once (rows ask per render). */
  const selIdx = $derived({
    changed: changed.findIndex((e) => isSelected('changed', e)),
    staged: staged.findIndex((e) => isSelected('staged', e)),
  });
  function selectedIndex(side: Side): number {
    return selIdx[side];
  }

  let rootEl = $state<HTMLDivElement>();
  const listEl = (side: Side) =>
    rootEl?.querySelector<HTMLElement>(`[data-file-list="${side}"]`) ?? null;

  async function selectAndFocus(side: Side, i: number) {
    const e = entries(side)[i];
    if (!e) return;
    const scrolling = focusRow(side, i);
    if (scrolling) await scrolling;
    await repo.select(e.path, isStagedSide(side));
  }

  // ── Long lists render only the rows near what's visible ────────────────────
  // Rows are a fixed height, so a list of thousands of files keeps a few dozen
  // rows in the page, with spacers standing in for the rest.

  /** Lists shorter than this render every row. */
  const WINDOW_MIN = 150;
  /** Rows rendered beyond each edge of the visible area. */
  const OVERSCAN = 12;
  let views = $state<Record<ListKey, { top: number; height: number; row: number }>>({
    changed: { top: 0, height: 400, row: 35 },
    staged: { top: 0, height: 400, row: 35 },
    all: { top: 0, height: 400, row: 35 },
  });
  let scrollers = $state<Partial<Record<ListKey, ScrollRows>>>({});
  /** The open inline preview's height (it sits among the rows). */
  let previewHeight = $state(0);

  function setView(side: ListKey, top: number, height: number, row: number) {
    const v = views[side];
    if (v.top !== top || v.height !== height || v.row !== row) views[side] = { top, height, row };
  }

  /** The rows of `side` to render: [start, end). */
  function windowOf(side: ListKey, n: number): [number, number] {
    if (n < WINDOW_MIN) return [0, n];
    const v = views[side];
    const first = Math.floor(v.top / v.row);
    const last = Math.ceil((v.top + v.height) / v.row);
    return [Math.max(0, first - OVERSCAN), Math.min(n, last + OVERSCAN)];
  }

  /** Focus row `i`; if it isn't rendered (outside the window), scroll it
   *  in first and return the wait for it to render. */
  function focusRow(side: Side, i: number): Promise<void> | undefined {
    if (listEl(side)?.querySelector(`[data-nav-index="${i}"]`)) {
      focusListItem(listEl(side), i);
      return undefined;
    }
    scrollers[side]?.scrollToRow(i, views[side].row);
    return tick().then(() => focusListItem(listEl(side), i));
  }

  /** [`focusRow`] for One list. */
  function focusCombined(i: number): Promise<void> | undefined {
    if (combinedEl()?.querySelector(`[data-nav-index="${i}"]`)) {
      focusListItem(combinedEl(), i);
      return undefined;
    }
    scrollers.all?.scrollToRow(i, views.all.row);
    return tick().then(() => focusListItem(combinedEl(), i));
  }

  // ── Inline preview (SPEC §3.3) ─────────────────────────────────────────────
  // With the diff panel closed, choosing a row unfolds the start of its diff
  // beneath it; with the panel open, the panel shows the chosen file instead.

  let previewKey = $state<string | null>(null);
  const keyOf = (side: Side, e: StatusEntry) => `${side}:${e.path}`;

  function choose(side: Side, e: StatusEntry) {
    range = null;
    allRange = null;
    void repo.select(e.path, isStagedSide(side));
    if (panels.details) return;
    const key = keyOf(side, e);
    previewKey = previewKey === key ? null : key;
  }

  /** ⇧⏎ / "Open full diff": the file in the diff panel. */
  function openFull(side: Side, e: StatusEntry) {
    void repo.select(e.path, isStagedSide(side));
    previewKey = null;
    panels.setDetails(true);
  }

  // Opening the panel puts the preview away.
  $effect(() => {
    if (panels.details) untrack(() => (previewKey = null));
  });

  /** The selected row's diff, once loaded (null while it loads). */
  function previewDiff(side: Side, e: StatusEntry) {
    const d = repo.diff;
    return d && d.path === e.path && isSelected(side, e) ? d : null;
  }

  // ── Staging, keeping the keyboard on the list ──────────────────────────────

  /** Stage (Changed) or unstage (Staged) row `i`, then select the row that
   *  took its place, or follow the file if its list emptied. */
  async function moveRow(side: Side, i: number) {
    const e = entries(side)[i];
    if (!e || repo.busy) return;
    if (side === 'changed') await repo.stage(e.path);
    else await repo.unstage(e.path);
    await tick();
    const list = entries(side);
    if (list.length) {
      await selectAndFocus(side, Math.min(i, list.length - 1));
      return;
    }
    const other: Side = side === 'changed' ? 'staged' : 'changed';
    const j = entries(other).findIndex((x) => x.path === e.path);
    if (j >= 0) await selectAndFocus(other, j);
  }

  /** Stage all (Changed) or unstage all (Staged), then keep the keyboard on
   *  the files: on the selected one in its new list, else the first there. */
  async function moveAll(side: Side) {
    const files = entries(side);
    if (!files.length || repo.busy) return;
    const active = document.activeElement;
    // Only take focus back if it was on these lists (or already lost), never
    // from the message box or another panel.
    const hadFocus =
      !active || active === document.body || (!!rootEl?.contains(active) && !isTextEntry(active));
    const selectedPath = files[selectedIndex(side)]?.path ?? null;
    // One list: keep the selected file selected, showing what's now staged
    // (or, after Unstage all, its unstaged change).
    const keep = combined ? repo.selection?.file : null;
    if (side === 'changed') await repo.stageAll(files.map((e) => e.path));
    else await repo.unstageAll(files.map((e) => e.path));
    await tick();
    const active2 = document.activeElement;
    if (!hadFocus && active2 && active2 !== document.body) return;
    if (combined) {
      if (keep && allFiles.some((e) => e.path === keep))
        await repo.select(keep, sideOf(keep) === 'staged');
      return focusFileList();
    }
    const other: Side = side === 'changed' ? 'staged' : 'changed';
    const j = selectedPath ? entries(other).findIndex((x) => x.path === selectedPath) : -1;
    if (j >= 0) await selectAndFocus(other, j);
    else if (entries(other).length) await focusRow(other, 0);
    else focusFileList();
  }

  // ⌘⇧S / ⌘⇧U / Discard all from the keymap.
  $effect(() =>
    repo.requests.on('changes', (kind) => {
      if (kind === 'discard-all') requestDiscard(everything, true, true);
      else void moveAll(kind === 'stage-all' ? 'changed' : 'staged');
    }),
  );

  function moveSelected(side: Side) {
    if (rangeFiles(side)) return void moveRange(side);
    const i = selectedIndex(side);
    if (i >= 0) void moveRow(side, i);
  }

  // ── Drag files between Changed and Staged ───────────────────────────────────
  // A row (or the range it's in) dragged onto the other list stages or
  // unstages it, as Space would.
  const FILES_TYPE = 'application/x-commitment-files';
  let dragFrom = $state<Side | null>(null);
  let dropOver = $state<Side | null>(null);

  function onFilesDragStart(ev: DragEvent, side: Side, i: number, path: string) {
    if (!ev.dataTransfer) return;
    const paths = inRange(side, i) ? (rangeFiles(side) ?? [path]) : [path];
    ev.dataTransfer.setData(FILES_TYPE, JSON.stringify({ side, paths }));
    ev.dataTransfer.setData('text/plain', paths.join('\n'));
    ev.dataTransfer.effectAllowed = 'move';
    dragFrom = side;
  }
  function onFilesDragOver(ev: DragEvent, side: Side) {
    if (!ev.dataTransfer?.types.includes(FILES_TYPE) || dragFrom === side) return;
    ev.preventDefault();
    ev.dataTransfer.dropEffect = 'move';
    dropOver = side;
  }
  function onFilesDragLeave(ev: DragEvent, side: Side) {
    const to = ev.relatedTarget as Node | null;
    if (to && (ev.currentTarget as Node).contains(to)) return;
    if (dropOver === side) dropOver = null;
  }
  async function onFilesDrop(ev: DragEvent, side: Side) {
    dropOver = null;
    dragFrom = null;
    const raw = ev.dataTransfer?.getData(FILES_TYPE);
    if (!raw) return;
    ev.preventDefault();
    const { side: from, paths } = JSON.parse(raw) as { side: Side; paths: string[] };
    if (from === side || !paths.length || repo.busy) return;
    range = null;
    if (side === 'staged') await repo.stageAll(paths);
    else await repo.unstageAll(paths);
  }

  // ── Several files at once: ⇧↑ / ⇧↓ grow a range from where it started ─────
  // The range lives in one list; Space (or the header button) stages or
  // unstages every file in it. Any plain move or click ends it.
  let range = $state<{ side: Side; anchor: number } | null>(null);

  /** The [from, to] rows of the range in `side`, or null (none / one row). */
  function rangeBounds(side: Side): [number, number] | null {
    if (!range || range.side !== side) return null;
    const i = selectedIndex(side);
    if (i < 0 || i === range.anchor) return null;
    return [Math.min(range.anchor, i), Math.max(range.anchor, i)];
  }
  function rangeFiles(side: Side): string[] | null {
    const b = rangeBounds(side);
    return b
      ? entries(side)
          .slice(b[0], b[1] + 1)
          .map((e) => e.path)
      : null;
  }
  function rangeEntries(side: Side): StatusEntry[] | null {
    const b = rangeBounds(side);
    return b ? entries(side).slice(b[0], b[1] + 1) : null;
  }
  /** ⇧-click: a range from the selected row to this one. */
  function extendTo(side: Side, i: number) {
    const cur = selectedIndex(side);
    if (cur < 0) return choose(side, entries(side)[i]);
    if (!range || range.side !== side) range = { side, anchor: cur };
    void selectAndFocus(side, i);
  }
  /** ⌘A: every file in `side` (the range runs from the first to the last,
   *  with the last selected), ready for Space, ⌘⌫ or the header buttons. */
  async function selectAll(side: Side) {
    const list = entries(side);
    if (!list.length) return;
    if (!isOpen(side, true)) {
      repo.sectionOverrides = { ...repo.sectionOverrides, [side]: true };
      await tick();
    }
    range = list.length > 1 ? { side, anchor: 0 } : null;
    await selectAndFocus(side, list.length - 1);
  }
  /** ⌘A / Ctrl+A with no modifiers besides. */
  function isSelectAll(e: KeyboardEvent): boolean {
    return (e.metaKey || e.ctrlKey) && !e.altKey && !e.shiftKey && (e.key === 'a' || e.key === 'A');
  }
  /** ⌘⌫: the range, else the selected file. */
  function discardSelected(side: Side) {
    const cur = entries(side)[selectedIndex(side)];
    const files = rangeEntries(side) ?? (cur ? [cur] : []);
    requestDiscard(files, side === 'staged');
  }
  function inRange(side: Side, i: number): boolean {
    const b = rangeBounds(side);
    return !!b && i >= b[0] && i <= b[1];
  }

  async function moveRange(side: Side) {
    const files = rangeFiles(side);
    const b = rangeBounds(side);
    if (!files || !b || repo.busy) return;
    range = null;
    if (side === 'changed') await repo.stageAll(files);
    else await repo.unstageAll(files);
    await tick();
    const list = entries(side);
    if (list.length) await selectAndFocus(side, Math.min(b[0], list.length - 1));
  }

  /**
   * Row keys: Space stages / unstages, ⏎ toggles the preview, ⇧⏎ opens the
   * full diff, `u` unstages, ⌘⌫ discards (asking first when that setting is
   * on). ↓ off the end of Changed carries on into Staged, and ↑ back.
   */
  const DISCARD_KEYS = ['Backspace', 'Delete'];
  /** ⌘⌫ (or ⌘⌦) discards: every action that destroys something takes ⌘ (the
   *  same as deleting a branch or a stash), so a stray ⌫ can't. */
  const isDiscardKey = (e: KeyboardEvent) =>
    (e.metaKey || e.ctrlKey) && !e.altKey && !e.shiftKey && DISCARD_KEYS.includes(e.key);
  const toast = useToast();
  async function undoLast() {
    await undoLastCommitWithNotice(toast, repo, repo.undoableCommit?.summary);
  }

  /** The Move commits dialog, with the commits ticked to begin with: the
   *  one open in the panel, else the latest. */
  let moving = $state<string[] | null>(null);
  function openMove() {
    const open = repo.history.changesCommit;
    const first = repo.unpushed.find((c) => c.oid === open) ?? repo.unpushed[0];
    if (first) moving = [first.oid];
  }
  function moved(r: MovedCommits) {
    moving = null;
    const what = plural(r.moved, 'commit');
    toast.addToast(
      `Moved ${what} to ${r.created ? 'a new branch, ' : ''}${r.branch}.`,
      'success',
      6000,
      { label: `Switch to ${r.branch}`, onClick: () => void repo.checkout(r.branch) },
    );
  }

  let composer = $state<{ focusSummary: () => boolean }>();
  /** Tab out of the commit message: the next panel, as from the file lists. */
  function tabOutOfMessage() {
    const workspace = rootEl?.closest<HTMLElement>('main') ?? document.body;
    cycleRegionFocus(workspace, document.activeElement, 1);
  }

  function onListKeydown(e: KeyboardEvent, side: Side) {
    // Tab from a file goes into the commit message (Summary), then on to the
    // next panel from there.
    if (e.key === 'Tab' && !e.shiftKey && !e.metaKey && !e.ctrlKey && !e.altKey) {
      if (composer?.focusSummary()) e.preventDefault();
      return;
    }
    const list = entries(side);
    const i = selectedIndex(side);
    const cur = list[i];
    const plain = !e.metaKey && !e.ctrlKey && !e.altKey && !e.shiftKey;
    if (isSelectAll(e)) {
      e.preventDefault();
      void selectAll(side);
      return;
    }
    if (cur && e.key === 'Enter' && e.shiftKey) {
      e.preventDefault();
      openFull(side, cur);
      return;
    }
    // ⇧↑ / ⇧↓: grow or shrink the range (within this list).
    const shiftOnly = e.shiftKey && !e.metaKey && !e.ctrlKey && !e.altKey;
    if (cur && shiftOnly && (e.key === 'ArrowDown' || e.key === 'ArrowUp')) {
      e.preventDefault();
      if (!range || range.side !== side) range = { side, anchor: i };
      const next = i + (e.key === 'ArrowDown' ? 1 : -1);
      if (next >= 0 && next < list.length) void selectAndFocus(side, next);
      return;
    }
    // Space with a range stages / unstages all of it (⇧ may still be held).
    if ((e.key === ' ' || e.key === 'Spacebar') && rangeFiles(side)) {
      e.preventDefault();
      void moveRange(side);
      return;
    }
    if (['ArrowDown', 'ArrowUp', 'Home', 'End', 'Escape'].includes(e.key) && range) {
      range = null;
      if (e.key === 'Escape') {
        e.preventDefault();
        return;
      }
    }
    if (
      cur &&
      !repo.busy &&
      kb.is(e, 'unstage-file') &&
      (side === 'staged' || stagedByPath.has(cur.path))
    ) {
      e.preventDefault();
      void repo.unstage(cur.path);
      return;
    }
    if (cur && plain && !repo.busy) {
      if (DISCARD_KEYS.includes(e.key)) return; // Plain ⌫ does nothing: ⌘⌫ discards.
    }
    if (cur && isDiscardKey(e) && !repo.busy) {
      e.preventDefault();
      discardSelected(side);
      return;
    }
    // One keyboard focus down the page: ↓ off the end of a list carries on
    // into the next open list (Changed → Staged → Committed), ↑ back.
    if (plain && e.key === 'ArrowDown' && i === list.length - 1) {
      if (side === 'changed' && staged.length && stagedOpen) {
        e.preventDefault();
        void selectAndFocus('staged', 0);
        return;
      }
      if (commitsOpen) {
        e.preventDefault();
        enterCommits(0);
        return;
      }
    }
    if (plain && e.key === 'ArrowUp' && side === 'staged' && i <= 0) {
      if (changed.length && changedOpen) {
        e.preventDefault();
        void selectAndFocus('changed', changed.length - 1);
        return;
      }
    }
    handleListKeydown(e, {
      count: list.length,
      index: i,
      select: (j) => void selectAndFocus(side, j),
      toggle: (j) => void moveRow(side, j),
      activate: (j) => choose(side, list[j]),
    });
  }

  /** .gitignore lines that would ignore a new file: it, its kind, its folder. */
  function ignoreChoices(path: string): { label: string; pattern: string }[] {
    const slash = path.lastIndexOf('/');
    const name = path.slice(slash + 1);
    const dot = name.lastIndexOf('.');
    const out = [{ label: `Ignore ${name}`, pattern: `/${path}` }];
    if (dot > 0) {
      const ext = name.slice(dot);
      out.push({ label: `Ignore all ${ext} files`, pattern: `*${ext}` });
    }
    if (slash > 0) {
      const dir = path.slice(0, slash);
      out.push({ label: `Ignore the folder ${dir}/`, pattern: `/${dir}/` });
    }
    return out;
  }
  async function ignore(pattern: string) {
    fileMenu = null;
    try {
      const added = await repo.addToGitignore(pattern);
      toast.addToast(
        added ? `Added ${pattern} to .gitignore.` : `.gitignore already has ${pattern}.`,
        added ? 'success' : 'info',
        3000,
      );
    } catch {
      // Shown by the store.
    }
  }

  /** The Committed card's right-click menu. */
  let commitMenu = $state<{ x: number; y: number; oid: string; i: number } | null>(null);

  function pushUpTo(oid: string) {
    commitMenu = null;
    void repo.pushToCommit(oid).catch(() => {});
  }

  function openFileMenu(e: MouseEvent, side: Side, i: number, path: string) {
    e.preventDefault();
    fileMenu = {
      x: e.clientX,
      y: e.clientY,
      path,
      side,
      range: inRange(side, i) ? rangeEntries(side) : null,
      inStaged: stagedByPath.has(path),
      inUnstaged: changedByPath.has(path),
    };
  }

  // Keep a file selected so the diff panel and roving focus have a target:
  // the first file in an open section, once the status first arrives and
  // whenever the selected file leaves the lists (a file that moved to the
  // other list stays selected there). A collapsed section holds no
  // selection: collapsing it clears the selection, and ↑/↓ (below) picks
  // the first file again.
  // One list: its card is `changed`, open or shut for both.
  const changedOpen = $derived(
    combined ? isOpen('changed', everything.length > 0) : isOpen('changed', changed.length > 0),
  );
  const stagedOpen = $derived(combined ? changedOpen : isOpen('staged', staged.length > 0));
  let pickedOnce = false;
  $effect(() => {
    // Read everything up front so this re-runs when the status arrives (a
    // short-circuit on an empty selection would otherwise never track them).
    const lists = { changed, staged };
    const open = { changed: changedOpen, staged: stagedOpen };
    const sel = repo.selection;
    untrack(() => {
      if (sel) {
        pickedOnce = true;
        const side: Side = sel.staged ? 'staged' : 'changed';
        if (!lists[side].some((e) => e.path === sel.file)) {
          // Staging its last lines (or unstaging them) moved the file to the
          // other list: follow it there rather than jumping to another file.
          const other: Side = sel.staged ? 'changed' : 'staged';
          if (lists[other].some((e) => e.path === sel.file)) {
            if (!open[other]) repo.sectionOverrides = { ...repo.sectionOverrides, [other]: true };
            void repo.select(sel.file, other === 'staged');
            return;
          }
          return pickFirst(open);
        }
        if (!open[side]) repo.clearSelection();
        return;
      }
      if (!pickedOnce && (lists.changed.length || lists.staged.length)) pickFirst(open);
    });
  });

  function pickFirst(open: Record<Side, boolean>) {
    pickedOnce = true;
    if (combined) {
      const first = allFiles[0];
      if (open.changed && first) void repo.select(first.path, sideOf(first.path) === 'staged');
      else if (repo.selection) repo.clearSelection();
      return;
    }
    if (open.changed && changed[0]) void repo.select(changed[0].path, false);
    else if (open.staged && staged[0]) void repo.select(staged[0].path, true);
    else if (repo.selection) repo.clearSelection();
  }

  /** Focus landing on the container itself (a click on empty space, or a
   *  panel jump with no row to take it) goes on to the selected file's row,
   *  so the keyboard is never parked on the container. With no file
   *  selected it stays here, where ↑/↓ picks the first one. */
  function onRootFocus(e: FocusEvent) {
    if (e.target !== rootEl) return;
    if (combined) {
      if (combinedIdx >= 0) void focusCombined(combinedIdx);
      return;
    }
    for (const side of ['changed', 'staged'] as Side[]) {
      const i = selectedIndex(side);
      if (i >= 0 && listEl(side)?.querySelector(`[data-nav-index="${i}"]`)) {
        focusListItem(listEl(side), i);
        return;
      }
    }
  }

  /** ↑/↓ with no file selected: the first file, opening its section. */
  async function onRootKeydown(e: KeyboardEvent) {
    if (e.defaultPrevented) return;
    // ⌘A anywhere but a text field or the commits list: every changed file
    // (the staged ones when nothing is unstaged).
    if (isSelectAll(e)) {
      const target = e.target as HTMLElement;
      if (isTextEntry(target) || target.closest('[data-commit-list]')) return;
      if (combined) return;
      const side: Side | null = changed.length ? 'changed' : staged.length ? 'staged' : null;
      if (!side) return;
      e.preventDefault();
      await selectAll(side);
      return;
    }
    if (repo.selection) return;
    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
    if (e.metaKey || e.ctrlKey || e.altKey || e.shiftKey) return;
    const target = e.target as HTMLElement;
    if (isTextEntry(target) || target.closest('[data-commit-list], [role="listbox"]')) return;
    if (combined) {
      if (!allFiles.length) return;
      e.preventDefault();
      if (!changedOpen) repo.sectionOverrides = { ...repo.sectionOverrides, changed: true };
      await tick();
      await selectCombined(0);
      return;
    }
    const side: Side | null = changed.length ? 'changed' : staged.length ? 'staged' : null;
    if (!side) return;
    e.preventDefault();
    if (!isOpen(side, true)) repo.sectionOverrides = { ...repo.sectionOverrides, [side]: true };
    await tick();
    await selectAndFocus(side, 0);
  }

  // Grab focus once when the view first has rows (never mid-refresh, and
  // never while the user is typing a commit message).
  let grabFocus = $state(false);
  onMount(() => (grabFocus = true));
  $effect(() => {
    if (!grabFocus || (!changed.length && !staged.length) || !repo.selection) return;
    grabFocus = false;
    if (mayGrabFocus()) untrack(() => focusFileList());
  });

  /** Focus the selected file in its list (or the first file). */
  function focusFileList() {
    if (combined) {
      if (allFiles.length) void selectCombined(Math.max(combinedIdx, 0));
      return;
    }
    for (const side of ['changed', 'staged'] as Side[]) {
      const i = selectedIndex(side);
      if (i >= 0) return void focusRow(side, i);
    }
    if (changed.length) void focusRow('changed', 0);
    else if (staged.length) void focusRow('staged', 0);
  }

  // ── Committed and On <forge> ───────────────────────────────────────────────
  // Their full contents (commit list, Push / Fetch / Pull) arrive in SPEC §14
  // step 5; for now each says where the branch stands.

  const status = $derived(repo.status);
  const remote = $derived(remoteLabel(repo.remotes, status?.upstream));
  const ahead = $derived(status?.ahead ?? 0);
  const behind = $derived(status?.behind ?? 0);
  /** Its remote branch was deleted (usually after its pull request). */
  const gone = $derived(!!status?.branch && !!status?.upstreamGone);
  /** …and everything on it is already in the base: nothing to push, it's done
   *  with. */
  const mergedGone = $derived(gone && !!status?.mergedInto && !!status?.baseBranch);
  /** A branch with somewhere to push it, but no upstream yet. */
  const unpublished = $derived(
    !!status?.branch && !status?.upstream && !gone && repo.remotes.length > 0,
  );

  /** Commits to push: ahead of the upstream, or — unpublished, or its remote
   *  branch deleted before its work was merged — every commit not on any
   *  remote branch. None without a remote to push to, or once merged. */
  const pushCount = $derived(
    repo.remotes.length === 0 || mergedGone
      ? 0
      : unpublished || gone
        ? repo.unpushed.length
        : ahead,
  );

  // Committed rows share the page's one keyboard focus with the file lists:
  // the cursor is null while a file is selected. ↑/↓ move, and the commit
  // under the cursor shows in the right panel (its files and their diffs), as
  // a file's diff does; ⏎ or a click opens the panel, ⇧⏎ opens the commit in
  // History; ↑ off the top goes back to the files.
  let commitCursor = $state<number | null>(null);
  const commitsOpen = $derived(
    repo.remotes.length > 0 &&
      !mergedGone &&
      repo.unpushed.length > 0 &&
      isOpen('committed', pushCount > 0),
  );
  $effect(() => {
    if (repo.selection) untrack(() => (commitCursor = null));
  });
  // One way into the page by keyboard (←/→, Tab): the selected file, else the
  // commit cursor, else the first row of the first open list. Two rows that
  // both took focus would send ← / → to the wrong one first.
  const firstListSide = $derived<Side | null>(
    changed.length && changedOpen ? 'changed' : staged.length && stagedOpen ? 'staged' : null,
  );
  function fileTabStop(side: Side, e: StatusEntry, i: number): boolean {
    if (repo.selection) return isSelected(side, e);
    return commitCursor === null && side === firstListSide && i === 0;
  }
  const commitTabStop = $derived(!repo.selection && !firstListSide ? 0 : -1);

  function enterCommits(i: number) {
    repo.clearSelection();
    commitCursor = i;
    const c = repo.unpushed[i];
    if (c) void repo.history.peekCommit(c.oid);
    void tick().then(() =>
      focusListItem(rootEl?.querySelector<HTMLElement>('[data-commit-list]'), i),
    );
  }

  /** ⏎ or a click: the commit in the right panel. */
  function openCommit(i: number) {
    if (!repo.unpushed[i]) return;
    enterCommits(i);
    panels.setDetails(true);
  }
  /** A click: the commit in the right panel, or, when it's already there,
   *  the panel closed. */
  function clickCommit(i: number) {
    const c = repo.unpushed[i];
    if (c && panels.details && repo.history.changesCommit === c.oid && !repo.selection) {
      commitCursor = i;
      panels.setDetails(false);
      return;
    }
    openCommit(i);
  }
  /** ⇧⏎: the commit in History. */
  async function commitInHistory(i: number) {
    const c = repo.unpushed[i];
    if (!c) return;
    commitCursor = i;
    await repo.setView('history');
    await repo.history.selectCommit(c.oid);
  }
  // A commit that's gone (pushed, undone) leaves the panel.
  $effect(() => {
    const oid = repo.history.changesCommit;
    if (oid && !repo.unpushed.some((c) => c.oid === oid))
      untrack(() => {
        repo.history.changesCommit = null;
        commitCursor = null;
      });
  });
  function onCommitsKeydown(e: KeyboardEvent) {
    const i = Math.min(commitCursor ?? 0, repo.unpushed.length - 1);
    const plain = !e.metaKey && !e.ctrlKey && !e.altKey && !e.shiftKey;
    if (plain && e.key === 'ArrowUp' && i <= 0) {
      const side: Side | null =
        staged.length && stagedOpen ? 'staged' : changed.length && changedOpen ? 'changed' : null;
      if (side) {
        e.preventDefault();
        commitCursor = null;
        void selectAndFocus(side, entries(side).length - 1);
        return;
      }
    }
    if (e.key === 'Enter' && e.shiftKey && !e.metaKey && !e.ctrlKey && !e.altKey) {
      e.preventDefault();
      void commitInHistory(i);
      return;
    }
    handleListKeydown(e, {
      count: repo.unpushed.length,
      index: i,
      select: (j) => enterCommits(j),
      activate: (j) => openCommit(j),
    });
  }

  /** All four cards are empty: none is faded (there's nothing to stand out
   *  from). */
  const allEmpty = $derived(
    changed.length === 0 && staged.length === 0 && pushCount === 0 && behind === 0,
  );

  /** Nothing changed, staged, committed or to pull, on a branch that tracks a
   *  remote one: the top of the page says so. */
  const upToDate = $derived(
    !!status?.upstream &&
      changed.length === 0 &&
      staged.length === 0 &&
      pushCount === 0 &&
      behind === 0,
  );

  /** Merged, deleted on the remote, and nothing uncommitted: the top of the
   *  page says so, with the way back to the base. */
  const mergedDone = $derived(mergedGone && changed.length === 0 && staged.length === 0);

  async function leaveMerged() {
    try {
      const { branch, base, pulled } = await repo.leaveMergedBranch();
      const brought = pulled ? `, brought ${plural(pulled, 'new commit')} into ${base}` : '';
      toast.addToast(`Switched to ${base}${brought} and deleted ${branch}.`, 'success', 4000);
    } catch {
      // Shown by the store (repo.error).
    }
  }
  const leaveTitle = $derived(
    `Switch to ${status?.baseBranch}, bring it up to date from ${remote}, and delete ${status?.branch} here. Its changes are already in ${status?.mergedInto}.`,
  );

  /** When it was last checked, in the all-clear message. */
  const allClearNote = $derived.by(() => {
    const at = repo.remoteOverview?.lastFetched;
    return `Nothing changed, staged or to push, and nothing new on ${remote}.${
      at ? ` Last checked ${relTime(at)}.` : ''
    }`;
  });

  const remoteStatus = $derived(
    repo.remotes.length === 0
      ? 'no remote yet'
      : mergedGone
        ? `merged into ${status?.baseBranch}, branch deleted`
        : gone
          ? 'branch deleted there'
          : unpublished
            ? 'branch is local only'
            : behind > 0
              ? `↓ ${behind} to pull`
              : 'nothing new to pull',
  );
</script>

<!-- With no file selected, ↑/↓ anywhere here picks the first one
     (data-arrow-entry: an arrow pressed with nothing focused lands here). -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="changes"
  bind:this={rootEl}
  tabindex="-1"
  data-focus-target
  data-arrow-entry
  onkeydown={onRootKeydown}
  onfocus={onRootFocus}
>
  <div class="column" class:all-clear-column={upToDate || mergedDone}>
    {#if upToDate}
      <!-- Nothing changed, staged, committed or to pull: no empty cards, just
           that, and a way to check for anything new. -->
      <div class="all-clear" role="status">
        <svg
          class="all-clear-icon"
          width="28"
          height="28"
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          stroke-width="2.4"
          stroke-linecap="round"
          stroke-linejoin="round"
          aria-hidden="true"
        >
          <path d="M5 12.5 10 17.5 19 7" />
        </svg>
        <h2 class="all-clear-title">All up to date</h2>
        <p class="all-clear-with">with <span class="mono">{status?.upstream}</span></p>
        <p class="all-clear-note">{allClearNote}</p>
        <ActionButton
          chord={kb.chordFor('fetch')}
          disabled={repo.busy}
          title="Check {remote} for new commits"
          onclick={() => repo.fetch(repo.syncRemote)}>↻ Fetch</ActionButton
        >
      </div>
    {:else if mergedDone}
      <!-- Its work is in the base and the remote deleted it (a merged pull
           request): not "local only" with commits to push, but done with. -->
      <div class="all-clear" role="status">
        <svg
          class="all-clear-icon"
          width="28"
          height="28"
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          stroke-width="2.4"
          stroke-linecap="round"
          stroke-linejoin="round"
          aria-hidden="true"
        >
          <path d="M5 12.5 10 17.5 19 7" />
        </svg>
        <h2 class="all-clear-title">Merged into {status?.baseBranch}</h2>
        <p class="all-clear-with">
          Everything on <span class="mono">{status?.branch}</span> is in
          <span class="mono">{status?.mergedInto}</span>
        </p>
        <p class="all-clear-note">
          {remote} deleted the branch after merging it. Nothing is lost by deleting it here too.
        </p>
        <ActionButton
          variant="primary"
          disabled={repo.busy}
          title={leaveTitle}
          onclick={leaveMerged}>Switch to {status?.baseBranch} and delete branch</ActionButton
        >
      </div>
    {:else}
      {#if combined}
        <SectionCard
          {repo}
          id="changed"
          title="Changes"
          description="tick a file to stage it for the next commit"
          count={allFiles.length}
          tone="accent"
          hasAction={allFiles.length > 0}
          fade={!allEmpty}
        >
          {#snippet actions()}
            {#if allRangeEntries}
              <ActionButton chord="Space" disabled={repo.busy} onclick={toggleRange}
                >{allRangeStaged ? 'Unstage' : 'Stage'} {allRangeEntries.length}</ActionButton
              >
            {:else if combinedIdx >= 0}
              {@const cur = allFiles[combinedIdx]}
              <ActionButton
                chord="Space"
                disabled={repo.busy}
                onclick={() => toggleStaged(cur.path)}
                >{stageState(cur.path) === 'staged' ? 'Unstage' : 'Stage'}</ActionButton
              >
            {/if}
            {#if changed.length}
              <ActionButton
                chord={kb.chordFor('stage-all')}
                disabled={repo.busy}
                onclick={() => moveAll('changed')}>Stage all</ActionButton
              >
            {/if}
            {#if staged.length}
              <ActionButton
                chord={kb.chordFor('unstage-all')}
                disabled={repo.busy}
                onclick={() => moveAll('staged')}>Unstage all</ActionButton
              >
            {/if}
            {#if allFiles.length && !allRangeEntries}
              <ActionButton
                chord={kb.chordFor('discard-all')}
                disabled={repo.busy || repo.inConflict}
                title="Throw away every uncommitted change, staged or not (asks first)"
                onclick={() => requestDiscard(everything, true, true)}>Discard all…</ActionButton
              >
            {/if}
            <ActionButton
              chord={kb.chordFor('stash')}
              disabled={!allFiles.length || repo.busy || repo.inConflict}
              title="Put all uncommitted changes aside for later"
              onclick={() => repo.stashSave(null, true)}>Stash for later</ActionButton
            >
            <ActionButton
              disabled={!allFiles.length || repo.busy || repo.inConflict}
              title="More ways to stash: only what's staged, or keeping it staged"
              aria-label="More ways to stash"
              onclick={openStashMenu}>▾</ActionButton
            >
          {/snippet}
          {#if allFiles.length}
            {@render combinedList()}
          {:else}
            <p class="empty">No changes. Edit a file and it shows up here.</p>
          {/if}
          <CommitComposer
            bind:this={composer}
            {repo}
            {onManageAccounts}
            onBackToFiles={focusFileList}
            onTabOut={tabOutOfMessage}
          />
        </SectionCard>
      {:else}
        <SectionCard
          {repo}
          id="changed"
          title="Changed"
          description="edited, not staged yet"
          count={changed.length}
          tone="warning"
          hasAction={changed.length > 0}
          fade={!allEmpty}
        >
          {#snippet actions()}
            {#if selectedIndex('changed') >= 0}
              {@const n = rangeFiles('changed')?.length}
              <ActionButton
                chord="Space"
                disabled={repo.busy}
                title={n ? `Stage the ${n} selected files` : 'Stage the selected file'}
                onclick={() => moveSelected('changed')}>{n ? `Stage ${n}` : 'Stage'}</ActionButton
              >
            {/if}
            <ActionButton
              chord={kb.chordFor('stage-all')}
              disabled={!changed.length || repo.busy}
              onclick={() => moveAll('changed')}>Stage all</ActionButton
            >
            {#if rangeFiles('changed')}
              {@const n = rangeFiles('changed')?.length}
              <ActionButton
                chord="Mod+Backspace"
                disabled={repo.busy}
                title="Throw away the unstaged changes in the {n} selected files"
                onclick={() => discardSelected('changed')}>Discard {n}…</ActionButton
              >
            {/if}
            {#if (changed.length || staged.length) && !rangeFiles('changed')}
              <ActionButton
                chord={kb.chordFor('discard-all')}
                disabled={repo.busy || repo.inConflict}
                title="Throw away every uncommitted change, staged or not (asks first)"
                onclick={() => requestDiscard(everything, true, true)}>Discard all…</ActionButton
              >
            {/if}
            <ActionButton
              chord={kb.chordFor('stash')}
              disabled={(!changed.length && !staged.length) || repo.busy || repo.inConflict}
              title="Put all uncommitted changes aside for later"
              onclick={() => repo.stashSave(null, true)}>Stash for later</ActionButton
            >
            <ActionButton
              disabled={(!changed.length && !staged.length) || repo.busy || repo.inConflict}
              title="More ways to stash: only what's staged, or keeping it staged"
              aria-label="More ways to stash"
              onclick={openStashMenu}>▾</ActionButton
            >
          {/snippet}
          <div
            class="drop-zone"
            class:drop-over={dropOver === 'changed'}
            role="group"
            aria-label="Changed: drop staged files here to unstage them"
            ondragover={(ev) => onFilesDragOver(ev, 'changed')}
            ondragleave={(ev) => onFilesDragLeave(ev, 'changed')}
            ondrop={(ev) => onFilesDrop(ev, 'changed')}
          >
            {#if changed.length}
              {@render fileList('changed', 'Changed files')}
            {:else}
              <p class="empty">
                {staged.length
                  ? 'Nothing left to stage. Every change is in Staged.'
                  : 'No changes. Edit a file and it shows up here.'}
              </p>
            {/if}
          </div>
        </SectionCard>

        {@render arrow()}

        <SectionCard
          {repo}
          id="staged"
          title="Staged"
          description="going in the next commit"
          count={staged.length}
          tone="accent"
          hasAction={staged.length > 0}
          fade={!allEmpty}
        >
          {#snippet actions()}
            {#if selectedIndex('staged') >= 0}
              {@const n = rangeFiles('staged')?.length}
              <ActionButton
                chord="Space"
                disabled={repo.busy}
                title={n ? `Unstage the ${n} selected files` : 'Unstage the selected file'}
                onclick={() => moveSelected('staged')}
                >{n ? `Unstage ${n}` : 'Unstage'}</ActionButton
              >
            {/if}
            <ActionButton
              chord={kb.chordFor('unstage-all')}
              disabled={!staged.length || repo.busy}
              onclick={() => moveAll('staged')}>Unstage all</ActionButton
            >
          {/snippet}
          <div
            class="drop-zone"
            class:drop-over={dropOver === 'staged'}
            role="group"
            aria-label="Staged: drop changed files here to stage them"
            ondragover={(ev) => onFilesDragOver(ev, 'staged')}
            ondragleave={(ev) => onFilesDragLeave(ev, 'staged')}
            ondrop={(ev) => onFilesDrop(ev, 'staged')}
          >
            {#if staged.length}
              {@render fileList('staged', 'Staged files')}
            {:else}
              <p class="empty">
                Nothing staged yet. Pick files in Changed and press Space, Stage all, or drag them
                here.
              </p>
            {/if}
          </div>
          <CommitComposer
            bind:this={composer}
            {repo}
            {onManageAccounts}
            onBackToFiles={focusFileList}
            onTabOut={tabOutOfMessage}
          />
        </SectionCard>
      {/if}

      {@render arrow()}

      <SectionCard
        {repo}
        id="committed"
        title="Committed"
        description={mergedGone ? `already in ${status?.mergedInto}` : `not on ${remote} yet`}
        count={pushCount}
        countNoun="commit"
        hasAction={pushCount > 0}
        fade={!allEmpty}
      >
        {#snippet actions()}
          {#if repo.undoableCommit && !mergedGone}
            <ActionButton
              chord={kb.chordFor('undo-last-commit')}
              disabled={repo.busy}
              title="Take back “{repo.undoableCommit
                .summary}” as if you hadn't committed: its changes come back, staged, and its message back in the commit box"
              onclick={undoLast}>Undo last</ActionButton
            >
          {/if}
          {#if repo.unpushed.length && !mergedGone && !status?.detached}
            <ActionButton
              disabled={repo.busy}
              title="Move commits that aren't pushed yet to another branch, or a new one"
              onclick={openMove}>Move…</ActionButton
            >
          {/if}
          {#if pushCount > 0 && status?.upstream && repo.compare.currentComparison?.base === status.upstream}
            {@const c = repo.compare.currentComparison}
            <ActionButton
              chord={kb.chordFor('compare-branches')}
              title="Every file that differs between {c.compare} and {c.base}: what you'd push"
              onclick={() => void repo.compare.openComparison(c.base, c.compare)}
              >Compare…</ActionButton
            >
          {/if}
          {#if repo.needsForcePush}
            <ActionButton
              chord={kb.chordFor('force-push')}
              disabled={repo.busy}
              title="{status?.upstream} has {plural(
                behind,
                'commit',
              )} {status?.branch} doesn't, usually because a rebase rewrote them. Force push to replace them with yours"
              onclick={() => repo.requestForcePush()}>↑ Force push {pushCount}</ActionButton
            >
          {:else if repo.diverged}
            <ActionButton
              chord={kb.chordFor('pull')}
              disabled={repo.busy}
              title="Both sides changed: {status?.upstream} has {plural(
                behind,
                'commit',
              )} {status?.branch} doesn't. Pull to combine them with yours, then push"
              onclick={() => repo.pull(repo.syncRemote)}>↓ Pull {behind} first</ActionButton
            >
          {:else if !mergedGone}
            <ActionButton
              chord={kb.chordFor('push')}
              disabled={repo.busy}
              title={unpublished
                ? `Publish ${status?.branch} to ${remote} and push its commits`
                : gone
                  ? `${remote} deleted ${status?.branch}; push it there again with its commits`
                  : `Push to ${status?.upstream}`}
              onclick={() => repo.push(repo.syncRemote)}
              >↑ {unpublished ? 'Publish' : gone ? 'Push again' : 'Push'} {pushCount}</ActionButton
            >
          {/if}
        {/snippet}
        {#if repo.remotes.length === 0}
          <p class="empty">This repository has no remote yet.</p>
        {:else if mergedGone}
          <p class="empty">
            Every commit is already in {status?.mergedInto}, merged as part of its pull request.
          </p>
        {:else if repo.unpushed.length}
          <ScrollRows noun="commit">
            <ul
              class="rows"
              role="listbox"
              aria-label="Commits not on {remote} yet"
              data-commit-list
              class:exact-times={prefs.current.absoluteTimes}
              onkeydown={onCommitsKeydown}
            >
              {#each repo.unpushed as c, i (c.oid)}
                <li class="row-item">
                  <button
                    class="row commit-row"
                    role="option"
                    aria-selected={commitCursor === i}
                    data-nav-index={i}
                    tabindex={(commitCursor ?? commitTabStop) === i ? 0 : -1}
                    title="{c.summary} — see its files (again to close them; ⇧⏎ opens it in History)"
                    onclick={() => clickCommit(i)}
                    oncontextmenu={(ev) => {
                      ev.preventDefault();
                      commitMenu = { x: ev.clientX, y: ev.clientY, oid: c.oid, i };
                    }}
                  >
                    <span class="summary">{c.summary}</span>
                    <span class="sha mono">{c.shortOid}</span>
                    <span class="when" title={timeTip(c.timestamp)}>{shortTime(c.timestamp)}</span>
                    <span class="stat wide">
                      {#if c.additions}<span class="add">+{c.additions}</span>{/if}
                      {#if c.deletions}<span class="del">−{c.deletions}</span>{/if}
                    </span>
                  </button>
                </li>
              {/each}
            </ul>
          </ScrollRows>
          {#if pushCount > repo.unpushed.length}
            <p class="empty">and {plural(pushCount - repo.unpushed.length, 'more commit')}</p>
          {/if}
        {:else}
          <p class="empty">Every commit is on {remote}.</p>
        {/if}
      </SectionCard>

      {@render arrow()}

      <SectionCard
        {repo}
        id="remote"
        title="On {remote}"
        description={remoteStatus}
        tone={unpublished || (gone && !mergedGone) ? 'muted' : 'success'}
        hasAction={behind > 0 || mergedGone}
        fade={!allEmpty}
        keepActions={repo.remotes.length > 0}
      >
        {#snippet actions()}
          {#if mergedGone}
            <ActionButton disabled={repo.busy} title={leaveTitle} onclick={leaveMerged}
              >Switch to {status?.baseBranch} and delete branch</ActionButton
            >
          {:else if behind > 0}
            <ActionButton
              chord={kb.chordFor('pull')}
              disabled={repo.busy}
              title="Bring {status?.upstream}'s new commits into {status?.branch}"
              onclick={() => repo.pull(repo.syncRemote)}>↓ Pull {behind}</ActionButton
            >
          {:else}
            <ActionButton
              chord={kb.chordFor('fetch')}
              disabled={repo.busy}
              title="Check {remote} for new commits"
              onclick={() => repo.fetch(repo.syncRemote)}>↻ Fetch</ActionButton
            >
          {/if}
        {/snippet}
        {@const ov = repo.remoteOverview}
        <dl class="facts">
          <div class="fact">
            <dt>Branch on {remote}</dt>
            <dd class={status?.upstream ? 'mono' : ''}>
              {status?.upstream ??
                (mergedGone
                  ? 'Deleted after it was merged'
                  : gone
                    ? 'Deleted'
                    : 'Not published yet')}
            </dd>
          </div>
          {#if ov?.latest}
            <div class="fact long">
              <dt>Latest commit there</dt>
              <dd title={fullTime(ov.latest.timestamp)}>
                <span class="wrap">{ov.latest.summary}</span>
                <span class="faint">· {relTime(ov.latest.timestamp)}</span>
              </dd>
            </div>
          {/if}
          {#if ov?.base}
            <div class="fact">
              <dt>Compared with {ov.base}</dt>
              <dd>
                {#if ov.onBase}
                  This is {ov.base}
                {:else if ov.baseBehind === 0}
                  Up to date · 0 new commits on {ov.base}
                {:else if ov.baseBehind}
                  <span class="behind">{ov.baseBehind} behind {ov.base}</span>
                {/if}
                {#if !ov.onBase && ov.baseRef && status?.branch && (ov.baseAhead || ov.baseBehind)}
                  {@const baseRef = ov.baseRef}
                  {@const branch = status.branch}
                  {@const compareChord = kb.chordFor('compare-branches')}
                  <button
                    class="compare-link"
                    use:tooltip={`Every file that differs between ${branch} and ${ov.base}${compareChord ? ` (${displayChord(compareChord)})` : ''}`}
                    onclick={() => void repo.compare.openComparison(baseRef, branch)}
                    >Compare…{#if compareChord}<Kbd chord={compareChord} />{/if}</button
                  >
                {/if}
              </dd>
            </div>
          {/if}
          <div class="fact">
            <dt>Last checked</dt>
            <dd title={ov?.lastFetched ? timeTip(ov.lastFetched) : undefined}>
              {ov?.lastFetched ? relTime(ov.lastFetched) : 'Never'}
            </dd>
          </div>
        </dl>
      </SectionCard>
    {/if}
  </div>
</div>

{#snippet arrow()}
  <div class="arrow" aria-hidden="true">
    <svg width="14" height="20" viewBox="0 0 14 20">
      <path d="M7 1v16M2 12l5 5 5-5" stroke="currentColor" stroke-width="1.6" fill="none" />
    </svg>
  </div>
{/snippet}

{#snippet combinedList()}
  {@const [start, end] = windowOf('all', allFiles.length)}
  {@const cur = combinedIdx >= 0 ? allFiles[combinedIdx] : null}
  {@const previewAt =
    !panels.details && cur && previewKey === keyOf(sideOf(cur.path), cur) ? combinedIdx : -1}
  {@const row = views.all.row}
  <ScrollRows
    noun="file"
    bind:this={scrollers.all}
    onview={(top, height, r) => setView('all', top, height, r)}
  >
    <ul
      class="rows"
      role="listbox"
      aria-label="Changed files"
      aria-multiselectable="true"
      data-file-list="all"
      onkeydown={onCombinedKeydown}
    >
      {#if start > 0}
        <li
          class="spacer"
          aria-hidden="true"
          style:height="{start * row + (previewAt >= 0 && previewAt < start ? previewHeight : 0)}px"
        ></li>
      {/if}
      {#each allFiles.slice(start, end) as e, k (e.path)}
        {@const i = start + k}
        {@const side = sideOf(e.path)}
        {@const word = statusWord(e.status)}
        {@const parts = fileParts(e.path)}
        {@const state = shownState(e.path)}
        {@const all = changedByPath.get(e.path)}
        {@const both = stagedByPath.get(e.path)}
        <li class="row-item" oncontextmenu={(ev) => openFileMenu(ev, side, i, e.path)}>
          <button
            class="row"
            role="option"
            aria-selected={repo.selection?.file === e.path || inAllRange(i)}
            aria-checked={state === 'staged' ? 'true' : state === 'partly' ? 'mixed' : 'false'}
            data-nav-index={i}
            tabindex={(combinedIdx >= 0 ? combinedIdx : 0) === i && commitCursor === null ? 0 : -1}
            title={e.origPath ? `${e.origPath} → ${e.path}` : e.path}
            onclick={(ev) => (ev.shiftKey ? extendCombined(i) : choose(side, e))}
            onpointerenter={() => tickEnter(e.path)}
          >
            <span
              class="tick {state}"
              role="presentation"
              title={state === 'staged'
                ? 'Staged: untick to unstage'
                : state === 'partly'
                  ? 'Partly staged: tick to stage the rest'
                  : 'Not staged: tick to stage (or drag down the ticks)'}
              onpointerdown={(ev) => tickDown(ev, e.path)}
              onclick={(ev) => tickClick(ev, e.path)}
            >
              {#if state === 'staged'}<CheckboxCheckIcon />{:else if state === 'partly'}<span
                  class="dash"
                ></span>{/if}
            </span>
            <span class="word {word.tone}">{word.label}</span>
            <span class="name">
              {parts.name}{#if parts.dir}<span class="dir">{parts.dir}</span>{/if}
            </span>
            {#if state === 'partly' && all && both}
              <span class="part-staged" title="Partly staged"
                >{both.additions + both.deletions} of {both.additions +
                  both.deletions +
                  all.additions +
                  all.deletions} lines staged</span
              >
            {/if}
            <span class="stat">
              {#if e.additions}<span class="add">+{e.additions}</span>{/if}
              {#if e.deletions}<span class="del">−{e.deletions}</span>{/if}
            </span>
          </button>
        </li>
        {#if !panels.details && previewKey === keyOf(side, e)}
          <li
            class="preview-item"
            role="presentation"
            transition:reveal
            bind:clientHeight={previewHeight}
          >
            <InlinePreview diff={previewDiff(side, e)} onOpenFull={() => openFull(side, e)} />
          </li>
        {/if}
      {/each}
      {#if end < allFiles.length}
        <li
          class="spacer"
          aria-hidden="true"
          style:height="{(allFiles.length - end) * row + (previewAt >= end ? previewHeight : 0)}px"
        ></li>
      {/if}
    </ul>
  </ScrollRows>
{/snippet}

{#snippet fileList(side: Side, label: string)}
  {@const list = entries(side)}
  {@const [start, end] = windowOf(side, list.length)}
  {@const sel = selectedIndex(side)}
  {@const previewAt = !panels.details && previewKey?.startsWith(side + ':') ? sel : -1}
  {@const row = views[side].row}
  <ScrollRows
    noun="file"
    bind:this={scrollers[side]}
    onview={(top, height, r) => setView(side, top, height, r)}
  >
    <ul
      class="rows"
      role="listbox"
      aria-label={label}
      aria-multiselectable="true"
      data-file-list={side}
      onkeydown={(e) => onListKeydown(e, side)}
    >
      {#if start > 0}
        <li
          class="spacer"
          aria-hidden="true"
          style:height="{start * row + (previewAt >= 0 && previewAt < start ? previewHeight : 0)}px"
        ></li>
      {/if}
      {#each list.slice(start, end) as e, k (e.path)}
        {@const i = start + k}
        {@const word = statusWord(e.status)}
        {@const parts = fileParts(e.path)}
        {@const partial = partialText(side, e)}
        <li class="row-item" oncontextmenu={(ev) => openFileMenu(ev, side, i, e.path)}>
          <button
            class="row"
            role="option"
            draggable={!repo.busy && !repo.inConflict}
            ondragstart={(ev) => onFilesDragStart(ev, side, i, e.path)}
            ondragend={() => (dropOver = null)}
            aria-selected={isSelected(side, e) || inRange(side, i)}
            data-nav-index={i}
            tabindex={fileTabStop(side, e, i) ? 0 : -1}
            title={e.origPath ? `${e.origPath} → ${e.path}` : e.path}
            onclick={(ev) => (ev.shiftKey ? extendTo(side, i) : choose(side, e))}
          >
            <span class="word {word.tone}">{word.label}</span>
            <span class="name">
              {parts.name}{#if parts.dir}<span class="dir">{parts.dir}</span>{/if}
            </span>
            {#if partial}
              <span class="pill" title="Partly staged: {partial}">
                <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true">
                  <circle
                    cx="5"
                    cy="5"
                    r="4"
                    stroke="currentColor"
                    stroke-width="1.3"
                    fill="none"
                  />
                  <path d="M5 1a4 4 0 0 1 0 8z" fill="currentColor" />
                </svg>
                <span class="pill-text">Partly staged · {partial}</span>
              </span>
            {/if}
            <span class="stat">
              {#if e.additions}<span class="add">+{e.additions}</span>{/if}
              {#if e.deletions}<span class="del">−{e.deletions}</span>{/if}
            </span>
          </button>
        </li>
        {#if !panels.details && previewKey === keyOf(side, e)}
          <li
            class="preview-item"
            role="presentation"
            transition:reveal
            bind:clientHeight={previewHeight}
          >
            <InlinePreview diff={previewDiff(side, e)} onOpenFull={() => openFull(side, e)} />
          </li>
        {/if}
      {/each}
      {#if end < list.length}
        <li
          class="spacer"
          aria-hidden="true"
          style:height="{(list.length - end) * row + (previewAt >= end ? previewHeight : 0)}px"
        ></li>
      {/if}
    </ul>
  </ScrollRows>
{/snippet}

{#if stashMenu}
  <ContextMenu x={stashMenu.x} y={stashMenu.y} open onclose={() => (stashMenu = null)}>
    <CtxItem
      shortcut={kb.chordFor('stash')}
      disabled={repo.busy || repo.inConflict}
      onclick={() => {
        stashMenu = null;
        void repo.stashSave(null, true);
      }}>Stash everything for later</CtxItem
    >
    <CtxItem
      shortcut={kb.chordFor('stash-staged')}
      disabled={!staged.length || repo.busy || repo.inConflict}
      onclick={() => {
        stashMenu = null;
        void repo.stashSaveWith(null, { stagedOnly: true });
      }}>Stash only what's staged</CtxItem
    >
    <CtxItem
      shortcut={kb.chordFor('stash-keep-index')}
      disabled={!staged.length || repo.busy || repo.inConflict}
      onclick={() => {
        stashMenu = null;
        void repo.stashSaveWith(null, { keepIndex: true, includeUntracked: true });
      }}>Stash everything, keeping what's staged</CtxItem
    >
  </ContextMenu>
{/if}
{#if fileMenu}
  {@const m = fileMenu}
  <ContextMenu x={m.x} y={m.y} open onclose={() => (fileMenu = null)}>
    {#if m.inUnstaged}
      <CtxItem
        disabled={repo.busy}
        onclick={() => {
          repo.stage(m.path);
          fileMenu = null;
        }}
        shortcut="Space">Stage</CtxItem
      >
    {/if}
    {#if m.inStaged}
      <CtxItem
        disabled={repo.busy}
        onclick={() => {
          repo.unstage(m.path);
          fileMenu = null;
        }}
        shortcut="u">Unstage</CtxItem
      >
    {/if}
    {#if m.range}
      <CtxItem
        danger
        disabled={repo.busy}
        onclick={() => {
          requestDiscard(m.range ?? [], m.side === 'staged');
          fileMenu = null;
        }}
        shortcut="Mod+Backspace">Discard {m.range.length} files…</CtxItem
      >
    {:else if m.side === 'changed' && m.inUnstaged}
      <CtxItem
        danger
        disabled={repo.busy}
        onclick={() => {
          const e = changedByPath.get(m.path);
          if (e) requestDiscard([e]);
          fileMenu = null;
        }}
        shortcut="Mod+Backspace">Discard changes…</CtxItem
      >
    {:else if m.side === 'staged'}
      <CtxItem
        danger
        disabled={repo.busy}
        onclick={() => {
          const e = stagedByPath.get(m.path);
          if (e) requestDiscard([e], true);
          fileMenu = null;
        }}
        shortcut="Mod+Backspace">Discard changes (staged too)…</CtxItem
      >
    {/if}
    <CtxItem
      disabled={repo.busy || repo.inConflict}
      onclick={() => {
        const paths = m.range ? m.range.map((e) => e.path) : [m.path];
        void repo.stashSaveWith(null, { paths, includeUntracked: true });
        fileMenu = null;
      }}
      >{m.range ? `Stash ${m.range.length} files for later` : 'Stash this file for later'}</CtxItem
    >
    <CtxSep />
    <CtxItem
      shortcut={kb.chordFor('open-file')}
      onclick={() => {
        void repo.openInExternalEditor(m.path);
        fileMenu = null;
      }}>{openWith.label(m.path)}</CtxItem
    >
    <CtxItem
      onclick={() => {
        revealPath(`${repo.path}/${m.path}`);
        fileMenu = null;
      }}>Reveal in file manager</CtxItem
    >
    <CtxItem
      onclick={() => {
        copyText(m.path, 'Path copied');
        fileMenu = null;
      }}>Copy path</CtxItem
    >
    {#if (changedByPath.get(m.path) ?? stagedByPath.get(m.path))?.status !== 'new'}
      <CtxItem
        onclick={() => {
          void repo.history.showFileHistory(m.path);
          fileMenu = null;
        }}>File history</CtxItem
      >
      {#if inLastCommit(m.path)}
        <CtxItem
          onclick={() => {
            repo.showBlame(m.path);
            fileMenu = null;
          }}>Blame (as last committed)</CtxItem
        >
      {/if}
    {:else if !m.inStaged && !m.range}
      <!-- Not tracked yet: it can be ignored instead. -->
      <CtxSep />
      {#each ignoreChoices(m.path) as c (c.pattern)}
        <CtxItem disabled={repo.busy} onclick={() => ignore(c.pattern)}>{c.label}</CtxItem>
      {/each}
    {/if}
  </ContextMenu>
{/if}

{#if commitMenu}
  {@const m = commitMenu}
  <ContextMenu x={m.x} y={m.y} open onclose={() => (commitMenu = null)}>
    <CtxItem
      onclick={() => {
        commitMenu = null;
        openCommit(m.i);
      }}>See its files</CtxItem
    >
    <CtxItem
      onclick={() => {
        commitMenu = null;
        void commitInHistory(m.i);
      }}>Show in History</CtxItem
    >
    {#if repo.canPushToCommit(m.oid)}
      <CtxSep />
      <CtxItem disabled={repo.busy} onclick={() => pushUpTo(m.oid)}
        >Push up to here (keep {plural(m.i, 'newer commit')})</CtxItem
      >
    {/if}
  </ContextMenu>
{/if}

{#if moving}
  <MoveCommitsDialog {repo} initial={moving} onclose={() => (moving = null)} ondone={moved} />
{/if}

{#if pendingDiscard}
  {@const p = pendingDiscard}
  <ConfirmDialog
    title={discardTitle(p)}
    message={discardMessage(p)}
    code={p.files.length > 1 ? p.files.map((e) => e.path).join('\n') : undefined}
    confirmText={p.files.length > 1 ? `Discard ${p.files.length}` : 'Discard'}
    danger
    onconfirm={async () => {
      const { files, stagedToo } = p;
      pendingDiscard = null;
      await runDiscard(files, stagedToo);
    }}
    oncancel={() => (pendingDiscard = null)}
  />
{/if}

<style>
  /* The centre column scrolls; cards sit in a centred column up to 860px. */
  /* The container takes focus only as a stand-in (no file selected yet, or
     a click on empty space). base.css's [data-focus-target] bar on it drew a
     stray line down the edge beside the views sidebar, so it gets none. */
  .changes:focus-visible {
    box-shadow: none;
  }
  .changes {
    height: 100%;
    overflow-y: auto;
    padding: var(--spacing-6);
    outline: none;
  }
  .column {
    display: flex;
    flex-direction: column;
    gap: var(--spacing-1);
    max-width: 860px;
    margin: 0 auto;
  }

  /* "All up to date": in place of the four (empty) sections, a message in
     the middle of the page with Fetch. */
  .all-clear-column {
    min-height: 100%;
    justify-content: center;
  }
  .all-clear {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--spacing-2);
    padding: var(--spacing-6) var(--spacing-4) 10vh;
    text-align: center;
  }
  .all-clear-icon {
    box-sizing: content-box;
    padding: 14px;
    margin-bottom: var(--spacing-2);
    border-radius: 999px;
    background: var(--color-success-subtle);
    color: var(--color-success-text);
  }
  .all-clear-title {
    margin: 0;
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-semibold);
    color: var(--color-text-primary);
  }
  .all-clear-with {
    margin: 0;
    color: var(--color-text-secondary);
  }
  .all-clear-note {
    margin: 0 0 var(--spacing-3);
    max-width: 380px;
    color: var(--color-text-muted);
    font-size: var(--font-size-sm);
  }

  .arrow {
    display: flex;
    align-items: center;
    justify-content: center;
    height: var(--spacing-6);
    color: var(--color-line);
  }

  .rows {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .row-item {
    min-width: 0;
  }
  .spacer {
    list-style: none;
  }
  .row-item + .row-item .row,
  .preview-item + .row-item .row {
    border-top: 1px solid var(--color-divider);
  }
  .row {
    display: flex;
    align-items: center;
    gap: var(--spacing-3);
    width: 100%;
    min-height: var(--row-height);
    padding: 0 18px;
    text-align: left;
    font-size: var(--font-size-md);
    transition: background-color var(--duration-state) var(--ease-out);
  }
  /* Hover never paints over a selected row (the row behind carries the
     selection's colour). */
  .row:not([aria-selected='true']):hover {
    background: var(--color-bg-row-hover);
  }
  /* One list: the staged tick at the start of each row. */
  .tick {
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 15px;
    height: 15px;
    border: 1.5px solid var(--color-border-strong);
    border-radius: 4px;
    color: var(--color-text-on-accent);
    cursor: pointer;
  }
  .tick :global(svg) {
    width: 9px;
    height: 7px;
  }
  .tick.staged,
  .tick.partly {
    background: var(--color-accent);
    border-color: var(--color-accent);
  }
  .tick .dash {
    width: 7px;
    height: 1.75px;
    border-radius: 1px;
    background: currentColor;
  }
  .part-staged {
    flex: none;
    font-size: var(--font-size-xs);
    color: var(--color-text-tertiary);
  }
  /* Selected-row styling is centralised in base.css (role/aria-selected). */

  .word {
    width: 58px;
    flex-shrink: 0;
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
  }
  .word.warning {
    color: var(--color-warning);
  }
  .word.success {
    color: var(--color-success);
  }
  .word.danger {
    color: var(--color-danger);
  }
  .word.muted {
    color: var(--color-text-muted);
  }

  /* Narrow column: the pill and the directory give way before the name. */
  .name {
    flex: 1 1 auto;
    min-width: 6em;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .dir {
    margin-left: 0.5em;
    color: var(--color-text-faint);
  }

  .pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    flex: 0 1 auto;
    min-width: 0;
    padding: 1px var(--spacing-2);
    border: 1px solid var(--color-accent-border);
    border-radius: 9px;
    background: var(--color-accent-faint);
    color: var(--color-accent-text);
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
    white-space: nowrap;
  }

  .pill svg {
    flex-shrink: 0;
  }
  .pill-text {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .stat {
    display: inline-flex;
    gap: 4px;
    flex-shrink: 0;
    font-size: var(--font-size-sm);
  }
  .stat.wide {
    justify-content: flex-end;
    width: 72px;
  }
  .add {
    color: var(--color-success);
  }

  /* Committed rows (SPEC §3.6): message · short SHA · time · +/−. */
  .summary {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .sha {
    flex-shrink: 0;
    font-size: var(--font-size-sm);
    color: var(--color-text-muted);
  }
  .when {
    flex-shrink: 0;
    width: 48px;
    font-variant-numeric: tabular-nums;
  }
  .exact-times .when {
    width: 104px;
  }
  .when {
    text-align: right;
    font-size: var(--font-size-sm);
    color: var(--color-text-muted);
    white-space: nowrap;
  }
  .del {
    color: var(--color-danger);
  }

  .empty {
    margin: 0;
    padding: var(--spacing-3) 18px;
    font-size: var(--font-size-sm);
    color: var(--color-text-faint);
  }

  .facts {
    margin: 0;
  }
  .fact {
    display: flex;
    justify-content: space-between;
    gap: var(--spacing-3);
    padding: 9px 18px;
    font-size: var(--font-size-sm);
  }
  .faint {
    flex-shrink: 0;
    color: var(--color-text-faint);
  }
  .behind {
    color: var(--color-warning-text);
  }
  .compare-link {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    margin-left: var(--spacing-2);
    color: var(--color-accent-text);
    font-size: inherit;
  }
  .compare-link:hover {
    text-decoration: underline;
  }
  /* A commit message wraps rather than being cut off: the label keeps to
     one line and the message fills the rest of the row. */
  .fact dt {
    flex-shrink: 0;
    white-space: nowrap;
  }
  .fact.long dd {
    align-items: baseline;
    white-space: normal;
  }
  .wrap {
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .fact + .fact {
    border-top: 1px solid var(--color-divider);
  }
  .fact dt {
    color: var(--color-text-muted);
  }
  .fact dd {
    display: inline-flex;
    align-items: center;
    gap: var(--spacing-2);
    margin: 0;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .mono {
    font-family: var(--font-family-mono);
  }
  .drop-zone {
    display: contents;
  }
  /* The list (or its empty note) lights up as somewhere to drop. */
  .drop-zone.drop-over > :global(*) {
    border-radius: var(--radius-sm);
    outline: 2px dashed var(--color-accent);
    outline-offset: -2px;
    background: var(--color-accent-faint);
  }
</style>
