<!--
  BranchesView — the Branches screen (SPEC §5): filter + chips over two cards,
  "Local branches" (current first) and "Only on <forge>" (remote branches with
  no local copy). Each row: name + badges, last commit, who, vs <forge>,
  vs main, extras. The selected branch's details panel (⌘I) says in one
  sentence where it stands, lists the facts, and offers the actions that make
  sense for it.
-->
<script lang="ts">
  import { undoAction, UNDO_MS } from '$lib/util/undoNotice';
  import { radioGroups } from '$lib/actions/radioGroups';
  import { personName } from '$lib/util/people';
  import { fuzzyFilter } from '$lib/util/fuzzy';
  import { panelSlide } from '$lib/util/motion';
  import type { RepoStore } from '$lib/stores/repo.svelte';
  import type { BranchStats } from '$lib/types';
  import { usePanels } from '$lib/stores/panels.svelte';
  import { useAccounts } from '$lib/stores/accounts.svelte';
  import { useKeybindings } from '$lib/stores/keybindings.svelte';
  import { useToast } from '$lib/stores/toast.svelte';
  import ActionButton from '$lib/components/ui/ActionButton.svelte';
  import ConfirmDialog from '$lib/components/ui/ConfirmDialog.svelte';
  import DeleteBranchesDialog from './DeleteBranchesDialog.svelte';
  import Kbd from '$lib/components/ui/Kbd.svelte';
  import WorktreesSection from './WorktreesSection.svelte';
  import AddWorktreeDialog from './AddWorktreeDialog.svelte';
  import { useOpenRepo } from '$lib/stores/openRepoContext';
  import SubmodulesSection from './SubmodulesSection.svelte';
  import RebaseDialog from './RebaseDialog.svelte';
  import ContextMenu from '$lib/components/ui/ContextMenu.svelte';
  import TrackBranchDialog from '$lib/components/TrackBranchDialog.svelte';
  import TagsSection from '$lib/components/TagsSection.svelte';
  import CommitPeek from '$lib/components/changes/CommitPeek.svelte';
  import type { TagInfo } from '$lib/commands/git';
  import CtxItem from '$lib/components/ui/CtxItem.svelte';
  import CtxSep from '$lib/components/ui/CtxSep.svelte';
  import { handleListKeydown, mayGrabFocus } from '$lib/util/listNav';
  import { newPullRequestUrl, plural, remoteLabel, thisComputer } from '$lib/util/wording';
  import { copyText, openExternal } from '$lib/util/os';
  import { displayChord } from '$lib/keybindings/keymap';
  import CopyIcon from '$lib/components/icons/CopyIcon.svelte';
  import PinIcon from '$lib/components/icons/PinIcon.svelte';
  import { relTime, timeTip } from '$lib/util/time';
  import { onMount, tick, untrack } from 'svelte';

  let { repo }: { repo: RepoStore } = $props();

  const panels = usePanels();
  const accounts = useAccounts();
  const kb = useKeybindings();
  const toast = useToast();
  const openRepo = useOpenRepo();

  onMount(() => {
    accounts.load();
    void repo.loadPinnedBranches();
    if (repo.branchStats === null) void repo.loadBranchStats();
  });

  const STALE_DAYS = 30;
  const now = () => Math.floor(Date.now() / 1000);

  const forge = $derived(remoteLabel(repo.remotes, repo.status?.upstream));
  const currentName = $derived(repo.status?.branch ?? null);
  const stats = $derived(repo.branchStats ?? []);

  /** How a branch is shown: remote-only ones without their `origin/`. */
  const display = (b: BranchStats) =>
    b.remoteOnly ? b.name.slice(b.name.indexOf('/') + 1) : b.name;

  function copyName(b: BranchStats) {
    void copyText(display(b), `Copied ${display(b)}`);
  }

  // ── Pins (shared with the branch picker) ───────────────────────────────────
  const pinInfo = (b: BranchStats) => ({
    name: b.name,
    shorthand: display(b),
    isHead: b.isHead,
    isRemote: b.remoteOnly,
    upstream: b.upstream,
    targetOid: null,
  });
  const isPinned = (b: BranchStats) => !b.remoteOnly && repo.isPinned(pinInfo(b));
  async function togglePin(b: BranchStats) {
    if (b.remoteOnly) return;
    const was = isPinned(b);
    await repo.togglePin(pinInfo(b));
    selectedName = b.name;
    await tick();
    rowEl(selectedIndex)?.focus();
    toast.addToast(was ? `Unpinned ${b.name}.` : `Pinned ${b.name} to the top.`, 'info', 2000);
  }

  const isBase = (b: BranchStats) => !b.remoteOnly && b.base === b.name;
  const isMerged = (b: BranchStats) =>
    !isBase(b) && (b.mergeState === 'merged' || b.mergeState === 'squashed');
  /** Just created, nothing committed on it yet. */
  const isNew = (b: BranchStats) => b.mergeState === 'new';
  /** The Extras column (uncommitted changes, stashes) only when some branch
   *  has something to show in it. */
  const anyExtras = $derived(stats.some((b) => (b.isHead && dirtyCount) || b.stashes));
  // A new branch's last commit is the one it started from, however old.
  const isStale = (b: BranchStats) =>
    !isNew(b) && !!b.lastCommitTime && now() - b.lastCommitTime > STALE_DAYS * 86_400;
  const localOnly = (b: BranchStats) => !b.remoteOnly && !b.upstream && !b.upstreamGone;

  /** My names: git config plus linked accounts (authors are known by name). */
  const myNames = $derived(
    new Set(
      [repo.identity?.name, ...accounts.accounts.flatMap((a) => [a.displayName, a.username])]
        .filter((n): n is string => !!n)
        .map((n) => n.toLowerCase()),
    ),
  );
  const isMine = (b: BranchStats) =>
    b.authors.some((a) => myNames.has(a.name.toLowerCase())) ||
    (!!b.lastCommitAuthor && myNames.has(b.lastCommitAuthor.toLowerCase()));

  // ── Filters ────────────────────────────────────────────────────────────────
  type Chip = 'all' | 'mine' | 'local' | 'merged' | 'stale';
  let chip = $state<Chip>('all');
  let query = $state('');
  const CHIPS = $derived<{ id: Chip; label: string }[]>([
    { id: 'all', label: 'All' },
    { id: 'mine', label: 'Mine' },
    { id: 'local', label: `Not on ${forge}` },
    { id: 'merged', label: 'Merged · safe to delete' },
    { id: 'stale', label: `Stale > ${STALE_DAYS} days` },
  ]);
  const searching = $derived(query.trim() !== '');
  const passes = (b: BranchStats) => {
    switch (chip) {
      case 'mine':
        return isMine(b);
      case 'local':
        return localOnly(b);
      case 'merged':
        return isMerged(b) && !b.isHead;
      case 'stale':
        return isStale(b);
      default:
        return true;
    }
  };

  // The filter is fuzzy: best matches first while searching; otherwise pinned
  // branches first (main and master until unpinned), then the current one.
  const local = $derived(
    searching
      ? fuzzyFilter(
          stats.filter((b) => !b.remoteOnly && passes(b)),
          query,
          display,
        )
      : stats
          .filter((b) => !b.remoteOnly && passes(b))
          .sort(
            (a, b) =>
              Number(isPinned(b)) - Number(isPinned(a)) || Number(b.isHead) - Number(a.isHead),
          ),
  );
  const remoteOnlyAll = $derived(
    fuzzyFilter(
      stats.filter((b) => b.remoteOnly && passes(b)),
      query,
      display,
    ),
  );
  /** Big organisations have thousands of remote branches: show the first
   *  few until asked for the rest (or a filter narrows them). */
  const REMOTE_CAP = 50;
  let showAllRemote = $state(false);
  const remoteOnly = $derived(showAllRemote ? remoteOnlyAll : remoteOnlyAll.slice(0, REMOTE_CAP));
  const remoteHidden = $derived(remoteOnlyAll.length - remoteOnly.length);
  /** Both groups in order, for one keyboard list. */
  const ordered = $derived([...local, ...remoteOnly]);

  // ── Selection ──────────────────────────────────────────────────────────────
  let selectedName = $state<string | null>(null);
  const selected = $derived(ordered.find((b) => b.name === selectedName) ?? null);
  const selectedIndex = $derived(ordered.findIndex((b) => b.name === selectedName));

  // ── A tag's commit in the details panel ────────────────────────────────────
  /** The tag clicked last, until a branch is picked again. */
  let selectedTag = $state<string | null>(null);
  const shownTag = $derived(
    selectedTag ? (repo.tags?.find((t) => t.name === selectedTag) ?? null) : null,
  );
  function showTag(t: TagInfo) {
    selectedTag = t.name;
    panels.setDetails(true);
  }
  // Picking a branch shows its details again.
  $effect(() => {
    void selectedName;
    untrack(() => (selectedTag = null));
  });

  // Keep something selected: the current branch first.
  $effect(() => {
    const list = ordered;
    if (!list.length || list.some((b) => b.name === selectedName)) return;
    untrack(() => (selectedName = list[0].name));
  });

  let rootEl = $state<HTMLDivElement>();
  let filterEl = $state<HTMLInputElement>();
  const rowEl = (i: number) => rootEl?.querySelector<HTMLElement>(`[data-branch-index="${i}"]`);

  function selectAt(i: number) {
    const b = ordered[i];
    if (!b) return;
    selectedName = b.name;
    rowEl(i)?.focus();
  }

  let grabbed = false;
  $effect(() => {
    if (grabbed || !ordered.length) return;
    grabbed = true;
    if (mayGrabFocus()) void tick().then(() => selectAt(Math.max(0, selectedIndex)));
  });

  function onListKeydown(e: KeyboardEvent) {
    const plain = !e.metaKey && !e.ctrlKey && !e.altKey;
    // / filters, as in every list (f and d jump between panels).
    if (plain && e.key === '/') {
      e.preventDefault();
      filterEl?.focus();
      return;
    }
    if (kb.is(e, 'pin-branch')) {
      if (selected && !selected.remoteOnly) {
        e.preventDefault();
        void togglePin(selected);
      }
      return;
    }
    if (kb.is(e, 'rename-item') && selected && !selected.remoteOnly) {
      e.preventDefault();
      startRename();
      return;
    }
    if (
      (e.metaKey || e.ctrlKey) &&
      e.key === 'Backspace' &&
      selected &&
      (canDelete(selected) || canDeleteRemote(selected))
    ) {
      e.preventDefault();
      askDelete([selected]);
      return;
    }
    handleListKeydown(e, {
      count: ordered.length,
      index: selectedIndex,
      select: selectAt,
      activate: (i) => {
        const b = ordered[i];
        const at = b && elsewhere(b);
        if (at) {
          if (openRepo) void openRepo(at);
        } else if (b && !b.isHead) void switchTo(b);
      },
    });
  }

  // ── Words ──────────────────────────────────────────────────────────────────
  type Badge = {
    label: string;
    kind: 'current' | 'new' | 'merged' | 'checking' | 'stale' | 'gone';
    title?: string;
  };
  function badges(b: BranchStats): Badge[] {
    const out: Badge[] = [];
    if (b.isHead) out.push({ label: 'Current', kind: 'current' });
    if (isNew(b)) out.push({ label: 'New', kind: 'new' });
    if (isMerged(b)) out.push({ label: 'Merged', kind: 'merged' });
    else if (b.mergeChecking)
      out.push({
        label: 'Checking…',
        kind: 'checking',
        title: 'Checking whether it was squash- or rebase-merged',
      });
    if (b.upstreamGone) out.push({ label: 'Remote deleted', kind: 'gone' });
    if (isStale(b)) out.push({ label: 'Stale', kind: 'stale' });
    return out;
  }

  /** The vs-<forge> column: short words and a tone. */
  function vsRemote(b: BranchStats): { text: string; tone: string } {
    if (b.remoteOnly) return { text: `↓ Not on ${thisComputer()}`, tone: 'muted' };
    if (b.upstreamGone) return { text: `Deleted on ${forge}`, tone: 'danger' };
    if (!b.upstream) return { text: `Only on ${thisComputer()}`, tone: 'warning' };
    const parts = [];
    if (b.ahead) parts.push(`↑${b.ahead} to push`);
    if (b.behind) parts.push(`↓${b.behind} to pull`);
    if (!parts.length) return { text: '✓ Up to date', tone: 'success' };
    return { text: parts.join(' '), tone: b.ahead ? 'accent' : 'info' };
  }

  function vsMain(b: BranchStats): string {
    if (!b.base) return '—';
    if (isBase(b)) return `This is ${b.base}`;
    if (b.baseAhead === null) return '—';
    if (!b.baseAhead && !b.baseBehind) return `Same as ${b.base}`;
    return `${b.baseAhead} ahead · ${b.baseBehind} behind`;
  }

  function initials(name: string): string {
    const parts = name.trim().split(/\s+/).filter(Boolean);
    return (
      parts.length > 1 ? parts[0][0] + parts[parts.length - 1][0] : name.slice(0, 2)
    ).toUpperCase();
  }
  const COLOURS = [
    'var(--color-accent)',
    'var(--color-warning)',
    'var(--color-success)',
    'var(--color-info)',
    'var(--color-danger)',
  ];
  function colour(seed: string): string {
    let h = 0;
    for (const ch of seed) h = (h * 31 + ch.charCodeAt(0)) | 0;
    return COLOURS[Math.abs(h) % COLOURS.length];
  }

  /** Uncommitted files in the working tree (only the current branch has them). */
  const dirtyCount = $derived(repo.changedFileCount);

  /** One plain sentence for where the branch stands (SPEC §5). */
  function sentence(b: BranchStats): string {
    if (b.isHead) {
      if (leavable(b))
        return `You are working on this branch. Everything on it is already in ${b.mergedInto ?? b.base}, and ${forge} deleted it after merging, so you can switch to ${b.base} and delete it.`;
      if (b.upstreamGone)
        return `You are working on this branch. ${forge} deleted it, but it has changes ${b.base ?? 'the main branch'} doesn't.`;
      if (localOnly(b)) return `You are working on this branch. It isn't on ${forge} yet.`;
      if (b.ahead)
        return `You are working on this branch. It has ${plural(b.ahead, 'commit')} that aren't on ${forge} yet.`;
      return 'You are working on this branch.';
    }
    if (b.remoteOnly)
      return "A teammate's branch. Check it out to get a local copy you can work on.";
    if (isNew(b))
      return `A new branch, started from ${b.base}. Nothing has been committed on it yet.`;
    if (isMerged(b))
      return `Everything on this branch is already in ${b.base}. It's safe to delete.`;
    if (b.upstreamGone)
      return `${forge} deleted this branch, usually after its pull request was merged. You can probably delete it here too.`;
    if (localOnly(b)) {
      const n = b.baseAhead ?? 0;
      return n
        ? `This branch only exists on ${thisComputer()}. If you delete it or lose this computer, its ${plural(n, 'commit')} are gone.`
        : `This branch only exists on ${thisComputer()}.`;
    }
    return `A local branch that is also on ${forge}.`;
  }

  function fullDate(ts: number): string {
    return new Date(ts * 1000).toLocaleDateString(undefined, {
      weekday: 'short',
      day: 'numeric',
      month: 'short',
      year: 'numeric',
    });
  }

  // ── Actions ────────────────────────────────────────────────────────────────
  const canDelete = (b: BranchStats) => !b.isHead && !b.remoteOnly;
  /** A teammate's branch can be deleted on the remote (e.g. after its PR). */
  const canDeleteRemote = (b: BranchStats) => b.remoteOnly && repo.remotes.length > 0;

  /** Branches that are done with: merged into their base, or deleted on the
   *  remote (usually after their pull request). Not the current branch, nor
   *  one checked out in another worktree. */
  const cleanable = $derived(
    stats.filter(
      (b) =>
        !b.remoteOnly &&
        !b.isHead &&
        !isBase(b) &&
        !b.checkedOutAt &&
        (isMerged(b) || b.upstreamGone),
    ),
  );
  const cleanupReason = (b: BranchStats) =>
    isMerged(b) ? `Merged into ${b.mergedInto ?? b.base ?? 'main'}` : `Deleted on ${forge}`;

  /** The current branch, merged and deleted on the remote: done with. */
  const leavable = (b: BranchStats) =>
    b.isHead && isMerged(b) && b.upstreamGone && !!repo.status?.mergedInto;

  async function leaveMerged() {
    try {
      const { branch, base, pulled } = await repo.leaveMergedBranch();
      selectedName = base;
      const brought = pulled ? `, brought ${plural(pulled, 'new commit')} into ${base}` : '';
      toast.addToast(`Switched to ${base}${brought} and deleted ${branch}.`, 'success', 4000);
    } catch {
      // Shown by the store (repo.error).
    }
  }

  async function switchTo(b: BranchStats) {
    const hadFocus = !!rootEl?.contains(document.activeElement);
    try {
      if (b.remoteOnly) {
        const name = await repo.switchToRemoteBranch(b.name);
        selectedName = name;
        toast.addToast(`Switched to ${name}, a local copy of ${b.name}.`, 'success', 3000);
      } else {
        await repo.checkout(b.name);
        selectedName = b.name;
        toast.addToast(`Switched to ${b.name}.`, 'success', 2500);
      }
      await followSwitched(hadFocus);
    } catch {
      // Shown by the store (repo.error).
    }
  }

  /** The branch you switch to moves up to the top of the list (under the
   *  pinned ones): follow it there, scrolling it into view and keeping the
   *  keyboard on it, so it doesn't look as if it vanished. */
  async function followSwitched(focus: boolean) {
    await tick();
    const row = rowEl(selectedIndex);
    if (!row) return;
    row.scrollIntoView?.({ block: 'nearest' });
    // A teammate's branch comes back as a new row (its local copy).
    if (focus) row.focus({ preventScroll: true });
  }

  async function publish(b: BranchStats) {
    try {
      await repo.publishBranch(b.name);
      toast.addToast(`Published ${b.name} to ${forge}.`, 'success', 3000);
    } catch {
      // Shown by the store.
    }
  }

  /** Bring a branch you're not on up to date with its remote branch. */
  async function pullOther(b: BranchStats) {
    try {
      const out = await repo.pullBranch(b.name);
      if (out.kind === 'fastForwarded')
        toast.addToast(
          `Pulled ${plural(out.commits, 'new commit')} into ${b.name}.`,
          'success',
          3000,
        );
      else if (out.kind === 'upToDate')
        toast.addToast(`${b.name} already has everything on ${forge}.`, 'info', 3000);
      else if (out.kind === 'diverged')
        toast.addToast(
          `${b.name} and its copy on ${forge} both have new commits (${out.ahead} here, ${out.behind} there). Switch to it and pull to combine them.`,
          'info',
          8000,
        );
      else if (out.kind === 'checkedOut')
        toast.addToast(`${b.name} is checked out at ${out.path}. Pull it there.`, 'info', 6000);
      else toast.addToast(`${b.name} isn't on ${forge}.`, 'info', 4000);
    } catch {
      // Shown by the store.
    }
  }

  let confirmMerge = $state<string | null>(null);
  async function merge(name: string) {
    confirmMerge = null;
    try {
      const before = await repo.undoPoint();
      const outcome = await repo.mergeIntoCurrent(name);
      const text = {
        upToDate: `${currentName} already has everything from ${name}.`,
        fastForwarded: `${currentName} now includes ${name}.`,
        merged: `Merged ${name} into ${currentName}.`,
        rebased: `${currentName} now includes ${name}.`,
        conflicts: 'The merge stopped on conflicts — resolve them to finish.',
      }[outcome];
      const undoable = before && (outcome === 'fastForwarded' || outcome === 'merged');
      toast.addToast(
        text,
        outcome === 'conflicts' ? 'error' : 'success',
        undoable ? UNDO_MS : 3500,
        undoable
          ? undoAction(toast, () => repo.undoTo(before), `${currentName} is back as it was.`)
          : undefined,
      );
    } catch {
      // Shown by the store.
    }
  }

  // ── Rebase ─────────────────────────────────────────────────────────────────
  /** The rebase dialog's target: a ref, and the name it's shown by. */
  let rebaseRef = $state<string | null>(null);
  let rebaseName = $state<string | null>(null);
  $effect(() => {
    if (rebaseRef === null) untrack(() => (rebaseName = null));
  });
  /** You can rebase the branch you're on onto any other branch. */
  const canRebaseOnto = (b: BranchStats) => !b.isHead && !!currentName && !repo.status?.detached;
  const baseStat = $derived(stats.find((b) => !b.remoteOnly && isBase(b)) ?? null);

  /** What a branch is compared with: the branch you're on, or — for the
   *  current branch itself — main (its remote copy when it has one), or for
   *  main its own remote copy, to see what isn't pushed. */
  function compareBase(b: BranchStats): string | null {
    if (!b.isHead) return currentName ?? 'HEAD';
    if (b.base && !isBase(b)) return repo.remoteOverview?.baseRef ?? b.base;
    return repo.compare.currentComparison?.base ?? null;
  }
  function compare(b: BranchStats) {
    const base = compareBase(b);
    if (base) void repo.compare.openComparison(base, b.name);
  }
  function askRebase(b: BranchStats) {
    if (!canRebaseOnto(b)) return;
    rebaseName = b.name;
    rebaseRef = b.remoteOnly ? `refs/remotes/${b.name}` : `refs/heads/${b.name}`;
  }
  /** ⌘⌥R: onto the selected branch, else (or from the title bar) the base. */
  function rebaseRequest(onBase: boolean) {
    const target = !onBase && selected && canRebaseOnto(selected) ? selected : baseStat;
    if (target && canRebaseOnto(target)) askRebase(target);
    else if (!currentName || repo.status?.detached)
      toast.addToast('Switch to a branch first: only a branch can be rebased.', 'info', 3500);
    else
      toast.addToast(
        `Select the branch to rebase ${currentName} onto, then press ${displayChord(kb.chordFor('rebase-onto') ?? '')}.`,
        'info',
        4000,
      );
  }

  // ── Drag a branch onto another: merge or rebase ───────────────────────────
  // Both act on the current branch, so one of the two must be it; the other
  // is what gets merged in or rebased onto. The drop asks which.
  const BRANCH_TYPE = 'application/x-commitment-branch';
  let dragBranch = $state<string | null>(null);
  let dropTarget = $state<string | null>(null);
  let dropMenu = $state<{ x: number; y: number; other: string } | null>(null);

  /** The branch a drag of `from` onto `to` would merge in or rebase onto
   *  (null: neither is the current branch, or it's the same one). */
  function dropOther(from: string | null, to: string): BranchStats | null {
    if (!from || from === to || !currentName) return null;
    const otherName = from === currentName ? to : to === currentName ? from : null;
    return otherName ? (ordered.find((b) => b.name === otherName) ?? null) : null;
  }
  function dropChoices(other: BranchStats) {
    return { merge: !isMerged(other) && !other.isHead, rebase: canRebaseOnto(other) };
  }
  function onBranchDragStart(e: DragEvent, b: BranchStats) {
    if (!e.dataTransfer) return;
    e.dataTransfer.setData(BRANCH_TYPE, b.name);
    e.dataTransfer.setData('text/plain', b.name);
    e.dataTransfer.effectAllowed = 'link';
    dragBranch = b.name;
  }
  function onBranchDragOver(e: DragEvent, b: BranchStats) {
    if (!e.dataTransfer?.types.includes(BRANCH_TYPE)) return;
    const other = dropOther(dragBranch, b.name);
    if (!other) return;
    const c = dropChoices(other);
    if (!c.merge && !c.rebase) return;
    e.preventDefault();
    e.dataTransfer.dropEffect = 'link';
    dropTarget = b.name;
  }
  function onBranchDrop(e: DragEvent, b: BranchStats) {
    const from = e.dataTransfer?.getData(BRANCH_TYPE) || dragBranch;
    dropTarget = null;
    dragBranch = null;
    const other = dropOther(from, b.name);
    if (!other || repo.busy) return;
    e.preventDefault();
    selectedName = b.name;
    dropMenu = { x: e.clientX, y: e.clientY, other: other.name };
  }
  const dropOtherStat = $derived(
    dropMenu ? (ordered.find((b) => b.name === dropMenu?.other) ?? null) : null,
  );

  // ── Right-click menu on a row ──────────────────────────────────────────────
  let rowMenu = $state<{ x: number; y: number; name: string } | null>(null);
  const menuBranch = $derived(
    rowMenu ? (ordered.find((b) => b.name === rowMenu?.name) ?? null) : null,
  );
  function openRowMenu(e: MouseEvent, b: BranchStats) {
    e.preventDefault();
    selectedName = b.name;
    rowMenu = { x: e.clientX, y: e.clientY, name: b.name };
  }
  /** The menu key or ⇧F10 on a row: the menu, at the row. */
  function openRowMenuFromKeyboard(e: KeyboardEvent, b: BranchStats) {
    if (e.key !== 'ContextMenu' && !(e.key === 'F10' && e.shiftKey)) return;
    e.preventDefault();
    e.stopPropagation();
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    selectedName = b.name;
    rowMenu = { x: r.left + 40, y: r.top + r.height - 4, name: b.name };
  }
  /** Run, then close the menu. (Run first: the menu's branch is read through
   *  the menu's state, which closing clears.) */
  function fromMenu(fn: () => unknown) {
    return () => {
      const result = fn();
      rowMenu = null;
      void result;
    };
  }

  async function push() {
    try {
      await repo.push(repo.syncRemote);
      toast.addToast(`Pushed ${currentName} to ${forge}.`, 'success', 2500);
    } catch {
      // Shown by the store.
    }
  }

  // Requests from the keymap / palette (⌘⇧M merge, ⌘↑ push or publish,
  // ⌘⇧O open pull request), for the selected branch.
  /** Clean up… asked for before the branches have loaded. */
  let pendingCleanup = $state(false);
  /** A rebase asked for before the branches have loaded (true: onto the base). */
  let pendingRebase = $state<boolean | null>(null);
  $effect(() => {
    if (pendingRebase === null || repo.branchStats === null) return;
    const onBase = pendingRebase;
    pendingRebase = null;
    untrack(() => rebaseRequest(onBase));
  });
  $effect(() => {
    if (!pendingCleanup || repo.branchStats === null) return;
    pendingCleanup = false;
    untrack(() => {
      if (cleanable.length) askDelete(cleanable, true);
      else toast.addToast('Nothing to clean up: no merged or deleted branches.', 'info', 3000);
    });
  });
  $effect(() =>
    repo.requests.on('branches', (kind) => {
      const b = selected;
      if (kind === 'merge') {
        if (b && !b.isHead && currentName && !isMerged(b)) confirmMerge = b.name;
      } else if (kind === 'rebase' || kind === 'rebase-base') {
        if (repo.branchStats === null) pendingRebase = kind === 'rebase-base';
        else rebaseRequest(kind === 'rebase-base');
      } else if (kind === 'clean-up') {
        pendingCleanup = true;
      } else if (kind === 'compare') {
        const target = b ?? ordered.find((x) => x.isHead);
        if (target) compare(target);
      } else if (kind === 'copy-name') {
        const target = b ?? ordered.find((x) => x.isHead);
        if (target) copyName(target);
      } else if (kind === 'push') {
        if (b && !b.isHead && localOnly(b) && repo.remotes.length) void publish(b);
        else void push();
      } else {
        const target = b?.upstream && b.base && !isBase(b) ? b : ordered.find((x) => x.isHead);
        if (target) openPullRequest(target);
      }
    }),
  );

  function openPullRequest(b: BranchStats) {
    const remote =
      repo.remotes.find((r) => r.name === b.upstream?.split('/')[0]) ??
      repo.remotes.find((r) => r.name === 'origin') ??
      repo.remotes[0];
    if (repo.hasForge && remote && repo.prs.openNewPr(b.name, b.base, remote.name)) return;
    const url = remote && newPullRequestUrl(remote.url, b.name, b.base ?? 'main');
    if (url) void openExternal(url);
    else toast.addToast(`Couldn't work out where to open a pull request for this remote.`, 'info');
  }

  let renaming = $state(false);
  /** The branch whose upstream is being chosen (Track…). */
  let tracking = $state<{ name: string; upstream: string | null } | null>(null);
  let renameValue = $state('');
  let renameEl = $state<HTMLInputElement>();
  async function startRename() {
    if (!selected || selected.remoteOnly) return;
    renameValue = selected.name;
    renaming = true;
    await tick();
    renameEl?.select();
  }
  async function finishRename() {
    const from = selected?.name;
    const to = renameValue.trim();
    renaming = false;
    if (!from || !to || to === from) return;
    try {
      await repo.renameBranch(from, to);
      selectedName = to;
    } catch {
      // Shown by the store.
    }
  }

  /** The Add worktree dialog, maybe for a given branch. */
  let addingWorktree = $state<{ branch?: string } | null>(null);
  function worktreeAdded(info: { branch: string | null; path: string }) {
    toast.addToast(
      `Added a worktree for ${info.branch ?? 'the branch'} at ${info.path}.`,
      'success',
      6000,
      openRepo ? { label: 'Open it', onClick: () => void openRepo(info.path) } : undefined,
    );
  }
  /** Where a branch is checked out in another worktree (not this window). */
  const elsewhere = (b: BranchStats) =>
    !b.isHead && !b.remoteOnly && b.checkedOutAt ? b.checkedOutAt : null;
  let addingSubmodule = $state(false);

  /** The delete dialog: one branch, or the Clean up… list. */
  let deleting = $state<{ branches: BranchStats[]; cleanup: boolean } | null>(null);
  function askDelete(branches: BranchStats[], cleanup = false) {
    if (branches.length) deleting = { branches, cleanup };
  }

  async function doDelete(targets: { local?: string; remote?: string }[]) {
    deleting = null;
    try {
      const failed = await repo.deleteBranches(targets);
      const done = targets.length - failed.length;
      if (failed.length) {
        toast.addToast(
          failed.map((f) => `Couldn't delete ${f.name}: ${f.error}`).join('\n'),
          'error',
          8000,
        );
      }
      if (!done) return;
      const t = targets[0];
      const what =
        targets.length > 1
          ? plural(done, 'branch', 'branches')
          : t.local
            ? t.local
            : (t.remote ?? '').slice((t.remote ?? '').indexOf('/') + 1);
      const where = targets.every((x) => x.remote && !x.local)
        ? ` on ${forge}`
        : targets.some((x) => x.remote)
          ? ` here and on ${forge}`
          : '';
      // Undo makes the local branches again (not their remote copies).
      const tips = { ...repo.deletedTips };
      const n = Object.keys(tips).length;
      toast.addToast(
        `Deleted ${what}${where}.`,
        'success',
        n ? UNDO_MS : 3000,
        n
          ? undoAction(
              toast,
              () => repo.restoreBranches(tips),
              n > 1
                ? `${plural(n, 'branch', 'branches')} are back.`
                : `${Object.keys(tips)[0]} is back${where ? ` here (not on ${forge})` : ''}.`,
            )
          : undefined,
      );
    } catch {
      // Shown by the store.
    }
  }
