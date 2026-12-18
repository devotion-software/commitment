<!--
  HistoryView — the History screen (SPEC §4): filter chips over a card of
  commits (graph · ref pills in plain words · message · author · when), with
  "Uncommitted changes" first when the tree is dirty; the selected commit's
  details panel on the right (⌘I): a status pill, the message, each changed
  file as a collapsible row with its diff, and a 2×2 grid of actions.
-->
<script lang="ts">
  import ObjectActionsMenu from '$lib/components/ui/ObjectActionsMenu.svelte';
  import { actionList, type ObjectAction } from '$lib/util/objectActions';
  import { undoLastCommitWithNotice } from '$lib/util/undoNotice';
  import { radioGroups } from '$lib/actions/radioGroups';
  import BranchPicker from './BranchPicker.svelte';
  import { panelSlide, reveal } from '$lib/util/motion';
  import type { RepoStore } from '$lib/stores/repo.svelte';
  import type { FileDiff, GraphCommit, RefLabel } from '$lib/types';
  import CommitGraph from './CommitGraph.svelte';
  import DiffViewer from './DiffViewer.svelte';
  import RebaseDialog from './RebaseDialog.svelte';
  import Modal from './Modal.svelte';
  import { usePreferences } from '$lib/stores/preferences.svelte';
  import { useAccounts } from '$lib/stores/accounts.svelte';
  import { useKeybindings } from '$lib/stores/keybindings.svelte';
  import { useOpenWith } from '$lib/stores/openWith.svelte';
  import { useToast } from '$lib/stores/toast.svelte';
  import Spinner from '$lib/components/ui/Spinner.svelte';
  import NewBranchHereDialog from '$lib/components/NewBranchHereDialog.svelte';
  import ResetDialog from '$lib/components/ResetDialog.svelte';
  import NewTagDialog from '$lib/components/NewTagDialog.svelte';
  import HistorySearch from '$lib/components/HistorySearch.svelte';
  import Kbd from '$lib/components/ui/Kbd.svelte';
  import ActionButton from '$lib/components/ui/ActionButton.svelte';
  import KeyIcon from '$lib/components/icons/KeyIcon.svelte';
  import { copyText } from '$lib/util/os';
  import { handleListKeydown, focusListItem, mayGrabFocus } from '$lib/util/listNav';
  import { fileParts, forgeFromUrl, plural, remoteLabel, statusWord } from '$lib/util/wording';
  import { fullTime, historyTime, timeTip } from '$lib/util/time';
  import { personName } from '$lib/util/people';
  import { tooltip } from '$lib/actions/tooltip';
  import { onMount, tick, untrack } from 'svelte';
  import PanelResizer from '$lib/components/ui/PanelResizer.svelte';
  import { usePanels } from '$lib/stores/panels.svelte';

  let { repo }: { repo: RepoStore } = $props();

  const ROW_HEIGHT = 34;
  /** Lane width in the graph (CommitGraph's default). */
  const GRAPH_COL_WIDTH = 14;

  const panels = usePanels();
  const prefs = usePreferences();
  const accounts = useAccounts();
  const kb = useKeybindings();
  const openWith = useOpenWith();
  $effect(() => {
    if (!openWith.loaded) void openWith.load();
  });
  const toast = useToast();

  let rebaseBase = $state<string | null>(null);
  let listEl = $state<HTMLUListElement>();
  let grabFocus = $state(false);
  onMount(() => {
    grabFocus = true;
    accounts.load();
  });

  // ── Filters (SPEC §4) ──────────────────────────────────────────────────────
  type Filter = 'branch' | 'all' | 'mine';
  const FILTERS: { id: Filter; label: string }[] = [
    { id: 'branch', label: 'This branch + main' },
    { id: 'all', label: 'All branches' },
    { id: 'mine', label: 'Only mine' },
  ];

  /** My emails: git config plus every linked account. */
  const myEmails = $derived(
    new Set(
      [repo.identity?.email, ...accounts.accounts.map((a) => a.email)]
        .filter((e): e is string => !!e)
        .map((e) => e.toLowerCase()),
    ),
  );

  const commits = $derived.by<GraphCommit[]>(() => {
    let list = repo.history.graph?.commits ?? [];
    if (repo.history.historyFilter === 'mine')
      list = list.filter((c) => myEmails.has(c.authorEmail.toLowerCase()));
    const fh = repo.history.fileHistory;
    if (fh) list = list.filter((c) => fh.oids.has(c.oid));
    return list;
  });
  /** Lanes only make sense over the whole graph, not a filtered list. */
  const showGraph = $derived(
    prefs.current.showCommitGraph &&
      repo.history.historyFilter !== 'mine' &&
      !repo.history.fileHistory &&
      !!repo.history.graph,
  );
  const graphWidth = $derived(
    showGraph && repo.history.graph ? (repo.history.graph.columns + 1) * GRAPH_COL_WIDTH : 0,
  );
  /** The list's width, and so the room in a row right of the graph, which
   *  decides which columns fit (one measurement for the whole list, rather
   *  than a size container on every row). */
  let cardWidth = $state(0);
  const rowRoom = $derived(cardWidth ? cardWidth - graphWidth - 40 : Infinity);

  // ── Uncommitted changes row ────────────────────────────────────────────────
  const dirtyCount = $derived(repo.changedFileCount);
  const headColumn = $derived(
    repo.history.graph?.commits.find((c) => c.refs.some((r) => r.kind === 'head'))?.column ?? 0,
  );

  // ── Ref pills in plain words ───────────────────────────────────────────────
  const base = $derived(repo.remoteOverview?.base ?? null);
  function forgeOf(remoteName: string): string {
    const r = repo.remotes.find((x) => x.name === remoteName);
    return (r && forgeFromUrl(r.url)) ?? remoteName;
  }
  type Pill = { label: string; kind: 'head' | 'local' | 'main' | 'remote' | 'tag'; title: string };
  function pills(refs: RefLabel[]): Pill[] {
    const locals = new Set(refs.filter((r) => r.kind === 'localBranch').map((r) => r.name));
    const out: Pill[] = [];
    for (const r of refs) {
      if (r.kind === 'head') out.push({ label: 'You are here', kind: 'head', title: 'HEAD' });
      else if (r.kind === 'localBranch')
        out.push({ label: r.name, kind: r.name === base ? 'main' : 'local', title: r.name });
      else if (r.kind === 'remoteBranch') {
        const slash = r.name.indexOf('/');
        const remote = slash < 0 ? r.name : r.name.slice(0, slash);
        const branch = slash < 0 ? r.name : r.name.slice(slash + 1);
        if (branch === 'HEAD') continue;
        const where = `on ${forgeOf(remote)}`;
        out.push({
          label: locals.has(branch) ? where : `${branch} ${where}`,
          kind: 'remote',
          title: r.name,
        });
      } else out.push({ label: r.name, kind: 'tag', title: `Tag ${r.name}` });
    }
    // "You are here" first.
    return out.sort((a, b) => Number(b.kind === 'head') - Number(a.kind === 'head'));
  }

  // ── Selection ──────────────────────────────────────────────────────────────
  const detail = $derived(repo.history.commitDetail);
  const commitIndex = $derived(commits.findIndex((c) => c.oid === repo.history.selectedCommit));
  /** The file whose diff is unfolded. A commit opens with every file folded:
   *  the list reads as an overview, and a file opens on a click or ] / [. */
  let openFile = $state<string | null>(null);

  async function pick(oid: string) {
    openFile = null;
    await repo.history.selectCommit(oid);
  }

  // Opening History with nothing chosen (or a commit no longer listed, e.g.
  // after changing filter) selects the newest commit, so the details panel
  // has something to show.
  $effect(() => {
    const list = commits;
    const sel = repo.history.selectedCommit;
    if (!list.length || (sel && list.some((c) => c.oid === sel))) return;
    // Older pages are loading to find a commit picked elsewhere.
    if (repo.history.revealing) return;
    untrack(() => void pick(list[0].oid));
  });

  // Another commit (chosen here or from elsewhere: the Committed card, the
  // palette) starts with its files folded.
  let shownOid: string | null = null;
  $effect(() => {
    const oid = detail?.info.oid ?? null;
    if (oid === shownOid) return;
    shownOid = oid;
    untrack(() => (openFile = null));
  });

  // The open file's diff is fetched when it's opened (a commit can change
  // thousands of files; their lines aren't loaded up front).
  $effect(() => {
    const f = openFile;
    if (f && detail) untrack(() => void repo.history.loadCommitFileDiff(f));
  });
  const openDiff = (path: string) => {
    const d = repo.history.commitFileDiffs[path];
    return d && d !== 'error' ? d : null;
  };

  // ── Top / bottom ───────────────────────────────────────────────────────────
  let listCard = $state<HTMLElement>();
  let atTop = $state(true);
  let atBottom = $state(true);
  function onListScroll() {
    const el = listCard;
    if (!el) return;
    atTop = el.scrollTop <= 4;
    atBottom = el.scrollTop + el.clientHeight >= el.scrollHeight - 4;
    measureView();
  }

  // ── Windowing: only the rows near the visible part are in the page ─────────
  // Up to 20,000 commits load; rendering each (pills, tooltip, graph dots) is
  // what made History slow. Rows are a fixed height, so spacing above and
  // below stands in for the rest.
  /** Below this many rows everything renders (and tests see every row). */
  const WINDOW_MIN = 150;
  /** Rows rendered beyond each edge of the visible part. */
  const OVERSCAN = 40;
  let rowsEl = $state<HTMLElement>();
  /** Where the list is scrolled to, from the top of the first commit row. */
  let view = $state({ top: 0, height: 0 });
  function measureView() {
    const card = listCard;
    if (!card) return;
    const top = card.scrollTop - (rowsEl?.offsetTop ?? 0);
    if (top !== view.top || card.clientHeight !== view.height)
      view = { top, height: card.clientHeight };
  }
  const windowRange = $derived.by<[number, number]>(() => {
    const n = commits.length;
    if (n < WINDOW_MIN) return [0, n];
    // Before the card is measured, a screenful from the top.
    const height = view.height || 1200;
    const first = Math.floor(Math.max(0, view.top) / ROW_HEIGHT);
    const last = Math.ceil((Math.max(0, view.top) + height) / ROW_HEIGHT);
    return [Math.max(0, first - OVERSCAN), Math.min(n, last + OVERSCAN)];
  });
  const shown = $derived(commits.slice(windowRange[0], windowRange[1]));

  /** Focus commit row `i`, scrolling it into the window first if it isn't
   *  rendered yet. */
  function focusRow(i: number): void {
    const card = listCard;
    if (!card || i < 0) return;
    if (i < windowRange[0] || i >= windowRange[1]) {
      const offset = rowsEl?.offsetTop ?? 0;
      const rowTop = offset + i * ROW_HEIGHT;
      if (rowTop < card.scrollTop) card.scrollTop = rowTop;
      else if (rowTop + ROW_HEIGHT > card.scrollTop + card.clientHeight)
        card.scrollTop = rowTop + ROW_HEIGHT - card.clientHeight;
      measureView();
      // Not scrollable (jsdom, a collapsed card): centre the window on it.
      if (i < windowRange[0] || i >= windowRange[1])
        view = { top: i * ROW_HEIGHT - (view.height || 1200) / 2, height: view.height };
      void tick().then(() => focusListItem(listEl, i));
      return;
    }
    focusListItem(listEl, i);
  }
  // Re-measure when the rows change (filter, load more, a new graph).
  $effect(() => {
    void commits.length;
    void tick().then(onListScroll);
  });

  /** Select and show the newest or oldest loaded commit. */
  function jumpToEnd(end: 'top' | 'bottom') {
    if (!commits.length) return;
    const i = end === 'top' ? 0 : commits.length - 1;
    void pick(commits[i].oid);
    focusRow(i);
    if (end === 'top') listCard?.scrollTo?.({ top: 0 });
    else listCard?.scrollTo?.({ top: listCard.scrollHeight });
  }

  /** The previous / next change keys (on from the diff): −1, 1, or 0. */
  const fileStep = (e: KeyboardEvent) =>
    kb.is(e, 'next-hunk') ? 1 : kb.is(e, 'previous-hunk') ? -1 : 0;

  function onListKeydown(e: KeyboardEvent) {
    const plain = !e.metaKey && !e.ctrlKey && !e.altKey;
    if (kb.is(e, 'go-to-branch')) {
      e.preventDefault();
      openJump();
      return;
    }
    if (fileStep(e)) {
      e.preventDefault();
      stepFile(fileStep(e) as 1 | -1);
      return;
    }
    // ⌥↑ / ⌥↓ (and Home / End, in handleListKeydown): the newest / oldest
    // loaded commit.
    if (e.altKey && !e.metaKey && !e.ctrlKey && (e.key === 'ArrowUp' || e.key === 'ArrowDown')) {
      e.preventDefault();
      jumpToEnd(e.key === 'ArrowUp' ? 'top' : 'bottom');
      return;
    }
    // ⇧⏎ from the commit list: the open (or first) file's full diff.
    if (plain && e.shiftKey && e.key === 'Enter') {
      e.preventDefault();
      openFullDiff(targetFile());
      return;
    }
    // ↓ off the last commit loads older ones and carries on into them.
    if (
      plain &&
      !e.shiftKey &&
      e.key === 'ArrowDown' &&
      commitIndex === commits.length - 1 &&
      repo.history.hasMoreHistory
    ) {
      e.preventDefault();
      void loadMore(true);
      return;
    }
    handleListKeydown(e, {
      count: commits.length,
      index: commitIndex,
      select: (i) => {
        void pick(commits[i].oid);
        focusRow(i);
      },
      // ⏎ opens: the details panel (shown if hidden), focused.
      activate: () => {
        if (!panels.details) panels.setDetails(true);
        void tick().then(() =>
          document.querySelector<HTMLElement>('[data-focus-region="detail"] .file-row')?.focus(),
        );
      },
    });
  }

  // A commit brought in from elsewhere (the palette): scroll to it.
  let revealedSeen: number | null = null;
  $effect(() => {
    const n = repo.history.revealed;
    const first = revealedSeen === null;
    if (n === revealedSeen) return;
    revealedSeen = n;
    if (first) return;
    untrack(() => void tick().then(() => focusRow(commitIndex)));
  });

  // Grab focus for the list once it first has rows (never while typing).
  $effect(() => {
    if (grabFocus && commits.length > 0) {
      grabFocus = false;
      if (mayGrabFocus()) focusRow(commitIndex >= 0 ? commitIndex : 0);
    }
  });

  // ── Details ────────────────────────────────────────────────────────────────
  const unpushed = $derived(new Set(repo.unpushed.map((c) => c.oid)));
  const remote = $derived(remoteLabel(repo.remotes, repo.status?.upstream));
  const statusPill = $derived.by(() => {
    if (!detail || repo.remotes.length === 0) return null;
    return unpushed.has(detail.info.oid)
      ? { label: `Committed · not on ${remote} yet`, kind: 'unpushed' }
      : { label: `On ${remote}`, kind: 'pushed' };
  });

  /** Open the commit's next / previous file. With the keyboard in the
   *  details panel, it follows to that file's row: the previous file's diff
   *  closes, and focus inside it would otherwise be lost. */
  function stepFile(dir: 1 | -1) {
    const files = detail?.files ?? [];
    if (!files.length) return;
    const i = files.findIndex((f) => f.path === openFile);
    const next = files[Math.min(files.length - 1, Math.max(0, i < 0 ? 0 : i + dir))];
    const active = document.activeElement;
    const follow =
      !active || active === document.body || !!active.closest('[data-focus-region="detail"]');
    openFile = next.path;
    void tick().then(() => {
      const row = document.querySelector<HTMLElement>(`[data-file-row="${CSS.escape(next.path)}"]`);
      if (follow) row?.focus({ preventScroll: true });
      row?.scrollIntoView?.({ block: 'nearest' });
    });
  }

  /** ↑ / ↓ (Home / End) between the commit's file rows, without opening them. */
  function moveFileFocus(from: HTMLElement, key: string): boolean {
    const rows = Array.from(
      from.closest('.files')?.querySelectorAll<HTMLElement>('.file-row') ?? [],
    );
    const i = rows.indexOf(from);
    if (i < 0) return false;
    const to =
      key === 'ArrowDown'
        ? rows[i + 1]
        : key === 'ArrowUp'
          ? rows[i - 1]
          : key === 'Home'
            ? rows[0]
            : key === 'End'
              ? rows[rows.length - 1]
              : undefined;
    if (!to) return false;
    to.focus();
    to.scrollIntoView?.({ block: 'nearest' });
    return true;
  }

  /** "Open full diff": the file in a large dialog. */
  let fullDiff = $state<FileDiff | null>(null);
  /** Shift+Enter on a file whose diff is still loading: open it once loaded. */
  let pendingFull = $state<string | null>(null);

  /** The file a key acts on: the focused file row, else the open file, else
   *  the commit's first file. */
  function targetFile(): string | null {
    const row = (document.activeElement as HTMLElement | null)?.closest<HTMLElement>(
      '[data-file-row]',
    );
    return row?.dataset.fileRow ?? openFile ?? detail?.files[0]?.path ?? null;
  }

  /** Shift+Enter: the file's full diff in the large dialog, loading it first
   *  (and opening it in the list) if need be. */
  function openFullDiff(path: string | null) {
    if (!path) return;
    const d = openDiff(path);
    if (d) {
      fullDiff = d;
      return;
    }
    openFile = path;
    pendingFull = path;
  }
  $effect(() => {
    const p = pendingFull;
    if (!p) return;
    const d = repo.history.commitFileDiffs[p];
    if (d === 'error') pendingFull = null;
    else if (d) {
      pendingFull = null;
      fullDiff = d;
    }
  });

  function onDetailKeydown(e: KeyboardEvent) {
    const plain = !e.metaKey && !e.ctrlKey && !e.altKey;
    // ⇧⏎ works anywhere in the panel, the inline diff included.
    if (plain && e.key === 'Enter' && e.shiftKey) {
      e.preventDefault();
      e.stopPropagation();
      openFullDiff(targetFile());
      return;
    }
    // Other keys inside the diff itself are the diff's own — except [ / ]
    // past its first / last hunk, which go on to the previous / next file.
    if ((e.target as Element).closest('.diff-viewer')) {
      if (!e.defaultPrevented && fileStep(e)) {
        e.preventDefault();
        stepFile(fileStep(e) as 1 | -1);
      }
      return;
    }
    const fileRow = (e.target as Element).closest<HTMLElement>('.file-row');
    if (
      plain &&
      !e.shiftKey &&
      fileRow &&
      ['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(e.key) &&
      moveFileFocus(fileRow, e.key)
    ) {
      e.preventDefault();
      e.stopPropagation();
      return;
    }
    if (fileStep(e)) {
      e.preventDefault();
      stepFile(fileStep(e) as 1 | -1);
    } else if (
      plain &&
      e.key === 'Enter' &&
      !e.shiftKey &&
      !(e.target as Element).closest('button')
    ) {
      e.preventDefault();
      void checkOut();
    }
  }

  // ── Actions (SPEC §4) ──────────────────────────────────────────────────────
  /** The details of the selected commit, and only that one: right after
   *  arrowing on, the panel still shows the previous commit's until the new
   *  one's arrive, and an action then mustn't act on it. */
  const chosen = $derived(
    detail && detail.info.oid === repo.history.selectedCommit ? detail : null,
  );
  /** A commit an action is for: the one open in the panel, or one
   *  right-clicked in the list. */
  type Target = { oid: string; shortOid: string; summary: string };

  async function checkOut(c: Target | undefined = chosen?.info) {
    if (!c) return;
    const short = c.shortOid;
    try {
      await repo.checkoutCommit(c.oid);
      const back = repo.detachedFrom;
      toast.addToast(
        back
          ? `Now looking at ${short}. ${back} isn't changed.`
          : `Now looking at ${short}. Your branch isn't changed; switch back from the branch picker.`,
        'success',
        8000,
        back ? { label: `Back to ${back}`, onClick: () => void repo.checkout(back) } : undefined,
      );
    } catch {
      // Shown by the store (repo.error).
    }
  }

  /** The selected commit is the branch's latest and not pushed yet: it can
   *  be undone outright rather than reverted. */
  const canUndo = $derived(!!chosen && repo.undoableCommit?.oid === chosen.info.oid);

  async function undo() {
    if (!canUndo || !chosen) return;
    await undoLastCommitWithNotice(toast, repo, chosen.info.summary);
  }

  async function revert(c: Target | undefined = chosen?.info) {
    if (!c) return;
    try {
      const made = await repo.revertCommit(c.oid);
      toast.addToast(
        made
          ? 'Reverted with a new commit that reverses it.'
          : 'Revert stopped on conflicts — resolve them to finish.',
        made ? 'success' : 'error',
        4000,
      );
    } catch {
      // Shown by the store.
    }
  }

  function copySha() {
    if (chosen) copyText(chosen.info.oid, 'Commit SHA copied');
  }

  // Copy to branch…: a small picker of local branches (current first).
  let branchPicker = $state(false);
  const localBranches = $derived(
    repo.branches.filter((b) => !b.isRemote).sort((a, b) => Number(b.isHead) - Number(a.isHead)),
  );
  async function copyTo(branch: string) {
    if (!chosen) return;
    branchPicker = false;
    try {
      const made = await repo.copyToBranch(chosen.info.oid, branch);
      const current = repo.status?.branch === branch;
      toast.addToast(
        made
          ? `Copied to ${branch}.`
          : current
            ? 'Copying stopped on conflicts — resolve them to finish.'
            : `Already on ${branch}.`,
        made ? 'success' : current ? 'error' : 'info',
        4000,
      );
    } catch {
      // Refusals (e.g. it would conflict on another branch) show from the store.
    }
  }

  // Requests from the keymap / palette.
  $effect(() =>
    repo.requests.on('history', (kind) => {
      if (!panels.details) panels.setDetails(true);
      if (kind === 'revert') void revert();
      else if (kind === 'copy-sha') copySha();
      else if (kind === 'file-history') {
        const path = targetFile();
        if (path) void repo.history.showFileHistory(path);
      } else if (kind === 'open-file') {
        const path = targetFile();
        if (path) void repo.openInExternalEditor(path);
      } else {
        branchPicker = true;
      }
    }),
  );

  // ── Load more: the next page of older commits ──────────────────────────────
  async function loadMore(moveOn = false) {
    const last = commits.length - 1;
    await repo.history.loadMoreHistory();
    await tick();
    if (moveOn && commits[last + 1]) {
      void pick(commits[last + 1].oid);
      focusRow(last + 1);
    }
  }

  // ── Go to branch: jump to a branch's latest commit ─────────────────────────
  let jumpOpen = $state(false);
  /** Local branches (current first), then remote ones with no local copy. */
  const jumpBranches = $derived.by(() => {
    const locals = repo.branches.filter((b) => !b.isRemote);
    const localNames = new Set(locals.map((b) => b.shorthand));
    const remotes = repo.branches.filter((b) => {
      if (!b.isRemote || b.shorthand.endsWith('/HEAD')) return false;
      const slash = b.shorthand.indexOf('/');
      return !localNames.has(slash < 0 ? b.shorthand : b.shorthand.slice(slash + 1));
    });
    return [...locals.sort((a, b) => Number(b.isHead) - Number(a.isHead)), ...remotes].filter(
      (b) => !!b.targetOid,
    );
  });

  function openJump() {
    jumpOpen = true;
  }

  function closeJump(refocus = true) {
    jumpOpen = false;
    if (refocus) void tick().then(() => focusRow(Math.max(0, commitIndex)));
  }

  async function goToBranch(name: string, oid: string) {
    closeJump(false);
    // Its tip may be outside what's shown (another branch, a filter): show
    // every branch first.
    if (!commits.some((c) => c.oid === oid)) {
      repo.history.clearFileHistory();
      if (repo.history.historyFilter !== 'all') await repo.history.setHistoryFilter('all');
      await tick();
    }
    const i = commits.findIndex((c) => c.oid === oid);
    if (i < 0) {
      toast.addToast(`${name}'s latest commit isn't in the loaded history.`, 'info', 3000);
      return;
    }
    await pick(oid);
    await tick();
    focusRow(i);
    listEl
      ?.querySelector<HTMLElement>(`[data-nav-index="${i}"]`)
      ?.scrollIntoView?.({ block: 'center' });
  }

  // ── Context menu (kept: rebase, copy summary) ──────────────────────────────
  let branchAt = $state<{ oid: string; summary: string } | null>(null);
  let resetAt = $state<{ oid: string; summary: string } | null>(null);
  let tagAt = $state<{ oid: string; summary: string } | null>(null);
  let commitMenu = $state<{ x: number; y: number; commit: GraphCommit } | null>(null);

  /** What can be done with a commit: its context menu, and the palette's
   *  items for the selected one. */
  function commitActions(c: GraphCommit): ObjectAction[] {
    const at = { oid: c.oid, summary: c.summary };
    return actionList([
      {
        id: 'check-out',
        label: 'Check out (look at it)',
        disabled: repo.busy || repo.inConflict,
        shortcut: 'Enter',
        run: () => checkOut(c),
      },
      repo.undoableCommit?.oid === c.oid && {
        id: 'undo',
        label: 'Undo commit',
        disabled: repo.busy,
        run: () => undoLastCommitWithNotice(toast, repo, c.summary),
      },
      {
        id: 'revert',
        label: 'Revert commit',
        disabled: repo.busy || repo.inConflict,
        shortcut: kb.chordFor('revert-commit'),
        run: () => revert(c),
      },
      {
        id: 'copy-to-branch',
        label: 'Copy to branch…',
        disabled: repo.busy,
        shortcut: kb.chordFor('copy-to-branch'),
        run: () => {
          void pick(c.oid);
          if (!panels.details) panels.setDetails(true);
          branchPicker = true;
        },
      },
      {
        id: 'copy-sha',
        label: 'Copy SHA',
        shortcut: kb.chordFor('copy-sha'),
        sep: true,
        run: () => copyText(c.oid, 'Commit SHA copied'),
      },
      {
        id: 'copy-summary',
        label: 'Copy summary',
        run: () => copyText(c.summary, 'Summary copied'),
      },
      repo.canPushToCommit(c.oid) && {
        id: 'push-to-here',
        label: 'Push up to here',
        disabled: repo.busy,
        sep: true,
        run: () => repo.pushToCommit(c.oid).catch(() => {}),
      },
      {
        id: 'new-branch',
        label: 'New branch here…',
        disabled: repo.busy,
        sep: true,
        run: () => (branchAt = at),
      },
      {
        id: 'reset',
        label: 'Reset branch to here…',
        disabled: repo.busy || repo.inConflict,
        run: () => (resetAt = at),
      },
      { id: 'new-tag', label: 'New tag…', disabled: repo.busy, run: () => (tagAt = at) },
      {
        id: 'rebase-children',
        label: 'Rebase children…',
        disabled: repo.busy,
        run: () => (rebaseBase = c.oid),
      },
    ]);
  }

  // The selected commit's actions, for the palette.
  $effect(() => {
    const c = commits.find((x) => x.oid === repo.history.selectedCommit);
    const sel = c
      ? { kind: 'Commit', name: `${c.summary} (${c.oid.slice(0, 7)})`, actions: commitActions(c) }
      : null;
    repo.selectedActions = sel;
    return () => {
      if (repo.selectedActions === sel) repo.selectedActions = null;
    };
  });

  /** History's search is in use: its results show instead of the list. */
  let searching = $state(false);
</script>

<div class="history">
  <div class="list-col" data-focus-region="commits">
    <div class="toolbar">
      <div class="chips" role="radiogroup" aria-label="Show" data-scope-chips use:radioGroups>
        {#each FILTERS as f (f.id)}
          <button
            class="chip"
            class:on={repo.history.historyFilter === f.id}
            role="radio"
            aria-checked={repo.history.historyFilter === f.id}
            onclick={() => repo.history.setHistoryFilter(f.id)}>{f.label}</button
          >
        {/each}
      </div>
      {#if repo.history.fileHistory}
        {@const fp = fileParts(repo.history.fileHistory.path)}
        <span class="file-chip" title={repo.history.fileHistory.path}>
          File history: <b>{fp.name}</b>
          <button
            class="file-chip-x"
            aria-label="Show all commits again"
            onclick={() => repo.history.clearFileHistory()}>×</button
          >
        </span>
      {/if}
      <span class="jump">
        <ActionButton
          chord={kb.chordFor('go-to-branch')}
          title="Jump to a branch's latest commit"
          onclick={() => (jumpOpen ? closeJump() : openJump())}>Go to branch</ActionButton
        >
        {#if jumpOpen}
          <BranchPicker
            label="Go to branch"
            down
            branches={jumpBranches}
            onpick={(b) => b.targetOid && goToBranch(b.shorthand, b.targetOid)}
            onclose={closeJump}
          />
        {/if}
      </span>
      {#if repo.history.graphLoading}
        <span class="loading"><Spinner size={12} /> Loading…</span>
      {/if}
      <span class="grow"></span>
      <span class="hint">
        <span><Kbd single chord="ArrowUp" /> <Kbd single chord="ArrowDown" /> move</span>
        <span><Kbd single chord="Enter" /> open</span>
        <span><Kbd single chord="Home" /> <Kbd single chord="End" /> top / bottom</span>
        <span><Kbd single chord={kb.chordFor('focus-scope-chips') ?? 'v'} /> show</span>
        <span><Kbd single chord={kb.chordFor('go-to-branch') ?? ''} /> go to branch</span>
        <span><Kbd single chord="/" /> search</span>
      </span>
      <ActionButton
        title="Everywhere this branch has been (the reflog), to go back to any step"
        onclick={() => (repo.reflogOpen = repo.status?.branch ?? 'HEAD')}>Reflog</ActionButton
      >
    </div>

    <HistorySearch {repo} bind:active={searching} />

    <div class="list-wrap" hidden={searching}>
      <section
        class="list-card"
        aria-label="History"
        bind:clientWidth={cardWidth}
        bind:this={listCard}
        onscroll={onListScroll}
      >
        {#if dirtyCount > 0 && repo.history.historyFilter !== 'mine' && !repo.history.fileHistory}
          <button
            class="wip-row"
            style:height="{ROW_HEIGHT}px"
            title="Show the Changes view"
            onclick={() => repo.setView('changes')}
          >
            {#if showGraph}
              <span class="wip-graph" style:width="{graphWidth}px" aria-hidden="true">
                <span
                  class="wip-node"
                  style:left="{headColumn * GRAPH_COL_WIDTH + GRAPH_COL_WIDTH / 2 - 5}px"
                ></span>
              </span>
            {/if}
            <span class="wip-text">Uncommitted changes · {plural(dirtyCount, 'file')}</span>
          </button>
        {/if}

        {#if !repo.history.graph && repo.history.graphError && !repo.history.graphLoading}
          <div class="placeholder graph-error" role="alert">
            <p>Couldn’t load the history: {repo.history.graphError}</p>
            <button class="load-more" onclick={() => void repo.history.loadGraph()}
              >Try again</button
            >
          </div>
        {:else if commits.length === 0 && !repo.history.graphLoading}
          <div class="placeholder">
            {repo.history.fileHistory
              ? 'No loaded commits changed this file.'
              : repo.history.historyFilter === 'mine'
                ? 'None of these commits are yours.'
                : 'No commits yet.'}
          </div>
        {:else}
          <div class="commit-rows" bind:this={rowsEl}>
            {#if showGraph && repo.history.graph}
              <div class="graph-layer">
                <CommitGraph
                  graph={repo.history.graph}
                  rowHeight={ROW_HEIGHT}
                  colWidth={GRAPH_COL_WIDTH}
                  {base}
                  rows={windowRange}
                />
              </div>
            {/if}
            <ul
              class="rows"
              class:hide-author={rowRoom < 420}
              class:hide-when={rowRoom < 300}
              class:exact-times={prefs.current.absoluteTimes}
              style:--graph-w="{graphWidth}px"
              role="listbox"
              aria-label="Commit history"
              bind:this={listEl}
              onkeydown={onListKeydown}
              style:padding-top="{windowRange[0] * ROW_HEIGHT}px"
              style:padding-bottom="{(commits.length - windowRange[1]) * ROW_HEIGHT}px"
            >
              {#each shown as commit, j (commit.oid)}
                {@const i = windowRange[0] + j}
                <li class:first={i === 0} class:last={i === commits.length - 1}>
                  <button
                    class="commit-row"
                    role="option"
                    aria-label={`Commit ${commit.shortOid}: ${commit.summary}, by ${commit.author}`}
                    aria-selected={repo.history.selectedCommit === commit.oid}
                    data-nav-index={i}
                    tabindex={(
                      commitIndex >= windowRange[0] && commitIndex < windowRange[1]
                        ? commitIndex === i
                        : i === windowRange[0]
                    )
                      ? 0
                      : -1}
                    style:height="{ROW_HEIGHT}px"
                    onclick={() => pick(commit.oid)}
                    oncontextmenu={(e) => {
                      e.preventDefault();
                      commitMenu = { x: e.clientX, y: e.clientY, commit };
                    }}
                  >
                    <span class="message">
                      {#each pills(commit.refs) as p (p.title + p.label)}
                        <span class="pill {p.kind}" title={p.title}>{p.label}</span>
                      {/each}
                      <span
                        class="summary"
                        class:mine={myEmails.has(commit.authorEmail.toLowerCase())}
                        >{commit.summary}</span
                      >
                    </span>
                    <span class="author" title="{commit.author} <{commit.authorEmail}>"
                      >{personName(commit.author)}</span
                    >
                    <span class="when" use:tooltip={timeTip(commit.timestamp)}
                      >{historyTime(commit.timestamp)}</span
                    >
                  </button>
                </li>
              {/each}
            </ul>
          </div>
          {#if repo.history.hasMoreHistory}
            <button
              class="load-more"
              disabled={repo.history.graphLoading}
              onclick={() => void loadMore()}
            >
              {repo.history.graphLoading ? 'Loading…' : 'Load older commits'}
            </button>
          {/if}
        {/if}
      </section>
      {#if commits.length && !(atTop && atBottom)}
        <div class="ends">
          <button
            class="end-btn"
            disabled={atTop}
            aria-label="Jump to the newest commit"
            title="Newest commit (Home or ⌥↑)"
            onclick={() => jumpToEnd('top')}
          >
            <svg width="12" height="12" viewBox="0 0 12 12" aria-hidden="true">
              <path
                d="M2 2h8M6 10V4.5M3 7l3-3 3 3"
                stroke="currentColor"
                stroke-width="1.5"
                fill="none"
                stroke-linecap="round"
                stroke-linejoin="round"
              />
            </svg>
          </button>
          <button
            class="end-btn"
            disabled={atBottom}
            aria-label="Jump to the oldest loaded commit"
            title="Oldest loaded commit (End or ⌥↓)"
            onclick={() => jumpToEnd('bottom')}
          >
            <svg width="12" height="12" viewBox="0 0 12 12" aria-hidden="true">
              <path
                d="M2 10h8M6 2v5.5M3 5l3 3 3-3"
                stroke="currentColor"
                stroke-width="1.5"
                fill="none"
                stroke-linecap="round"
                stroke-linejoin="round"
              />
            </svg>
          </button>
        </div>
      {/if}
    </div>
  </div>

  <!-- ⌘I: the commit's details panel. -->
  {#if panels.details}
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <aside
      class="detail-pane"
      transition:panelSlide
      class:no-anim={panels.dragging}
      style:width="{panels.widths.history}px"
      aria-label="Commit details"
      data-focus-region="detail"
      onkeydown={onDetailKeydown}
    >
      <PanelResizer panel="history" edge="left" label="Resize commit details" />
      {#if detail}
        <div class="detail-head selectable">
          {#if statusPill}
            <span class="status-pill {statusPill.kind}">{statusPill.label}</span>
          {/if}
          <h2 class="detail-title">{detail.info.summary}</h2>
          {#if detail.info.body}<pre class="detail-body">{detail.info.body}</pre>{/if}
          <div class="detail-meta">
            <span title="{detail.info.author} <{detail.info.authorEmail}>"
              >{personName(detail.info.author)}</span
            >
            <span>{fullTime(detail.info.timestamp)}</span>
            <span class="mono" title={detail.info.oid}>{detail.info.shortOid}</span>
            {#if detail.signature?.signed}
              <span class="sig" title={`Signed (${detail.signature.kind ?? 'unknown'})`}>
                <KeyIcon width={11} height={11} />
                {detail.signature.kind ?? 'signed'}
              </span>
            {/if}
          </div>
        </div>

        <div class="detail-scroll">
          <div class="files-head">
            <span class="label">{plural(detail.files.length, 'file')} changed</span>
            <span class="hint">
              <span
                ><Kbd single chord={kb.chordFor('previous-hunk') ?? ''} />
                <Kbd single chord={kb.chordFor('next-hunk') ?? ''} /> prev / next file</span
              >
              <span><Kbd single chord="ArrowUp" /> <Kbd single chord="ArrowDown" /> move</span>
            </span>
          </div>
          <div class="files">
            {#each detail.files as d (d.path)}
              {@const word = statusWord(d.status)}
              {@const parts = fileParts(d.path)}
              {@const open = openFile === d.path}
              <div class="file" class:open>
                <button
                  class="file-row"
                  data-file-row={d.path}
                  aria-expanded={open}
                  title={d.oldPath && d.oldPath !== d.path ? `${d.oldPath} → ${d.path}` : d.path}
                  onclick={() => (openFile = open ? null : d.path)}
                >
                  <svg
                    class="chev"
                    class:shut={!open}
                    width="10"
                    height="10"
                    viewBox="0 0 10 10"
                    aria-hidden="true"
                  >
                    <path d="M2 3.5l3 3 3-3" stroke="currentColor" stroke-width="1.5" fill="none" />
                  </svg>
                  <span class="word {word.tone}">{word.label}</span>
                  <span class="file-name">
                    {parts.name}{#if parts.dir}<span class="dir">{parts.dir}</span>{/if}
                  </span>
                  <span class="stat">
                    {#if d.additions}<span class="add">+{d.additions}</span>{/if}
                    {#if d.deletions}<span class="del">−{d.deletions}</span>{/if}
                  </span>
                </button>
                {#if open}
                  {@const loaded = openDiff(d.path)}
                  <div class="file-diff" transition:reveal>
                    <div class="file-diff-body">
                      {#if loaded}
                        <DiffViewer diff={loaded} repoPath={repo.path} showHeader={false} />
                      {:else}
                        <p class="file-diff-wait">
                          {repo.history.commitFileDiffs[d.path] === 'error'
                            ? "Couldn't load this file's diff."
                            : 'Loading…'}
                        </p>
                      {/if}
                    </div>
                    <div class="file-diff-foot">
                      <ActionButton
                        chord="Shift+Enter"
                        disabled={!loaded}
                        onclick={() => (fullDiff = loaded)}>Open full diff</ActionButton
                      >
                      <ActionButton
                        chord={kb.chordFor('file-history')}
                        onclick={() => repo.history.showFileHistory(d.path)}
                        >File history</ActionButton
                      >
                      {#if d.status !== 'deleted' && chosen}
                        <ActionButton
                          title="Who last changed each line, as of this commit"
                          onclick={() => chosen && repo.showBlame(d.path, chosen.info.oid)}
                          >Blame</ActionButton
                        >
                      {/if}
                      {#if d.status !== 'deleted'}
                        <ActionButton
                          chord={kb.chordFor('open-file')}
                          title={`${openWith.label(d.path)} (the copy in your folder)`}
                          onclick={() => repo.openInExternalEditor(d.path)}>Open</ActionButton
                        >
                      {/if}
                    </div>
                  </div>
                {/if}
              </div>
            {/each}
          </div>
        </div>

        <div class="actions">
          <ActionButton
            size="md"
            chord="Enter"
            disabled={repo.busy}
            title="Look at the code as it was — your branch is not changed"
            onclick={() => checkOut()}>Check out</ActionButton
          >
          {#if canUndo}
            <ActionButton
              size="md"
              chord={kb.chordFor('undo-last-commit')}
              disabled={repo.busy}
              title="It isn't pushed yet: take it back as if you hadn't committed — its changes come back, staged, and its message back in the commit box"
              onclick={undo}>Undo commit</ActionButton
            >
          {/if}
          <ActionButton
            size="md"
            chord={kb.chordFor('revert-commit')}
            disabled={repo.busy}
            title="Adds a new commit that reverses this one (safe, even once pushed)"
            onclick={() => revert()}>Revert commit</ActionButton
          >
          <div class="pop-anchor">
            <ActionButton
              size="md"
              chord={kb.chordFor('copy-to-branch')}
              disabled={repo.busy}
              title="Cherry-pick this commit onto another branch"
              onclick={() => (branchPicker = !branchPicker)}>Copy to branch…</ActionButton
            >
            {#if branchPicker}
              <BranchPicker
                label="Copy to branch"
                branches={localBranches}
                empty="No matching branch."
                onpick={(b) => copyTo(b.shorthand)}
                onclose={() => (branchPicker = false)}
              />
            {/if}
          </div>
          <ActionButton
            size="md"
            chord={kb.chordFor('copy-sha')}
            title={detail.info.oid}
            onclick={copySha}>Copy SHA</ActionButton
          >
        </div>
      {:else}
        <div class="placeholder">Select a commit to view its changes.</div>
      {/if}
    </aside>
  {/if}
</div>

{#if fullDiff}
  {@const d = fullDiff}
  <Modal label="Diff for {d.path}" onbackdropclick={() => (fullDiff = null)}>
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      class="full-diff"
      onkeydown={(e) => {
        if (e.key === 'Escape') {
          e.preventDefault();
          e.stopPropagation();
          fullDiff = null;
        }
      }}
    >
      <div class="full-diff-head">
        <span class="mono">{d.path}</span>
        <ActionButton chord="Escape" onclick={() => (fullDiff = null)}>Close</ActionButton>
      </div>
      <div class="full-diff-body">
        <DiffViewer diff={d} repoPath={repo.path} showHeader={false} />
      </div>
    </div>
  </Modal>
{/if}

{#if commitMenu}
  <ObjectActionsMenu
    x={commitMenu.x}
    y={commitMenu.y}
    actions={commitActions(commitMenu.commit)}
    onclose={() => (commitMenu = null)}
  />
{/if}

<RebaseDialog {repo} bind:base={rebaseBase} />
<NewBranchHereDialog {repo} bind:commit={branchAt} />
<ResetDialog {repo} bind:commit={resetAt} />
<NewTagDialog {repo} bind:commit={tagAt} />

<style>
  .history {
    display: flex;
    height: 100%;
    min-height: 0;
    flex: 1;
    min-width: 0;
  }

  /* ── The list ── */
  .list-col {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-width: 0;
    gap: 14px;
    padding: 20px var(--spacing-6);
  }
  .toolbar {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    flex-wrap: wrap;
  }
  .chips {
    display: flex;
    gap: var(--spacing-2);
    flex-wrap: wrap;
  }
  .chip {
    height: var(--control-height-sm);
    padding: 0 var(--spacing-3);
    border: 1px solid var(--color-border-strong);
    border-radius: 999px;
    background: var(--color-bg-control);
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
    transition:
      background-color var(--duration-state) var(--ease-out),
      border-color var(--duration-state) var(--ease-out);
  }
  .chip:hover {
    background: var(--color-bg-hover);
  }
  .chip.on {
    background: var(--color-accent-subtle);
    border-color: var(--color-accent-border);
    color: var(--color-text-primary);
  }
  .grow {
    flex: 1;
  }
  /* Keyboard hints: each key and its words stay together, and the groups
     wrap onto more lines in a narrow pane rather than running past its edge
     (under the details panel). */
  .hint {
    display: inline-flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 12px;
    min-width: 0;
    max-width: 100%;
    font-size: var(--font-size-sm);
    color: var(--color-text-muted);
  }
  .hint > span {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    white-space: nowrap;
  }
  .loading {
    display: inline-flex;
    align-items: center;
    gap: var(--spacing-1);
    font-size: var(--font-size-xs);
    color: var(--color-text-muted);
  }

  /* The list plus its floating top / bottom buttons. */
  .list-wrap {
    position: relative;
    display: flex;
    flex-direction: column;
    flex: 1;
    min-height: 0;
  }
  .list-wrap[hidden] {
    display: none;
  }
  .ends {
    position: absolute;
    right: 14px;
    bottom: 14px;
    display: flex;
    flex-direction: column;
    gap: 4px;
    z-index: 2;
  }
  .end-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 28px;
    height: 28px;
    border: 1px solid var(--color-border-strong);
    border-radius: 50%;
    background:
      linear-gradient(var(--color-bg-control), var(--color-bg-control)), var(--color-bg-opaque);
    box-shadow: var(--shadow-sm);
    color: var(--color-text-secondary);
    transition:
      color var(--duration-state) var(--ease-out),
      opacity var(--duration-state) var(--ease-out);
  }
  .end-btn:hover:not(:disabled) {
    color: var(--color-text-primary);
  }
  .end-btn:disabled {
    opacity: 0.35;
    cursor: default;
  }

  .list-card {
    flex: 1;
    min-height: 0;
    overflow: auto;
    border: 1px solid var(--color-border-card);
    border-radius: var(--radius-xl);
    background: var(--color-bg-card);
  }

  .wip-row {
    display: flex;
    align-items: center;
    gap: var(--spacing-3);
    width: 100%;
    padding: 0 var(--spacing-4);
    border-bottom: 1px solid var(--color-divider);
    background: color-mix(in srgb, var(--color-warning-subtle) 60%, transparent);
    text-align: left;
  }
  .wip-row:hover {
    background: var(--color-warning-subtle);
  }
  .wip-graph {
    position: relative;
    flex-shrink: 0;
    align-self: stretch;
  }
  .wip-node {
    position: absolute;
    top: 50%;
    width: 10px;
    height: 10px;
    margin-top: -5px;
    border: 2px solid var(--color-warning);
    border-radius: 50%;
    background: var(--color-bg-card);
  }
  .wip-text {
    color: var(--color-warning-text);
    font-weight: var(--font-weight-semibold);
  }

  .load-more {
    display: block;
    width: 100%;
    padding: 10px var(--spacing-4);
    color: var(--color-accent-text);
    font-size: var(--font-size-sm);
    text-align: center;
  }
  .load-more:hover:not(:disabled) {
    background: var(--color-bg-row-hover);
  }
  .load-more:disabled {
    color: var(--color-text-faint);
  }
  .commit-rows {
    position: relative;
  }
  .graph-layer {
    position: absolute;
    top: 0;
    left: var(--spacing-4);
    pointer-events: none;
  }
  .rows {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  /* A row at the card's rounded corner rounds with it, so the selection tint
     and its accent bar (an inset shadow, which follows the radius) curve
     with the corner instead of being cropped by it. */
  .list-card > .commit-rows:first-child .rows > li.first {
    border-top-left-radius: calc(var(--radius-xl) - 1px);
    border-top-right-radius: calc(var(--radius-xl) - 1px);
  }
  .list-card > .commit-rows:last-child .rows > li.last {
    border-bottom-left-radius: calc(var(--radius-xl) - 1px);
    border-bottom-right-radius: calc(var(--radius-xl) - 1px);
  }
  .commit-row {
    display: flex;
    align-items: center;
    gap: var(--spacing-3);
    width: 100%;
    /* Content starts just past the graph. */
    padding: 0 var(--spacing-4) 0 calc(var(--spacing-4) + var(--graph-w, 0px) + var(--spacing-1));
    border-bottom: 1px solid var(--color-divider);
    text-align: left;
    font-size: var(--font-size-md);
    transition: background-color var(--duration-state) var(--ease-out);
  }
  .commit-row:hover {
    background: var(--color-bg-row-hover);
  }
  /* Selected-row styling is centralised in base.css (role/aria-selected). */
  .message {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    flex: 1;
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
  }
  /* The message takes the room the pills leave (basis 0), so pills keep
     their full size; only when the message would drop below 8em do they
     shrink. */
  .summary {
    flex: 1 1 0;
    min-width: min(8em, 100%);
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--color-text-secondary);
  }
  .summary.mine {
    color: var(--color-text-primary);
  }
  .author {
    flex-shrink: 0;
    width: 100px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--color-text-tertiary);
  }
  .when {
    flex-shrink: 0;
    width: 76px;
    font-variant-numeric: tabular-nums;
    color: var(--color-text-muted);
    white-space: nowrap;
  }
  /* Narrow: the message always stays; the author goes first, then the time
     (see rowRoom). */
  .hide-author .author,
  /* DD/MM/YY HH:mm (Settings › Exact Dates and Times). */
  .exact-times .when {
    width: 104px;
  }
  .hide-when .when {
    display: none;
  }

  /* Ref pills in plain words. */
  /* A long branch name can't push the message out of view: in a tight row
     the pills shrink (down to a stub) before the message does. */
  .pill {
    flex-shrink: 1;
    min-width: 2.5em;
    max-width: 180px;
    overflow: hidden;
    text-overflow: ellipsis;
    padding: 1px 7px;
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
  }
  .pill.head {
    background: var(--color-accent);
    color: var(--color-text-on-accent);
  }
  .pill.local {
    background: var(--color-accent-faint);
    border-color: var(--color-accent-border);
    color: var(--color-accent-text);
  }
  .pill.main {
    background: var(--color-warning-subtle);
    border-color: var(--color-warning-border);
    color: var(--color-warning-text);
  }
  .pill.remote {
    background: var(--color-bg-control);
    border-color: var(--color-border-kbd);
    color: var(--color-text-tertiary);
  }
  .pill.tag {
    background: var(--color-bg-control);
    border: 1px dashed var(--color-line);
    color: var(--color-text-primary);
  }

  .placeholder {
    padding: var(--spacing-6);
    color: var(--color-text-muted);
  }

  .graph-error p {
    margin: 0 0 var(--spacing-3);
  }

  /* ── The details panel ── */
  .detail-pane {
    position: relative;
    display: flex;
    flex-direction: column;
    flex-shrink: 0;
    max-width: calc(100% - 360px);
    background: var(--color-bg-secondary);
    border-left: 1px solid var(--color-border);
    transition: width var(--transition-panel);
  }
  .detail-pane.no-anim {
    transition: none;
  }
  .detail-head {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 20px;
    border-bottom: 1px solid var(--color-border);
  }
  .status-pill {
    align-self: flex-start;
    padding: 2px var(--spacing-2);
    border-radius: 10px;
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
  }
  .status-pill.unpushed {
    background: var(--color-accent-faint);
    color: var(--color-accent-text);
  }
  .status-pill.pushed {
    background: var(--color-success-subtle);
    color: var(--color-success-text);
  }
  .detail-title {
    margin: 0;
    font-size: 16px;
    font-weight: var(--font-weight-semibold);
    line-height: 1.35;
  }
  .detail-body {
    margin: 0;
    max-height: 160px;
    overflow: auto;
    white-space: pre-wrap;
    font-family: var(--font-family-ui);
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .detail-meta {
    display: flex;
    flex-wrap: wrap;
    gap: 14px;
    font-size: var(--font-size-sm);
    color: var(--color-text-muted);
  }
  .sig {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    color: var(--color-success-text);
  }
  .mono {
    font-family: var(--font-family-mono);
  }

  .detail-scroll {
    flex: 1;
    min-height: 0;
    overflow: auto;
  }
  .files-head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 6px 12px;
    padding: 14px 20px 6px;
  }
  .files-head .hint {
    justify-content: flex-end;
  }
  .label {
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--color-text-faint);
  }
  .files {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 0 var(--spacing-3) var(--spacing-3);
  }
  .file {
    border: 1px solid var(--color-border);
    border-radius: var(--radius-lg);
    background: var(--color-bg-card);
    overflow: hidden;
  }
  .file.open {
    border-color: var(--color-accent-border);
  }
  .file-row {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    width: 100%;
    padding: var(--spacing-2) 10px;
    text-align: left;
    font-size: var(--font-size-md);
    color: var(--color-text-primary);
  }
  .file.open .file-row {
    background: var(--color-accent-subtle);
  }
  .file-row:hover {
    background: var(--color-bg-row-hover);
  }
  .chev {
    flex-shrink: 0;
    color: var(--color-text-muted);
    transition: transform var(--duration-state) var(--ease-out);
  }
  .chev.shut {
    transform: rotate(-90deg);
  }
  .word {
    width: 52px;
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
  .file-name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .dir {
    margin-left: 0.5em;
    color: var(--color-text-faint);
  }
  .stat {
    display: inline-flex;
    gap: 4px;
    flex-shrink: 0;
    font-size: var(--font-size-sm);
  }
  .add {
    color: var(--color-success);
  }
  .del {
    color: var(--color-danger);
  }
  .file-diff {
    border-top: 1px solid var(--color-border);
    background: var(--color-bg-tertiary);
  }
  .file-diff-wait {
    margin: 0;
    padding: var(--spacing-3);
    color: var(--color-text-faint);
    font-size: var(--font-size-sm);
  }
  /* The diff takes its full height, so the details panel is the one thing
     that scrolls (a capped, scrolling box here put a second scroll bar
     beside the panel's). Open full diff is there for very long ones. */
  .file-diff-body :global(.diff-viewer) {
    height: auto;
    /* A line too long to wrap still scrolls sideways, inside the diff. */
    overflow-x: auto;
    overflow-y: hidden;
  }
  /* A narrow details panel wraps the buttons onto another line rather than
     pushing the last one out of view. */
  .file-diff-foot {
    display: flex;
    flex-wrap: wrap;
    gap: var(--spacing-2);
    padding: var(--spacing-2) var(--spacing-3);
    border-top: 1px solid var(--color-border);
  }

  .actions {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 6px;
    padding: var(--spacing-3) 20px var(--spacing-4);
    border-top: 1px solid var(--color-border);
  }
  .actions :global(.action-btn) {
    justify-content: space-between;
    width: 100%;
  }
  .pop-anchor {
    position: relative;
    min-width: 0;
  }
  .jump {
    position: relative;
  }

  .full-diff {
    display: flex;
    flex-direction: column;
    width: min(1100px, 92vw);
    height: 84vh;
    border: 1px solid var(--color-border-kbd);
    border-radius: var(--radius-xl);
    background: var(--color-bg-overlay);
    -webkit-backdrop-filter: var(--glass-blur);
    backdrop-filter: var(--glass-blur);
    box-shadow: var(--shadow-overlay);
    overflow: hidden;
  }
  .full-diff-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--spacing-3);
    padding: 10px 14px;
    border-bottom: 1px solid var(--color-border);
    font-size: var(--font-size-sm);
  }
  .full-diff-body {
    flex: 1;
    min-height: 0;
  }

  .file-chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: var(--control-height-sm);
    padding: 0 4px 0 10px;
    border: 1px solid var(--color-accent-border);
    border-radius: 999px;
    background: var(--color-accent-subtle);
    font-size: var(--font-size-sm);
  }
  .file-chip-x {
    display: inline-grid;
    place-items: center;
    width: 18px;
    height: 18px;
    border-radius: 50%;
    color: var(--color-text-muted);
  }
  .file-chip-x:hover {
    background: var(--color-bg-hover);
    color: var(--color-text-primary);
  }
</style>