</script>

<div class="branches" bind:this={rootEl}>
  <div class="main-col" data-focus-region="sidebar">
    <div class="toolbar">
      <label class="filter">
        <span class="sr-only">Filter branches</span>
        <input
          bind:this={filterEl}
          bind:value={query}
          placeholder="Filter branches"
          data-region-filter
          autocomplete="off"
          spellcheck="false"
          onkeydown={(e) => {
            if (e.key === 'Escape') {
              e.preventDefault();
              query = '';
              selectAt(Math.max(0, selectedIndex));
            } else if (e.key === 'ArrowDown' || e.key === 'Enter') {
              e.preventDefault();
              selectAt(0);
            }
          }}
        />
        <Kbd single chord="/" />
      </label>
      <div class="chips" role="radiogroup" aria-label="Show" data-scope-chips use:radioGroups>
        {#each CHIPS as c (c.id)}
          <button
            class="chip"
            class:on={chip === c.id}
            role="radio"
            aria-checked={chip === c.id}
            onclick={() => (chip = c.id)}>{c.label}</button
          >
        {/each}
      </div>
      <span class="grow"></span>
      {#if cleanable.length}
        <ActionButton
          size="md"
          chord={kb.chordFor('clean-up-branches')}
          title="Delete branches that are merged or were deleted on {forge} — you pick which"
          onclick={() => askDelete(cleanable, true)}>Clean up {cleanable.length}…</ActionButton
        >
      {/if}
      <ActionButton
        size="md"
        chord={kb.chordFor('switch-branch')}
        title="Create a branch (type a new name in the branch picker)"
        onclick={() => (repo.branchPickerOpen = true)}>New branch</ActionButton
      >
    </div>

    <div class="col-head" aria-hidden="true">
      <span class="grow">Branch · last commit</span>
      <span class="c-by">By</span>
      <span class="c-remote">vs {forge}</span>
      <span class="c-main">vs {repo.remoteOverview?.base ?? 'main'}</span>
      {#if anyExtras}<span class="c-extras">Extras</span>{/if}
    </div>

    <div
      class="groups"
      role="listbox"
      aria-label="Branches"
      tabindex="-1"
      onkeydown={onListKeydown}
    >
      {#if repo.branchStats === null}
        <p class="empty">Loading branches…</p>
      {:else}
        {@render group('Local branches', `on ${thisComputer()}`, local, 0)}
        {#if remoteOnly.length}
          {@render group(
            `Only on ${forge}`,
            "your teammates' branches you haven't checked out",
            remoteOnly,
            local.length,
            remoteHidden,
          )}
        {/if}
        {#if !ordered.length}
          <p class="empty">No branches match.</p>
        {/if}
        <!-- Mounted always (it loads the tags); shown once there are some. -->
        <section class="card extras-card" hidden={!repo.tags?.length}>
          <TagsSection {repo} selected={shownTag?.name ?? null} onselect={showTag} />
        </section>
        <section class="card extras-card">
          <div class="card-head extras-head">
            <span class="card-title">Worktrees & submodules</span>
            <span class="grow"></span>
            <ActionButton
              title="Check a branch out in its own folder, to work on two at once"
              onclick={() => (addingWorktree = {})}>Add worktree…</ActionButton
            >
            <ActionButton onclick={() => (addingSubmodule = true)}>Add submodule…</ActionButton>
          </div>
          <WorktreesSection {repo} />
          <SubmodulesSection {repo} bind:adding={addingSubmodule} />
          {#if !repo.worktrees.length && !repo.submodules.length && !addingSubmodule}
            <p class="empty">None in this repository.</p>
          {/if}
        </section>
      {/if}
    </div>
  </div>

  {#if panels.details && shownTag}
    {@const t = shownTag}
    <aside
      class="detail tag-detail"
      transition:panelSlide
      aria-label="Tag details"
      data-focus-region="detail"
    >
      <CommitPeek
        {repo}
        oid={t.target}
        kicker="Tag {t.name}"
        note={t.message}
        standalone
        onClose={() => (selectedTag = null)}
      />
    </aside>
  {:else if panels.details && selected}
    {@const b = selected}
    {@const remote = vsRemote(b)}
    <aside
      class="detail"
      transition:panelSlide
      aria-label="Branch details"
      data-focus-region="detail"
    >
      <div class="detail-head">
        {#if renaming}
          <input
            bind:this={renameEl}
            bind:value={renameValue}
            class="rename mono"
            aria-label="New branch name"
            onkeydown={(e) => {
              if (e.key === 'Enter') void finishRename();
              if (e.key === 'Escape') {
                e.stopPropagation();
                renaming = false;
              }
            }}
            onblur={() => void finishRename()}
          />
        {:else}
          <div class="detail-name-row">
            <div class="detail-name mono">{display(b)}</div>
            <button
              class="copy-name"
              type="button"
              aria-label="Copy branch name"
              title="Copy branch name{kb.chordFor('copy-branch-name')
                ? ` (${displayChord(kb.chordFor('copy-branch-name'))})`
                : ''}"
              onclick={() => copyName(b)}
            >
              <CopyIcon width={13} height={13} />
            </button>
          </div>
        {/if}
        <p class="sentence">{sentence(b)}</p>
      </div>

      <dl class="facts">
        <div class="kv">
          <dt>Last commit</dt>
          <dd>
            {b.lastCommitTime ? relTime(b.lastCommitTime) : '—'}{b.lastCommitAuthor
              ? ` · ${b.lastCommitAuthor}`
              : ''}
          </dd>
        </div>
        <div class="kv">
          <dt>Commits by</dt>
          <dd title={b.authors.map((a) => a.name).join(', ')}>
            {b.authors.map((a) => personName(a.name)).join(', ') || '—'}
          </dd>
        </div>
        <div class="kv">
          <dt>Created</dt>
          <dd title="About when it was made on {thisComputer()} (from the branch's history here)">
            {b.createdTime ? fullDate(b.createdTime) : '—'}{b.base && !isBase(b) && b.createdTime
              ? `, from ${b.base}`
              : ''}
          </dd>
        </div>
        <div class="kv">
          <dt>On {forge}</dt>
          <dd class="mono">{b.upstream ?? 'Not published'}</dd>
        </div>
        <div class="kv">
          <dt>vs {forge}</dt>
          <dd class="tone-{remote.tone}">{b.remoteOnly ? 'Not checked out here' : remote.text}</dd>
        </div>
        <div class="kv">
          <dt>vs {b.base ?? 'main'}</dt>
          <dd>{vsMain(b)}</dd>
        </div>
        {#if !b.remoteOnly}
          <div class="kv">
            <dt>Uncommitted changes</dt>
            <dd>
              {b.isHead
                ? dirtyCount
                  ? `${plural(dirtyCount, 'file')} (they belong to your folder, not a branch)`
                  : 'None'
                : '— only the checked-out branch has these'}
            </dd>
          </div>
          <div class="kv">
            <dt>Stashes</dt>
            <dd>{b.stashes ? plural(b.stashes, 'stash', 'stashes') : 'None'}</dd>
          </div>
        {/if}
      </dl>

      <div class="actions">
        <div class="label">Actions</div>
        {#if elsewhere(b) && openRepo}
          {@const at = elsewhere(b) ?? ''}
          {@render action('Open its worktree', `It's checked out at ${at}`, 'Enter', true, () =>
            openRepo(at),
          )}
        {:else if !b.isHead}
          {@render action(
            'Switch to this branch',
            b.remoteOnly
              ? 'Creates a local copy and checks it out'
              : dirtyCount
                ? `Your ${plural(dirtyCount, 'uncommitted file')} come with you, or stash them first`
                : '',
            'Enter',
            true,
            () => switchTo(b),
          )}
        {/if}
        {#if !b.isHead && !elsewhere(b)}
          {@render action(
            'Check out in a new worktree…',
            'Its own folder, so you can work on it alongside this one',
            null,
            false,
            () => (addingWorktree = { branch: b.name }),
          )}
        {/if}
        {#if localOnly(b) && repo.remotes.length}
          {@render action(
            `Publish to ${forge}`,
            "Push it so it's backed up and shareable",
            kb.chordFor('push'),
            false,
            () => publish(b),
          )}
        {/if}
        {#if !b.isHead && !b.remoteOnly && b.upstream && !b.upstreamGone}
          {@render action(
            `Pull from ${forge}`,
            b.behind
              ? `Brings in its ${plural(b.behind, 'new commit')}, without switching to it`
              : `Gets any new commits, without switching to it`,
            null,
            false,
            () => pullOther(b),
          )}
        {/if}
        {#if compareBase(b)}
          {@const base = compareBase(b) ?? ''}
          {@render action(
            `Compare with ${base === 'HEAD' ? 'this commit' : base}…`,
            'Every file that differs, and the commits each has',
            kb.chordFor('compare-branches'),
            false,
            () => compare(b),
          )}
        {/if}
        {#if !b.isHead && currentName && !isMerged(b)}
          {@render action(
            `Merge into ${currentName}…`,
            b.baseAhead ? `Brings its ${plural(b.baseAhead, 'commit')} into ${currentName}` : '',
            kb.chordFor('merge-branch'),
            false,
            () => (confirmMerge = b.name),
          )}
        {/if}
        {#if canRebaseOnto(b)}
          {@render action(
            `Rebase ${currentName} onto this…`,
            `Moves ${currentName}'s own commits on top of ${display(b)}`,
            kb.chordFor('rebase-onto'),
            false,
            () => askRebase(b),
          )}
        {/if}
        {#if b.isHead && baseStat && canRebaseOnto(baseStat)}
          {@render action(
            `Rebase onto ${baseStat.name}…`,
            `Brings in what's new on ${baseStat.name}, with your commits on top`,
            kb.chordFor('rebase-onto'),
            false,
            () => baseStat && askRebase(baseStat),
          )}
        {/if}
        {#if leavable(b)}
          {@render action(
            `Switch to ${b.base} and delete branch`,
            `Its changes are already in ${b.mergedInto ?? b.base}`,
            null,
            true,
            leaveMerged,
          )}
        {/if}
        {#if b.isHead && !b.behind && (b.ahead || localOnly(b)) && repo.remotes.length}
          {@render action(
            b.ahead ? `Push ${plural(b.ahead, 'commit')}` : `Publish to ${forge}`,
            `Send them to ${forge}`,
            kb.chordFor('push'),
            true,
            push,
          )}
        {/if}
        {#if b.isHead && b.upstream && b.base && !isBase(b)}
          {@render action(
            'Open pull request',
            `Ask to merge into ${b.base} on ${forge}`,
            kb.chordFor('open-pull-request'),
            false,
            () => openPullRequest(b),
          )}
        {/if}
        {@render action(
          'Copy branch name',
          display(b),
          kb.chordFor('copy-branch-name'),
          false,
          () => copyName(b),
        )}
        {#if !b.remoteOnly}
          {@render action(
            isPinned(b) ? 'Unpin' : 'Pin to the top',
            isPinned(b) ? '' : 'Here and in the branch picker',
            kb.chordFor('pin-branch') ?? '',
            false,
            () => togglePin(b),
          )}
          {@render action('Rename…', '', kb.chordFor('rename-item') ?? '', false, startRename)}
        {/if}
        {#if canDelete(b)}
          {@render action(
            'Delete branch…',
            b.stashes
              ? `Its ${plural(b.stashes, 'stash', 'stashes')} are kept`
              : "You'll be asked to confirm",
            'Mod+Backspace',
            false,
            () => askDelete([b]),
          )}
        {/if}
        {#if canDeleteRemote(b)}
          {@render action(
            `Delete on ${forge}…`,
            'For everyone — e.g. once its pull request is merged',
            'Mod+Backspace',
            false,
            () => askDelete([b]),
          )}
        {/if}
      </div>
    </aside>
  {/if}
</div>

{#if confirmMerge}
  {@const name = confirmMerge}
  <ConfirmDialog
    title="Merge {name} into {currentName}?"
    message="Brings {name}'s commits into {currentName} — a fast-forward when possible, otherwise a merge commit. If both changed the same lines you'll resolve the conflicts before it finishes."
    confirmText="Merge"
    onconfirm={() => merge(name)}
    oncancel={() => (confirmMerge = null)}
  />
{/if}

{#if dropMenu && dropOtherStat && currentName}
  {@const other = dropOtherStat}
  {@const c = dropChoices(other)}
  <ContextMenu x={dropMenu.x} y={dropMenu.y} open minWidth={230} onclose={() => (dropMenu = null)}>
    {#if c.merge}
      <CtxItem
        disabled={repo.busy}
        onclick={() => {
          confirmMerge = other.name;
          dropMenu = null;
        }}>Merge {display(other)} into {currentName}…</CtxItem
      >
    {/if}
    {#if c.rebase}
      <CtxItem
        disabled={repo.busy}
        onclick={() => {
          askRebase(other);
          dropMenu = null;
        }}>Rebase {currentName} onto {display(other)}…</CtxItem
      >
    {/if}
  </ContextMenu>
{/if}

<RebaseDialog {repo} bind:base={rebaseRef} onto={rebaseName} />
<TrackBranchDialog {repo} bind:branch={tracking} />

{#if rowMenu && menuBranch}
  {@const b = menuBranch}
  <ContextMenu x={rowMenu.x} y={rowMenu.y} open minWidth={230} onclose={() => (rowMenu = null)}>
    {#if elsewhere(b) && openRepo}
      {@const at = elsewhere(b) ?? ''}
      <CtxItem shortcut="Enter" onclick={fromMenu(() => openRepo(at))}>Open its worktree</CtxItem>
    {:else if !b.isHead}
      <CtxItem disabled={repo.busy} shortcut="Enter" onclick={fromMenu(() => switchTo(b))}
        >Switch to this branch</CtxItem
      >
    {/if}
    {#if !b.isHead && !elsewhere(b)}
      <CtxItem disabled={repo.busy} onclick={fromMenu(() => (addingWorktree = { branch: b.name }))}
        >Check out in a new worktree…</CtxItem
      >
    {/if}
    {#if compareBase(b)}
      <CtxItem shortcut={kb.chordFor('compare-branches')} onclick={fromMenu(() => compare(b))}
        >Compare with {compareBase(b) === 'HEAD' ? 'this commit' : compareBase(b)}…</CtxItem
      >
    {/if}
    {#if !b.remoteOnly}
      <CtxItem
        shortcut={kb.chordFor('show-reflog')}
        onclick={fromMenu(() => (repo.reflogOpen = b.name))}
        >Reflog: everywhere it has been…</CtxItem
      >
    {/if}
    {#if canRebaseOnto(b) || (!b.isHead && currentName && !isMerged(b)) || (b.isHead && baseStat && canRebaseOnto(baseStat))}
      <CtxSep />
    {/if}
    {#if canRebaseOnto(b)}
      <CtxItem
        disabled={repo.busy}
        shortcut={kb.chordFor('rebase-onto')}
        onclick={fromMenu(() => askRebase(b))}>Rebase {currentName} onto {display(b)}…</CtxItem
      >
    {/if}
    {#if b.isHead && baseStat && canRebaseOnto(baseStat)}
      <CtxItem
        disabled={repo.busy}
        shortcut={kb.chordFor('rebase-onto')}
        onclick={fromMenu(() => baseStat && askRebase(baseStat))}
        >Rebase onto {baseStat.name}…</CtxItem
      >
    {/if}
    {#if !b.isHead && currentName && !isMerged(b)}
      <CtxItem
        disabled={repo.busy}
        shortcut={kb.chordFor('merge-branch')}
        onclick={fromMenu(() => (confirmMerge = b.name))}
        >Merge {display(b)} into {currentName}…</CtxItem
      >
    {/if}
    {#if (localOnly(b) && repo.remotes.length) || (!b.isHead && !b.remoteOnly && b.upstream && !b.upstreamGone) || (b.isHead && b.upstream && b.base && !isBase(b))}
      <CtxSep />
    {/if}
    {#if localOnly(b) && repo.remotes.length}
      <CtxItem
        disabled={repo.busy}
        shortcut={kb.chordFor('push')}
        onclick={fromMenu(() => publish(b))}>Publish to {forge}</CtxItem
      >
    {/if}
    {#if !b.isHead && !b.remoteOnly && b.upstream && !b.upstreamGone}
      <CtxItem disabled={repo.busy} onclick={fromMenu(() => pullOther(b))}
        >Pull from {forge}{b.behind ? ` (${b.behind})` : ''}</CtxItem
      >
    {/if}
    {#if b.isHead && b.upstream && b.base && !isBase(b)}
      <CtxItem
        shortcut={kb.chordFor('open-pull-request')}
        onclick={fromMenu(() => openPullRequest(b))}>Open pull request…</CtxItem
      >
    {/if}
    <CtxSep />
    <CtxItem shortcut={kb.chordFor('copy-branch-name')} onclick={fromMenu(() => copyName(b))}
      >Copy branch name</CtxItem
    >
    {#if !b.remoteOnly}
      <CtxItem shortcut={kb.chordFor('pin-branch')} onclick={fromMenu(() => togglePin(b))}
        >{isPinned(b) ? 'Unpin' : 'Pin to the top'}</CtxItem
      >
    {/if}
    {#if !b.remoteOnly && repo.remotes.length}
      <CtxItem
        disabled={repo.busy}
        onclick={fromMenu(() => (tracking = { name: b.name, upstream: b.upstream ?? null }))}
        >{b.upstream ? 'Change tracked branch…' : 'Track a remote branch…'}</CtxItem
      >
    {/if}
    {#if !b.remoteOnly}
      <CtxItem
        disabled={repo.busy}
        shortcut="F2"
        onclick={fromMenu(() => {
          panels.setDetails(true);
          return startRename();
        })}>Rename…</CtxItem
      >
    {/if}
    {#if canDelete(b) || canDeleteRemote(b)}
      <CtxSep />
      <CtxItem
        danger
        disabled={repo.busy}
        shortcut="Mod+Backspace"
        onclick={fromMenu(() => askDelete([b]))}
        >{canDelete(b) ? 'Delete branch…' : `Delete on ${forge}…`}</CtxItem
      >
    {/if}
  </ContextMenu>
{/if}

{#if addingWorktree}
  <AddWorktreeDialog
    {repo}
    branch={addingWorktree.branch}
    onadded={worktreeAdded}
    onclose={() => (addingWorktree = null)}
  />
{/if}

{#if deleting}
  <DeleteBranchesDialog
    branches={deleting.branches}
    {forge}
    title={deleting.cleanup
      ? `Clean up ${plural(deleting.branches.length, 'branch', 'branches')}?`
      : undefined}
    reason={deleting.cleanup ? cleanupReason : undefined}
    ondelete={doDelete}
    oncancel={() => (deleting = null)}
  />
{/if}

{#snippet group(
  title: string,
  note: string,
  rows: BranchStats[],
  offset: number,
  hidden: number = 0,
)}
  <section class="card">
    <div class="card-head">
      <span class="card-title">{title}</span>
      <span class="card-note">· {note}</span>
    </div>
    {#each rows as b, i (b.name)}
      {@const remote = vsRemote(b)}
      <button
        class="row"
        class:current={b.isHead}
        class:remote-only={b.remoteOnly}
        role="option"
        aria-selected={selectedName === b.name}
        data-nav-index={offset + i}
        data-branch-index={offset + i}
        tabindex={selectedName === b.name || (selectedIndex < 0 && offset + i === 0) ? 0 : -1}
        class:drop-target={dropTarget === b.name}
        draggable={!repo.busy && !b.remoteOnly}
        ondragstart={(e) => onBranchDragStart(e, b)}
        ondragend={() => ((dragBranch = null), (dropTarget = null))}
        ondragover={(e) => onBranchDragOver(e, b)}
        ondragleave={() => dropTarget === b.name && (dropTarget = null)}
        ondrop={(e) => onBranchDrop(e, b)}
        onclick={() => (selectedName = b.name)}
        ondblclick={() => !b.isHead && switchTo(b)}
        oncontextmenu={(e) => openRowMenu(e, b)}
        onkeydown={(e) => openRowMenuFromKeyboard(e, b)}
      >
        <span class="name-col">
          <span class="name-line">
            {#if isPinned(b)}<span class="pin" title="Pinned to the top"
                ><PinIcon filled width={10} height={10} /></span
              >{/if}
            <span class="name mono">{display(b)}</span>
            {#each badges(b) as badge (badge.kind)}
              <span class="badge {badge.kind}" title={badge.title}>{badge.label}</span>
            {/each}
          </span>
          <span class="last">
            {b.lastCommitTime ? relTime(b.lastCommitTime) : ''}{b.lastCommitSummary
              ? ` · ${b.lastCommitSummary}`
              : ''}
            {#if b.createdTime}<span class="dim" title={timeTip(b.createdTime)}>
                · created {relTime(b.createdTime)}</span
              >{/if}
          </span>
        </span>
        <span class="c-by people">
          {#each b.authors.slice(0, 3) as a (a.name)}
            <span class="avatar" style:background={colour(a.name)} title={a.name}
              >{initials(a.name)}</span
            >
          {/each}
        </span>
        <span class="c-remote tone-{remote.tone}">{remote.text}</span>
        <span class="c-main">{vsMain(b)}</span>
        {#if anyExtras}
          <span class="c-extras">
            {#if b.isHead && dirtyCount}
              <span class="extra dirty" title="Uncommitted changes">✎{dirtyCount}</span>
            {/if}
            {#if b.stashes}
              <span class="extra" title="Stashes made on this branch">≡{b.stashes}</span>
            {/if}
          </span>
        {/if}
      </button>
    {/each}
    {#if hidden > 0}
      <button class="show-more" onclick={() => (showAllRemote = true)}>
        Show {plural(hidden, 'more branch', 'more branches')}
      </button>
    {/if}
  </section>
{/snippet}

{#snippet action(
  label: string,
  hint: string,
  chord: string | null,
  primary: boolean,
  run: () => unknown,
)}
  <button class="act" class:primary disabled={repo.busy} onclick={() => run()}>
    <span class="act-text">
      <span>{label}</span>
      {#if hint}<span class="act-hint">{hint}</span>{/if}
    </span>
    {#if chord}<Kbd single {chord} />{/if}
  </button>
{/snippet}

<style>
  .branches {
    display: flex;
    flex: 1;
    min-width: 0;
    height: 100%;
    min-height: 0;
  }
  .main-col {
    container-type: inline-size;
    display: flex;
    flex-direction: column;
    flex: 1;
    min-width: 0;
    gap: var(--spacing-3);
    padding: 20px var(--spacing-6) 0;
  }

  .toolbar {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    flex-wrap: wrap;
  }
  .filter {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    width: 240px;
    height: 32px;
    padding: 0 10px;
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-lg);
    background: var(--color-bg-tertiary);
  }
  .filter:focus-within {
    border-color: var(--color-accent-border);
  }
  .filter input {
    flex: 1;
    min-width: 0;
    border: 0;
    outline: none;
    background: transparent;
    color: var(--color-text-primary);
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
    white-space: nowrap;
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
    min-width: 0;
  }

  .col-head {
    white-space: nowrap;
    overflow: hidden;
    display: flex;
    gap: var(--spacing-3);
    padding: 0 14px;
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--color-text-faint);
  }
  .c-by {
    width: 64px;
    flex-shrink: 0;
  }
  .c-remote {
    width: 120px;
    flex-shrink: 0;
  }
  .c-main {
    width: 108px;
    flex-shrink: 0;
  }
  .c-extras {
    width: 58px;
    flex-shrink: 0;
    display: flex;
    justify-content: flex-end;
    gap: 4px;
  }
  .col-head .c-extras {
    display: block;
    text-align: right;
  }

  .groups {
    flex: 1;
    min-height: 0;
    overflow: auto;
    display: flex;
    flex-direction: column;
    gap: 14px;
    padding-bottom: 20px;
    outline: none;
  }
  .card {
    border: 1px solid var(--color-border-card);
    border-radius: var(--radius-xl);
    background: var(--color-bg-card);
    overflow: hidden;
    flex-shrink: 0;
  }
  .card-head {
    padding: 9px 14px;
    background: var(--color-bg-secondary);
    border-bottom: 1px solid var(--color-border);
  }
  .extras-head {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
  }
  .card-title {
    font-weight: var(--font-weight-semibold);
  }
  .card-note {
    color: var(--color-text-faint);
  }
  .show-more {
    display: block;
    width: 100%;
    padding: 9px 14px;
    border-top: 1px solid var(--color-divider);
    color: var(--color-accent-text);
    font-size: var(--font-size-sm);
    text-align: left;
  }
  .show-more:hover {
    background: var(--color-bg-row-hover);
  }
  /* A row at the card's rounded corner rounds with it, so the selection tint
     and its accent bar (an inset shadow, which follows the radius) curve
     with the corner instead of being cropped by it. */
  .card > .row:last-child {
    border-bottom-left-radius: calc(var(--radius-xl) - 1px);
    border-bottom-right-radius: calc(var(--radius-xl) - 1px);
  }
  .row {
    display: flex;
    align-items: center;
    gap: var(--spacing-3);
    width: 100%;
    padding: 9px 14px;
    text-align: left;
    font-size: var(--font-size-sm);
    transition: background-color var(--duration-state) var(--ease-out);
  }
  .row + .row {
    border-top: 1px solid var(--color-divider);
  }
  .row:hover {
    background: var(--color-bg-row-hover);
  }
  /* Selected-row styling is centralised in base.css (role/aria-selected). */
  .name-col {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-width: 140px;
    gap: 2px;
  }
  .name-line {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    flex-wrap: wrap;
  }
  /* Branch names are always shown in full (they wrap). */
  .name {
    font-size: var(--font-size-md);
    color: var(--color-text-primary);
    white-space: normal;
    overflow-wrap: anywhere;
  }
  .pin {
    display: inline-flex;
    flex-shrink: 0;
    color: var(--color-text-muted);
  }
  .row.current .name {
    font-weight: var(--font-weight-semibold);
  }
  .row.remote-only .name {
    color: var(--color-text-tertiary);
  }
  .badge {
    flex-shrink: 0;
    padding: 1px 7px;
    border-radius: 9px;
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
  }
  .badge.current {
    background: var(--color-accent);
    color: var(--color-text-on-accent);
  }
  .badge.new {
    background: var(--color-accent-subtle);
    color: var(--color-accent-text);
  }
  .badge.merged {
    background: var(--color-success-subtle);
    color: var(--color-success-text);
  }
  .badge.checking {
    color: var(--color-text-tertiary);
    font-weight: var(--font-weight-normal);
  }
  .badge.stale {
    background: var(--color-bg-active);
    color: var(--color-text-tertiary);
  }
  .badge.gone {
    background: var(--color-diff-removed-bg);
    color: var(--color-diff-removed-text);
  }
  .last {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--color-text-muted);
  }
  .dim {
    color: var(--color-text-disabled);
  }
  .people {
    display: flex;
  }
  .avatar {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 22px;
    height: 22px;
    border: 2px solid var(--color-bg-card);
    border-radius: 50%;
    color: var(--color-text-on-accent);
    font-size: 9px;
    font-weight: 700;
  }
  .avatar + .avatar {
    margin-left: -6px;
  }
  .tone-success {
    color: var(--color-success-text);
  }
  .tone-warning {
    color: var(--color-warning-text);
  }
  .tone-danger {
    color: var(--color-danger-text);
  }
  .tone-accent {
    color: var(--color-accent-text);
  }
  .tone-info {
    color: var(--color-info);
  }
  .tone-muted {
    color: var(--color-text-tertiary);
  }
  .c-main {
    color: var(--color-text-tertiary);
  }
  .extra {
    padding: 1px 6px;
    border-radius: 8px;
    background: var(--color-bg-active);
    color: var(--color-text-secondary);
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
  }
  .extra.dirty {
    background: var(--color-warning-subtle);
    color: var(--color-warning-text);
  }
  .empty {
    margin: 0;
    padding: var(--spacing-4);
    color: var(--color-text-faint);
  }

  /* A narrow list (details panel open, small window) keeps the branch name
     readable by dropping the lesser columns, least useful first. */
  @container (max-width: 760px) {
    .c-by,
    .c-extras {
      display: none !important;
    }
  }
  @container (max-width: 600px) {
    .c-main {
      display: none !important;
    }
  }

  /* ── Details ── */
  .detail {
    display: flex;
    flex-direction: column;
    flex-shrink: 0;
    width: 380px;
    max-width: 45%;
    overflow: auto;
    background: var(--color-bg-secondary);
    border-left: 1px solid var(--color-border);
  }
  .tag-detail {
    overflow: hidden;
  }
  .detail-head {
    display: flex;
    flex-direction: column;
    gap: var(--spacing-2);
    padding: 20px 20px 14px;
    border-bottom: 1px solid var(--color-border);
  }
  .detail-name-row {
    display: flex;
    align-items: flex-start;
    gap: var(--spacing-2);
  }
  .copy-name {
    flex-shrink: 0;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 24px;
    height: 24px;
    margin-top: 1px;
    border-radius: var(--radius-sm);
    color: var(--color-text-muted);
    transition: background var(--transition-fast);
  }
  .copy-name:hover {
    background: var(--color-bg-hover);
    color: var(--color-text-primary);
  }
  .detail-name {
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-semibold);
    overflow-wrap: anywhere;
  }
  .rename {
    height: var(--control-height);
    padding: 0 var(--spacing-2);
    border: 1px solid var(--color-accent-border);
    border-radius: var(--radius-md);
    background: var(--color-bg-input);
    color: var(--color-text-primary);
  }
  .sentence {
    margin: 0;
    font-size: var(--font-size-sm);
    color: var(--color-text-tertiary);
  }
  .facts {
    margin: 0;
    padding: 6px 20px 0;
  }
  .kv {
    display: flex;
    justify-content: space-between;
    gap: var(--spacing-3);
    padding: 8px 0;
    border-bottom: 1px solid var(--color-divider);
    font-size: var(--font-size-sm);
  }
  .kv:last-child {
    border-bottom: 0;
  }
  .kv dt {
    flex-shrink: 0;
    color: var(--color-text-muted);
  }
  .kv dd {
    margin: 0;
    min-width: 0;
    text-align: right;
    overflow-wrap: anywhere;
  }
  .actions {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin-top: auto;
    padding: 14px 20px 18px;
    border-top: 1px solid var(--color-border);
  }
  .label {
    margin-bottom: 4px;
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--color-text-faint);
  }
  .act {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--spacing-2);
    width: 100%;
    min-height: 38px;
    padding: 4px 10px;
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-md);
    background: var(--color-bg-control);
    color: var(--color-text-primary);
    text-align: left;
    font-size: var(--font-size-md);
    font-weight: var(--font-weight-medium);
    transition:
      background-color var(--duration-state) var(--ease-out),
      transform var(--duration-state) var(--ease-out);
  }
  .act:hover:not(:disabled) {
    background: var(--color-bg-hover);
  }
  .act:active:not(:disabled) {
    transform: scale(0.97);
  }
  .act:disabled {
    opacity: 0.5;
  }
  .act.primary {
    border-color: var(--color-accent);
    background: var(--color-accent);
    color: var(--color-text-on-accent);
  }
  .act.primary:hover:not(:disabled) {
    background: var(--color-accent-hover);
  }
  .act.primary :global(kbd) {
    background: var(--color-accent-press);
    border-color: var(--color-accent-press);
    color: var(--color-text-on-accent);
  }
  .act-text {
    display: flex;
    flex-direction: column;
    line-height: 1.25;
  }
  .act-hint {
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-normal);
    opacity: 0.75;
  }
  .mono {
    font-family: var(--font-family-mono);
  }
  .sr-only {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip: rect(0 0 0 0);
    white-space: nowrap;
  }
  .row.drop-target {
    outline: 2px dashed var(--color-accent);
    outline-offset: -2px;
    background: var(--color-accent-faint);
  }
</style>
