<!--
  PullRequestsView — the Pull requests screen (SPEC §7): Open / Merged /
  Closed chips; open pull requests grouped into yours, waiting for your review
  and the rest, each row with a status pill, checks summary, comments and size.
  The selected one's details panel (⌘I) leads with a verdict and a checklist of
  what stands between it and merging, then checks (Re-run failed, previews),
  reviewers (Request review…), conversations (Reply, Go to code, Resolve), and
  Merge / Check out / Open on the forge at the foot.
-->
<script lang="ts">
  import ObjectActionsMenu from '$lib/components/ui/ObjectActionsMenu.svelte';
  import { actionList, type ObjectAction } from '$lib/util/objectActions';
  import { radioGroups } from '$lib/actions/radioGroups';
  import { personName } from '$lib/util/people';
  import { panelSlide } from '$lib/util/motion';
  import Select from '$lib/components/ui/Select.svelte';
  import type { RepoStore } from '$lib/stores/repo.svelte';
  import type {
    CiStatus,
    MergeMethod,
    PrDetails,
    PrState,
    PullRequest,
    ReviewThread,
  } from '$lib/types';
  import { usePanels } from '$lib/stores/panels.svelte';
  import PanelResizer from '$lib/components/ui/PanelResizer.svelte';
  import RebaseDialog from './RebaseDialog.svelte';
  import { useAccounts } from '$lib/stores/accounts.svelte';
  import { useToast } from '$lib/stores/toast.svelte';
  import { UNDO_MS } from '$lib/util/undoNotice';
  import { openInExternalEditor } from '$lib/commands/advanced';
  import ActionButton from '$lib/components/ui/ActionButton.svelte';
  import Kbd from '$lib/components/ui/Kbd.svelte';
  import ConfirmDialog from '$lib/components/ui/ConfirmDialog.svelte';
  import Markdown from '$lib/components/ui/Markdown.svelte';
  import { useKeybindings } from '$lib/stores/keybindings.svelte';
  import { handleListKeydown, mayGrabFocus } from '$lib/util/listNav';
  import { forgeFromUrl, newPullRequestUrl, plural } from '$lib/util/wording';
  import { checksSummary } from '$lib/util/checks';
  import { relTime, timeTip } from '$lib/util/time';
  import { copyText, openExternal } from '$lib/util/os';
  import { onMount, tick, untrack } from 'svelte';

  let {
    repo,
    onManageAccounts,
  }: {
    repo: RepoStore;
    /** Open Settings › Accounts (to link the forge account PRs need). */
    onManageAccounts?: () => void;
  } = $props();

  // Linking an account (Settings › Accounts) makes the pull requests
  // fetchable: try again when the account list changes.
  $effect(() => {
    void accounts.accounts.length;
    if (untrack(() => repo.prs.prNeedsAccount && !repo.prs.prLoading))
      void repo.prs.loadPullRequests();
  });

  /** "GitHub", "GitLab"…: the forge of the origin remote. */
  const forgeName = $derived.by(() => {
    const origin = repo.remotes.find((r) => r.name === 'origin') ?? repo.remotes[0];
    return (origin && forgeFromUrl(origin.url)) ?? 'your forge';
  });

  const panels = usePanels();
  const accounts = useAccounts();
  const toast = useToast();
  const kb = useKeybindings();

  onMount(() => {
    void accounts.load();
    if (repo.hasForge && !repo.prs.prLoaded && !repo.prs.prLoading)
      void repo.prs.loadPullRequests();
  });

  // Checks and size for each row, fetched in the background while the view is open.
  $effect(() => {
    const list = repo.prs.pullRequests;
    if (list.length) untrack(() => void repo.prs.loadPrRowInfo(list));
  });

  // While any open pull request's checks are running, look again every so
  // often, so rows and the details keep up without a Refresh.
  const WATCH_MS = 15_000;
  const anyRunning = $derived(
    repo.prs.pullRequests.some(
      (p) =>
        checksSummary(repo.prs.prRowInfo[p.number]?.ci ?? null)?.tone === 'wait' ||
        (p.number === repo.prs.selectedPr?.number &&
          !!repo.prs.prCiStatus?.checks.some((c) => c.status === 'pending')),
    ),
  );
  $effect(() => {
    if (!anyRunning) return;
    const timer = setInterval(
      () => void repo.prs.refreshRunningChecks(untrack(() => repo.prs.pullRequests)),
      WATCH_MS,
    );
    return () => clearInterval(timer);
  });

  const origin = $derived(repo.remotes.find((r) => r.name === 'origin') ?? repo.remotes[0] ?? null);
  const forge = $derived((origin && forgeFromUrl(origin.url)) ?? 'the forge');
  const mine = $derived(new Set(accounts.accounts.map((a) => a.username.toLowerCase())));
  const isMine = (who: string) => mine.has(who.toLowerCase());

  // ── Chips and groups ───────────────────────────────────────────────────────
  let chip = $state<PrState>('open');
  /** The search box: open pull requests are filtered here; merged and
   *  closed ones are searched on the forge (all of them, not just the pages
   *  loaded), a moment after typing stops. */
  let query = $state('');
  const SEARCH_DELAY_MS = 300;
  function choose(state: PrState) {
    chip = state;
    if (state !== 'open') void repo.prs.loadPrState(state, query);
  }
  $effect(() => {
    const q = query;
    const state = chip;
    if (state === 'open') return;
    if (
      untrack(() => repo.prs.prOther[state] !== null && repo.prs.prOtherQuery[state] === q.trim())
    )
      return;
    const timer = setTimeout(() => void repo.prs.loadPrState(state, q), SEARCH_DELAY_MS);
    return () => clearTimeout(timer);
  });
  /** Whether an open pull request matches the search. */
  function matches(pr: PullRequest, q: string): boolean {
    const t = q.trim().toLowerCase().replace(/^#/, '');
    if (!t) return true;
    return (
      pr.title.toLowerCase().includes(t) ||
      String(pr.number) === t ||
      pr.author.toLowerCase().includes(t) ||
      pr.sourceBranch.toLowerCase().includes(t)
    );
  }
  const prs = $derived(
    chip === 'open'
      ? repo.prs.pullRequests.filter((p) => matches(p, query))
      : (repo.prs.prOther[chip] ?? []),
  );
  const listLoaded = $derived(
    chip === 'open' ? repo.prs.prLoaded : repo.prs.prOther[chip] !== null,
  );
  /** More merged / closed ones to load. */
  const hasMore = $derived(chip !== 'open' && !!repo.prs.prOtherNext[chip]);
  const groups = $derived.by(() => {
    if (chip !== 'open')
      return [{ id: chip, label: chip === 'merged' ? 'Merged' : 'Closed', items: prs }].filter(
        (g) => g.items.length,
      );
    const yours: PullRequest[] = [];
    const review: PullRequest[] = [];
    const other: PullRequest[] = [];
    for (const pr of prs) {
      if (isMine(pr.author)) yours.push(pr);
      else if (pr.requestedReviewers.some(isMine)) review.push(pr);
      else other.push(pr);
    }
    return [
      { id: 'yours', label: 'Yours', items: yours },
      { id: 'review', label: 'Waiting for your review', items: review },
      { id: 'other', label: 'Other open', items: other },
    ].filter((g) => g.items.length);
  });
  /** Rows in display order, for arrow keys. */
  const ordered = $derived(groups.flatMap((g) => g.items));
  /** Each PR's position in `ordered`, for its row's keyboard index. */
  const orderIndex = $derived(new Map(ordered.map((p, i) => [p.number, i])));

  async function refresh() {
    await repo.prs.refreshPullRequests();
    if (chip !== 'open') void repo.prs.loadPrState(chip, query);
  }

  // ── Selection ──────────────────────────────────────────────────────────────
  let selectedNumber = $state<number | null>(null);
  const selected = $derived(ordered.find((p) => p.number === selectedNumber) ?? null);
  const selectedIndex = $derived(ordered.findIndex((p) => p.number === selectedNumber));
  $effect(() => {
    const list = ordered;
    if (!list.length || list.some((p) => p.number === selectedNumber)) return;
    untrack(() => (selectedNumber = list[0].number));
  });
  // One opened from My pull requests: select it once it's in the list.
  $effect(() => {
    const want = repo.prs.prToSelect;
    if (want == null || !ordered.some((p) => p.number === want)) return;
    untrack(() => {
      repo.prs.prToSelect = null;
      const i = ordered.findIndex((p) => p.number === want);
      selectAt(i);
    });
  });
  // Load the selected PR's details (reviews, checks, comments, threads).
  $effect(() => {
    const pr = selected;
    if (!pr) return;
    untrack(() => {
      if (repo.prs.selectedPr?.number !== pr.number) void repo.prs.selectPr(pr);
    });
  });
  /** Details for the selected PR, once they've arrived. */
  const loaded = $derived(
    !!selected && repo.prs.selectedPr?.number === selected.number && !repo.prs.prDiffLoading,
  );

  let listEl = $state<HTMLElement>();
  function selectAt(i: number) {
    const p = ordered[i];
    if (!p) return;
    selectedNumber = p.number;
    listEl?.querySelector<HTMLElement>(`[data-nav-index="${i}"]`)?.focus();
  }
  let grabbed = false;
  $effect(() => {
    if (grabbed || !ordered.length) return;
    grabbed = true;
    if (mayGrabFocus()) void tick().then(() => selectAt(Math.max(0, selectedIndex)));
  });

  let replyEl = $state<HTMLTextAreaElement>();
  /** Reply / comment on the selected pull request (`r` is Repos everywhere). */
  function onListKeydown(e: KeyboardEvent) {
    if (kb.is(e, 'reply-pr') && selected) {
      e.preventDefault();
      const first = openThreads[0];
      if (first) void startThreadReply(first);
      else replyEl?.focus();
      return;
    }
    handleListKeydown(e, {
      count: ordered.length,
      index: selectedIndex,
      select: selectAt,
      activate: (i) => void checkOut(ordered[i]),
    });
  }

  // ── Words ──────────────────────────────────────────────────────────────────
  type Tone = 'success' | 'danger' | 'warning' | 'muted' | 'accent';
  type Item = { tone: 'bad' | 'wait' | 'ok' | 'info'; text: string };

  const initials = (who: string) =>
    who
      .split(/[\s._-]+/)
      .filter(Boolean)
      .slice(0, 2)
      .map((w) => w[0])
      .join('')
      .toUpperCase() || '?';
  const epoch = (iso: string) => {
    const t = Date.parse(iso);
    return isNaN(t) ? null : Math.floor(t / 1000);
  };
  const when = (iso: string) => {
    const t = epoch(iso);
    return t === null ? '' : relTime(t);
  };
  /** The tooltip on a time: exact, or how long ago when times show exact. */
  const whenTip = (iso: string) => {
    const t = Date.parse(iso);
    return isNaN(t) ? undefined : timeTip(Math.floor(t / 1000));
  };
  function duration(s: number | null): string {
    if (s == null) return '';
    if (s < 60) return `${s}s`;
    if (s < 3600) return `${Math.floor(s / 60)}m ${s % 60}s`;
    return `${Math.floor(s / 3600)}h ${Math.floor((s % 3600) / 60)}m`;
  }

  const rowCi = (pr: PullRequest): CiStatus | null =>
    pr.number === selected?.number && loaded
      ? repo.prs.prCiStatus
      : (repo.prs.prRowInfo[pr.number]?.ci ?? null);
  const rowDetails = (pr: PullRequest): PrDetails | null =>
    pr.number === selected?.number && loaded
      ? repo.prs.prDetails
      : (repo.prs.prRowInfo[pr.number]?.details ?? null);
  const conflicts = (pr: PullRequest) => rowDetails(pr)?.hasConflicts ?? pr.hasConflicts;

  const ci = $derived(loaded ? repo.prs.prCiStatus : null);
  const details = $derived(loaded ? repo.prs.prDetails : null);
  const checks = $derived(ci?.checks ?? []);
  const failing = $derived(checks.filter((c) => c.status === 'failure'));
  const running = $derived(checks.filter((c) => c.status === 'pending'));
  const passed = $derived(checks.filter((c) => c.status === 'success'));
  const reviews = $derived(loaded ? repo.prs.prReviews : []);
  const threads = $derived(details?.threadsSupported ? details.threads : []);
  const openThreads = $derived(threads.filter((t) => !t.resolved));
  const doneThreads = $derived(threads.filter((t) => t.resolved));
  /** The comments the threads show: GitLab's notes list has every one of
   *  them again, with no file or line to tell them apart. */
  const inThreads = $derived(new Set(threads.flatMap((t) => t.comments.map((c) => c.id))));
  /** Comments not attached to a thread (with thread support), or all of them. */
  const generalComments = $derived(
    loaded
      ? details?.threadsSupported
        ? repo.prs.prComments.filter((c) => !c.path && !inThreads.has(c.id))
        : repo.prs.prComments
      : [],
  );

  /** Conversations in time order: threads (by their first comment; resolved
   *  ones only when shown) and plain comments together. Oldest first, like a
   *  chat, unless switched (remembered). */
  let showResolved = $state(false);
  // ── Description ───────────────────────────────────────────────────────────
  /** A long description shows its first few lines until opened. */
  let descriptionOpen = $state(false);
  let descriptionEl = $state<HTMLDivElement>();
  let descriptionLong = $state(false);
  $effect(() => {
    void selectedNumber;
    descriptionOpen = false;
  });
  $effect(() => {
    void selected?.body;
    const el = descriptionEl;
    if (!el || descriptionOpen) return;
    descriptionLong = el.scrollHeight > el.clientHeight + 1;
  });

  let newestFirst = $state(localStorage.getItem('prs.newestFirst') === '1');
  function toggleOrder() {
    newestFirst = !newestFirst;
    try {
      localStorage.setItem('prs.newestFirst', newestFirst ? '1' : '0');
    } catch {
      // Storage unavailable: still applies this session.
    }
  }
  type Entry =
    | { kind: 'thread'; id: string; at: number; thread: ReviewThread }
    | { kind: 'comment'; id: string; at: number; comment: (typeof generalComments)[number] };
  const timeOf = (iso: string | null | undefined) => (iso ? Date.parse(iso) || 0 : 0);
  const conversation = $derived.by((): Entry[] => {
    const out: Entry[] = [
      ...[...openThreads, ...(showResolved ? doneThreads : [])].map((t): Entry => ({
        kind: 'thread',
        id: `t:${t.id}`,
        at: timeOf(t.comments[0]?.createdAt),
        thread: t,
      })),
      ...generalComments.map((c): Entry => ({
        kind: 'comment',
        id: `c:${c.id}`,
        at: timeOf(c.createdAt),
        comment: c,
      })),
    ];
    out.sort((a, b) => (newestFirst ? b.at - a.at : a.at - b.at));
    return out;
  });

  /** What stands between the selected PR and merging. */
  const checklist = $derived.by((): Item[] => {
    const pr = selected;
    if (!pr || !loaded || pr.state === 'merged' || pr.state === 'closed') return [];
    const out: Item[] = [];
    const target = pr.targetBranch;
    if (pr.draft) out.push({ tone: 'bad', text: "It's still a draft" });
    for (const r of reviews.filter((r) => r.state === 'changes_requested'))
      out.push({ tone: 'bad', text: `${personName(r.author)} asked for changes` });
    for (const c of failing) out.push({ tone: 'bad', text: `${c.name} is failing` });
    if (conflicts(pr) === true) out.push({ tone: 'bad', text: `Conflicts with ${target}` });
    if (openThreads.length)
      out.push({
        tone: 'wait',
        text: `${plural(openThreads.length, 'conversation')} not resolved`,
      });
    if (running.length)
      out.push({ tone: 'wait', text: `${plural(running.length, 'check')} still running` });
    const approvals = reviews.filter((r) => r.state === 'approved');
    const required = details?.requiredApprovals ?? null;
    if (required) {
      out.push({
        tone: approvals.length >= required ? 'ok' : 'wait',
        text: `${Math.min(approvals.length, required)} of ${required} required approvals`,
      });
    }
    const reviewed = new Set(reviews.map((r) => r.author));
    for (const who of pr.requestedReviewers.filter((w) => !reviewed.has(w)))
      out.push({
        tone: required ? 'info' : 'wait',
        text: `Waiting for a review from ${personName(who)}`,
      });
    if (conflicts(pr) === false) out.push({ tone: 'ok', text: `No conflicts with ${target}` });
    const behind = details?.behindBy;
    if (behind === 0) out.push({ tone: 'ok', text: `Up to date with ${target}` });
    else if (behind)
      out.push({ tone: 'info', text: `${plural(behind, 'commit')} behind ${target}` });
    return out;
  });
  const blockers = $derived(checklist.filter((i) => i.tone === 'bad' || i.tone === 'wait'));
  /** What's fine, in one line under the blockers. */
  const fine = $derived(
    checklist
      .filter((i) => i.tone === 'ok' || i.tone === 'info')
      .map((i) => i.text)
      .join(' · '),
  );
  const toFix = $derived(checklist.filter((i) => i.tone === 'bad').length);
  const waiting = $derived(checklist.filter((i) => i.tone === 'wait').length);
  const isOpen = $derived(!!selected && selected.state !== 'merged' && selected.state !== 'closed');
  const mergeable = $derived(loaded && isOpen && !toFix && !waiting);
  const verdict = $derived(
    !selected
      ? ''
      : selected.state === 'merged'
        ? 'Merged'
        : selected.state === 'closed'
          ? 'Closed without merging'
          : !loaded
            ? 'Checking…'
            : toFix
              ? `Can't merge yet: ${plural(toFix, 'thing')} to fix`
              : waiting
                ? `Almost there: waiting on ${plural(waiting, 'thing')}`
                : 'Ready to merge',
  );

  /** The status pill: what's most worth knowing about a PR. */
  function pill(pr: PullRequest): { label: string; tone: Tone } {
    if (pr.state === 'merged') return { label: 'Merged', tone: 'accent' };
    if (pr.state === 'closed') return { label: 'Closed', tone: 'muted' };
    if (pr.draft) return { label: 'Draft', tone: 'muted' };
    if (conflicts(pr)) return { label: 'Has conflicts', tone: 'danger' };
    const sel = pr.number === selected?.number && loaded;
    if (sel && reviews.some((r) => r.state === 'changes_requested'))
      return { label: 'Changes requested', tone: 'danger' };
    const c = checksSummary(rowCi(pr));
    if (c?.tone === 'bad') return { label: 'Checks failing', tone: 'danger' };
    if (c?.tone === 'wait') return { label: 'Checks running', tone: 'warning' };
    if (sel && mergeable) return { label: 'Ready to merge', tone: 'success' };
    if (pr.requestedReviewers.length) return { label: 'Needs review', tone: 'accent' };
    return { label: 'Open', tone: 'muted' };
  }

  // ── Merge ──────────────────────────────────────────────────────────────────
  const METHOD_LABEL: Record<MergeMethod, string> = {
    squash: 'Squash and merge',
    merge: 'Merge',
    rebase: 'Rebase and merge',
  };
  const methodKey = $derived(`commitment.prMergeMethod:${repo.path}`);
  let chosenMethod = $state<MergeMethod | null>(null);
  $effect(() => {
    const key = methodKey;
    untrack(() => {
      try {
        chosenMethod = (localStorage.getItem(key) as MergeMethod | null) ?? null;
      } catch {
        chosenMethod = null;
      }
    });
  });
  const allowedMethods = $derived<MergeMethod[]>(
    details?.mergeMethods?.length ? details.mergeMethods : ['squash', 'merge', 'rebase'],
  );
  const method = $derived<MergeMethod>(
    chosenMethod && allowedMethods.includes(chosenMethod) ? chosenMethod : allowedMethods[0],
  );
  function setMethod(m: MergeMethod) {
    chosenMethod = m;
    try {
      localStorage.setItem(methodKey, m);
    } catch {
      // Not remembered; fine.
    }
  }

  // Merging is public and can't be undone, so it asks first: the method, the
  // branch it goes into, and whether to delete the branch afterwards.
  let confirmingMerge = $state<PullRequest | null>(null);
  const DELETE_AFTER_KEY = 'commitment.prDeleteBranchAfterMerge';
  let deleteAfter = $state(readDeleteAfter());
  function readDeleteAfter(): boolean {
    try {
      return localStorage.getItem(DELETE_AFTER_KEY) === '1';
    } catch {
      return false;
    }
  }
  function setDeleteAfter(on: boolean) {
    deleteAfter = on;
    try {
      localStorage.setItem(DELETE_AFTER_KEY, on ? '1' : '0');
    } catch {
      // Not remembered; fine.
    }
  }

  function merge() {
    const pr = selected;
    if (!pr || !mergeable || repo.busy) return;
    confirmingMerge = pr;
  }

  async function confirmMerge() {
    const pr = confirmingMerge;
    confirmingMerge = null;
    if (!pr || repo.prs.selectedPr?.number !== pr.number) return;
    const del = deleteAfter && repo.prs.canDeletePrBranch(pr);
    const { deleted, kept } = await repo.prs.mergePr(method, del);
    if (repo.error) return;
    const parts = [`Merged #${pr.number} into ${pr.targetBranch}.`];
    if (deleted.length) parts.push(`Deleted ${deleted.join(' and ')}.`);
    if (kept.length) parts.push(`Kept ${kept.join(', ')}.`);
    toast.addToast(parts.join(' '), kept.length ? 'info' : 'success', kept.length ? 6000 : 3000);
  }

  // ⌘⌥M from the keymap — only requests made while this view shows.
  let lastMergeRequest = untrack(() => repo.prs.mergePrRequest);
  $effect(() => {
    const n = repo.prs.mergePrRequest;
    if (n === lastMergeRequest) return;
    lastMergeRequest = n;
    untrack(merge);
  });

  // The right-click menu: the panel's actions for that pull request.
  let menu = $state<{ x: number; y: number; pr: PullRequest } | null>(null);

  /** What can be done with a pull request: its context menu, and the
   *  palette's items for the selected one. Merging, reviewing and closing
   *  act on the selected one (its details are loaded). */
  function prActions(pr: PullRequest): ObjectAction[] {
    const open = pr.state !== 'merged' && pr.state !== 'closed';
    const isSelected = selected?.number === pr.number;
    return actionList([
      open && {
        id: 'check-out',
        label: `Check out ${pr.sourceBranch}`,
        disabled: repo.busy,
        shortcut: 'Enter',
        run: () => checkOut(pr),
      },
      open && {
        id: 'merge',
        label: 'Merge…',
        disabled: repo.busy || !mergeable || !isSelected,
        shortcut: kb.chordFor('merge-pr'),
        run: merge,
      },
      open && {
        id: 'rebase',
        label: `Rebase onto ${pr.targetBranch}…`,
        disabled: repo.busy || preparingRebase,
        run: () => rebasePr(pr),
      },
      open &&
        isSelected && {
          id: 'approve',
          label: 'Approve',
          disabled: repo.busy,
          run: () => review('approve'),
        },
      open &&
        isSelected &&
        pr.draft && {
          id: 'ready',
          label: 'Ready for review',
          disabled: repo.busy,
          run: markReady,
        },
      open &&
        isSelected && {
          id: 'close',
          label: 'Close without merging…',
          disabled: repo.busy,
          run: () => (confirmingClose = pr),
        },
      {
        id: 'open-on-forge',
        label: `Open on ${forge}`,
        sep: open,
        run: () => openExternal(pr.webUrl),
      },
      { id: 'copy-link', label: 'Copy link', run: () => copyText(pr.webUrl, 'Link copied') },
      {
        id: 'copy-branch',
        label: 'Copy branch name',
        run: () => copyText(pr.sourceBranch, 'Branch name copied'),
      },
    ]);
  }

  // The selected pull request's actions, for the palette.
  $effect(() => {
    const pr = selected;
    const sel = pr
      ? { kind: 'Pull request', name: `#${pr.number} ${pr.title}`, actions: prActions(pr) }
      : null;
    repo.selectedActions = sel;
    return () => {
      if (repo.selectedActions === sel) repo.selectedActions = null;
    };
  });

  async function checkOut(pr: PullRequest | null) {
    if (!pr) return;
    try {
      const local = await repo.prs.checkoutPr(pr);
      toast.addToast(`Switched to ${local}.`, 'success', 2500);
    } catch {
      // Shown by the store.
    }
  }

  // ── Rebase onto the target (a PR with conflicts) ───────────────────────────
  let rebaseRef = $state<string | null>(null);
  let rebaseName = $state<string | null>(null);
  let preparingRebase = $state(false);
  /** Check the PR's branch out (if it isn't already), fetch so the target is
   *  current, then show the rebase onto the target's remote branch. */
  async function rebasePr(pr: PullRequest) {
    preparingRebase = true;
    try {
      await repo.prs.checkoutPr(pr);
      const remote = repo.syncRemote;
      try {
        await repo.fetch(remote);
      } catch {
        // Offline: rebase onto what we have.
      }
      rebaseName = `${remote}/${pr.targetBranch}`;
      rebaseRef = `refs/remotes/${remote}/${pr.targetBranch}`;
    } catch {
      // Shown by the store.
    } finally {
      preparingRebase = false;
    }
  }
  function newPullRequest() {
    const branch = repo.status?.branch;
    // Signed in to the forge: open it here; else on its web page.
    if (repo.hasForge && repo.prs.openNewPr(branch)) return;
    const url =
      origin &&
      branch &&
      newPullRequestUrl(origin.url, branch, repo.remoteOverview?.base ?? 'main');
    if (url) void openExternal(url);
    else toast.addToast(`Couldn't work out where to open a pull request.`, 'info');
  }

  // n from the keymap — only requests made while this view shows.
  $effect(() => repo.requests.on('new-pr', () => newPullRequest()));

  // ── Checks ─────────────────────────────────────────────────────────────────
  let rerunning = $state(false);
  async function rerun() {
    rerunning = true;
    try {
      await repo.prs.rerunPrChecks();
      toast.addToast('Re-running the failed checks.', 'success', 2500);
    } catch {
      // Shown by the store.
    } finally {
      rerunning = false;
    }
  }

  // ── Reviewers ──────────────────────────────────────────────────────────────
  let requesting = $state(false);
  let requestValue = $state('');
  let requestEl = $state<HTMLInputElement>();
  async function startRequest() {
    requesting = true;
    requestValue = '';
    await tick();
    requestEl?.focus();
  }
  async function sendRequest() {
    const who = requestValue
      .split(/[\s,]+/)
      .map((w) => w.replace(/^@/, ''))
      .filter(Boolean);
    requesting = false;
    if (!who.length) return;
    try {
      await repo.prs.requestPrReview(who);
      toast.addToast(`Asked ${who.join(', ')} to review.`, 'success', 2500);
    } catch {
      // Shown by the store.
    }
  }

  // ── Conversations ──────────────────────────────────────────────────────────
  let replyingTo = $state<string | null>(null);
  let threadReply = $state('');
  let threadReplyEl = $state<HTMLTextAreaElement>();
  async function startThreadReply(t: ReviewThread) {
    replyingTo = t.id;
    threadReply = '';
    await tick();
    threadReplyEl?.focus();
  }
  async function sendThreadReply(t: ReviewThread) {
    const body = threadReply.trim();
    if (!body) return;
    try {
      await repo.prs.replyPrThread(t.id, body);
      replyingTo = null;
      threadReply = '';
    } catch {
      // Kept for a retry; shown by the store.
    }
  }
  async function resolve(t: ReviewThread, resolved: boolean) {
    try {
      await repo.prs.resolvePrThread(t.id, resolved);
    } catch {
      // Shown by the store.
    }
  }
  /** Open the file: in the editor when the PR's branch is checked out here,
   *  otherwise the forge's diff page. */
  function goToCode(t: ReviewThread) {
    const pr = selected;
    if (!pr || !t.path) return;
    if (repo.status?.branch === pr.sourceBranch) {
      void openInExternalEditor(repo.path, t.path).catch(() => openExternal(filesUrl(pr)));
    } else void openExternal(filesUrl(pr));
  }
  function filesUrl(pr: PullRequest): string {
    if (forge === 'GitLab') return `${pr.webUrl}/diffs`;
    if (forge === 'Bitbucket') return `${pr.webUrl}/diff`;
    return `${pr.webUrl}/files`;
  }

  let reply = $state('');
  async function sendReply() {
    const body = reply.trim();
    if (!body) return;
    try {
      await repo.prs.postPrComment(body);
      reply = '';
    } catch {
      // Kept so it can be retried; the error shows from the store.
    }
  }

  // ── Review, draft, close, auto-merge ───────────────────────────────────────
  let reviewing = $state(false);
  /** Approve, or ask for changes, with what's in the comment box as the
   *  review's words (needed to ask for changes). */
  async function review(verdict: 'approve' | 'requestChanges') {
    const body = reply.trim();
    if (verdict === 'requestChanges' && !body) {
      toast.addToast('Write what needs changing in the comment box, then Request changes.', 'info');
      await tick();
      replyEl?.focus();
      return;
    }
    reviewing = true;
    try {
      await repo.prs.submitPrReview(verdict, body);
      reply = '';
      toast.addToast(verdict === 'approve' ? 'Approved.' : 'Asked for changes.', 'success', 2500);
    } catch {
      // Shown by the store; the words stay in the box.
    } finally {
      reviewing = false;
    }
  }

  async function markReady() {
    try {
      await repo.prs.markPrReady();
      toast.addToast('Ready for review: no longer a draft.', 'success', 2500);
    } catch {
      // Shown by the store.
    }
  }

  let confirmingClose = $state<PullRequest | null>(null);
  async function setOpen(open: boolean, pr: PullRequest | null = repo.prs.selectedPr) {
    confirmingClose = null;
    if (!pr) return;
    try {
      await repo.prs.setPrOpen(open, pr);
    } catch {
      return; // Shown by the store.
    }
    if (open) {
      toast.addToast(`Reopened #${pr.number}.`, 'success', 3000);
      return;
    }
    // It leaves the Open list, so Reopen is on the notice (and under Closed).
    toast.addToast(
      `Closed #${pr.number} without merging.`,
      'success',
      UNDO_MS,
      forge === 'Bitbucket'
        ? undefined
        : { label: 'Reopen', onClick: () => void setOpen(true, { ...pr, state: 'closed' }) },
    );
  }

  async function toggleAutoMerge(box: HTMLInputElement) {
    const on = box.checked;
    try {
      await repo.prs.setPrAutoMerge(method, on);
      toast.addToast(
        on
          ? `It merges by itself (${METHOD_LABEL[method].toLowerCase()}) once its checks pass and it's approved.`
          : 'Auto-merge is off.',
        'success',
        3500,
      );
    } catch {
      // Shown by the store; the box shows it's still as it was.
      box.checked = !on;
    }
  }
</script>

<div class="prs">
  <div class="main-col" data-focus-region="sidebar">
    <div class="column">
      <div class="toolbar">
        <div class="chips" role="radiogroup" aria-label="Show" data-scope-chips use:radioGroups>
          {#each [{ id: 'open', label: 'Open' }, { id: 'merged', label: 'Merged' }, { id: 'closed', label: 'Closed' }] as c (c.id)}
            {@const list =
              c.id === 'open'
                ? repo.prs.pullRequests
                : repo.prs.prOther[c.id as 'merged' | 'closed']}
            <button
              class="chip"
              class:on={chip === c.id}
              role="radio"
              aria-checked={chip === c.id}
              onclick={() => choose(c.id as PrState)}
              >{c.label}{list && (c.id === 'open' || list.length)
                ? ` · ${list.length}${c.id !== 'open' && repo.prs.prOtherNext[c.id as 'merged' | 'closed'] ? '+' : ''}`
                : ''}</button
            >
          {/each}
        </div>
        <label class="search">
          <span class="sr-only">Search pull requests</span>
          <input
            bind:value={query}
            placeholder={chip === 'open' ? 'Filter pull requests' : `Search all ${chip}`}
            autocomplete="off"
            spellcheck="false"
            onkeydown={(e) => {
              if (e.key === 'Escape' && query) {
                e.preventDefault();
                e.stopPropagation();
                query = '';
              }
            }}
          />
        </label>
        <span class="synced">
          {#if repo.prs.prLoading}
            Syncing with {forge}…
          {:else if repo.prs.prSyncedAt}
            Synced with {forge} {relTime(repo.prs.prSyncedAt)}
          {/if}
        </span>
        <ActionButton
          size="md"
          disabled={repo.prs.prLoading}
          onclick={refresh}
          title="Fetch everything again: the list, checks, reviews and comments"
          >Refresh</ActionButton
        >
        <span class="grow"></span>
        <ActionButton size="md" chord={kb.chordFor('new-pull-request')} onclick={newPullRequest}
          >New pull request</ActionButton
        >
      </div>

      {#if repo.prs.prNeedsAccount}
        <div class="needs-account">
          <p class="empty">
            Link your {forgeName} account to see this repository's pull requests.
          </p>
          {#if onManageAccounts}
            <ActionButton size="md" variant="primary" onclick={onManageAccounts}
              >Link an account…</ActionButton
            >
          {/if}
        </div>
      {:else if !listLoaded}
        <p class="empty">Loading pull requests…</p>
      {:else if !prs.length}
        <p class="empty">
          {query.trim()
            ? `No ${chip} pull requests match “${query.trim()}”.`
            : `No ${chip} pull requests.`}
        </p>
      {:else}
        <div
          role="listbox"
          aria-label="Pull requests"
          bind:this={listEl}
          tabindex="-1"
          onkeydown={onListKeydown}
        >
          {#each groups as g (g.id)}
            <div class="group-label" role="presentation">{g.label} · {g.items.length}</div>
            <section class="card" role="presentation">
              {#each g.items as pr (pr.number)}
                {@const i = orderIndex.get(pr.number) ?? -1}
                {@const p = pill(pr)}
                {@const cs = chip === 'open' ? checksSummary(rowCi(pr)) : null}
                {@const d = rowDetails(pr)}
                <button
                  class="row"
                  role="option"
                  aria-selected={selectedNumber === pr.number}
                  data-nav-index={i}
                  tabindex={selectedNumber === pr.number || (selectedIndex < 0 && i === 0) ? 0 : -1}
                  onclick={() => (selectedNumber = pr.number)}
                  ondblclick={() => checkOut(pr)}
                  oncontextmenu={(e) => {
                    e.preventDefault();
                    selectedNumber = pr.number;
                    menu = { x: e.clientX, y: e.clientY, pr };
                  }}
                >
                  <span class="line1">
                    <span class="pill {p.tone}">{p.label}</span>
                    <span class="title" title={pr.title}>{pr.title}</span>
                    <span class="when" title={whenTip(pr.updatedAt)}>{when(pr.updatedAt)}</span>
                  </span>
                  <span class="line2">
                    <span class="meta">#{pr.number} · {personName(pr.author)}</span>
                    <span class="meta mono branch-text" title={pr.sourceBranch}
                      >{pr.sourceBranch}</span
                    >
                    <span class="row-meta">
                      {#if cs?.tone === 'ok'}<span class="checks ok">{cs.text}</span>{/if}
                      {#if pr.commentCount}
                        <span
                          class="meta"
                          aria-label={plural(pr.commentCount, 'comment')}
                          title={plural(pr.commentCount, 'comment')}>💬 {pr.commentCount}</span
                        >
                      {/if}
                      {#if d?.additions != null}
                        <span class="meta"
                          ><span class="add">+{d.additions}</span>
                          <span class="del">−{d.deletions ?? 0}</span></span
                        >
                      {/if}
                    </span>
                  </span>
                </button>
              {/each}
            </section>
          {/each}
          {#if hasMore && chip !== 'open'}
            {@const state = chip}
            <div class="more">
              <ActionButton
                size="md"
                disabled={repo.prs.prOtherMoreLoading[state]}
                onclick={() => void repo.prs.loadMorePrs(state)}
                >{repo.prs.prOtherMoreLoading[state] ? 'Loading…' : 'Load more'}</ActionButton
              >
            </div>
          {/if}
        </div>
        <div class="hints">
          <span><Kbd single chord="ArrowUp" /> <Kbd single chord="ArrowDown" /> Pick one</span>
          <span><Kbd single chord="Enter" /> Check out</span>
          <span><Kbd single chord={kb.chordFor('reply-pr') ?? ''} /> Reply</span>
        </div>
      {/if}
    </div>
  </div>

  {#if panels.details && selected}
    {@const pr = selected}
    <aside
      class="detail"
      transition:panelSlide
      class:no-anim={panels.dragging}
      style:width="{panels.widths.prs}px"
      aria-label="Pull request details"
      data-focus-region="detail"
    >
      <PanelResizer panel="prs" edge="left" label="Resize pull request details" />
      <div class="detail-scroll">
        <div class="detail-head">
          <div class="detail-title">{pr.title}</div>
          <div class="head-line">
            <span class="meta"
              >#{pr.number} · opened {when(pr.createdAt)} by {personName(pr.author)}</span
            >
          </div>
          <div class="head-line">
            <span class="branch mono">{pr.sourceBranch}</span>
            <span class="meta">→</span>
            <span class="branch mono">{pr.targetBranch}</span>
          </div>
          <div class="head-line">
            {#if details?.commits != null}<span class="meta"
                >{plural(details.commits, 'commit')}</span
              >{/if}
            {#if details?.changedFiles != null}
              <span class="meta">{plural(details.changedFiles, 'file')}</span>
            {:else if loaded && repo.prs.prDiffs.length}
              <span class="meta">{plural(repo.prs.prDiffs.length, 'file')}</span>
            {/if}
            {#if details?.additions != null}
              <span class="meta"
                ><span class="add">+{details.additions}</span>
                <span class="del">−{details.deletions ?? 0}</span></span
              >
            {/if}
            {#each pr.labels as l (l)}<span class="label-tag">{l}</span>{/each}
          </div>
        </div>

        {#if pr.body.trim()}
          <div class="label label-row">
            <span>Description</span>
            {#if descriptionLong || descriptionOpen}
              <button class="link" onclick={() => (descriptionOpen = !descriptionOpen)}
                >{descriptionOpen ? 'Show less' : 'Show all'}</button
              >
            {/if}
          </div>
          <div
            class="description"
            class:clamped={!descriptionOpen}
            class:faded={descriptionLong && !descriptionOpen}
            bind:this={descriptionEl}
          >
            <Markdown source={pr.body} repoPath={repo.path} pageUrl={pr.webUrl} />
          </div>
        {/if}

        <div class="verdict" class:ok={mergeable || pr.state === 'merged'} class:bad={!!toFix}>
          <div class="verdict-line">{verdict}</div>
          {#if blockers.length}
            <ul class="checklist">
              {#each blockers as item (item.text)}
                <li class={item.tone}>
                  <span class="mark" aria-hidden="true">{item.tone === 'bad' ? '✕' : '◐'}</span>
                  {item.text}
                </li>
              {/each}
            </ul>
          {/if}
          {#if fine}<p class="fine">{fine}</p>{/if}
        </div>

        {#if checks.length || details?.deployments?.length}
          <div class="label label-row">
            <span>Checks</span>
            {#if failing.length && isOpen}
              <button class="link" disabled={rerunning} onclick={rerun}
                >{rerunning ? 'Re-running…' : 'Re-run failed'}</button
              >
            {/if}
          </div>
          <div class="list">
            {#each [...failing, ...running] as c (c.name)}
              <div class="check">
                <span class="mark {c.status === 'failure' ? 'bad' : 'wait'}"
                  >{c.status === 'failure' ? '✕' : '◐'}</span
                >
                <span class="grow check-text">
                  <span>{c.name}</span>
                  <span class="quote"
                    >{c.summary ?? (c.status === 'failure' ? 'Failing' : 'In progress')}</span
                  >
                </span>
                {#if c.durationSecs != null}<span class="meta">{duration(c.durationSecs)}</span
                  >{/if}
                {#if c.url}
                  <button class="link" onclick={() => openExternal(c.url ?? '')}>Logs</button>
                {/if}
              </div>
            {/each}
            {#if passed.length}
              <div class="check passed">
                <span class="mark ok">✓</span>
                <span class="grow"
                  >{failing.length || running.length
                    ? `+ ${passed.length} more`
                    : passed.length === 1
                      ? '1 check'
                      : 'All checks'}
                  passed: {passed.map((c) => c.name).join(', ')}</span
                >
              </div>
            {/if}
            {#each details?.deployments ?? [] as dep (dep.environment)}
              <div class="check">
                <span class="mark ok">↗</span>
                <span class="grow">Preview · {dep.environment}</span>
                <button class="link" onclick={() => openExternal(dep.url)}>Open</button>
              </div>
            {/each}
          </div>
        {/if}

        {#if loaded}
          <div class="label label-row">
            <span>Reviewers</span>
            {#if isOpen}
              <button class="link" onclick={startRequest}>Request review…</button>
            {/if}
          </div>
          <div class="list">
            {#if requesting}
              <input
                bind:this={requestEl}
                bind:value={requestValue}
                class="text-input"
                placeholder="{forge} usernames{forge === 'GitHub'
                  ? ' or org/team'
                  : ''}, separated by commas"
                aria-label="Who to ask for a review"
                onkeydown={(e) => {
                  if (e.key === 'Enter') void sendRequest();
                  if (e.key === 'Escape') {
                    e.stopPropagation();
                    requesting = false;
                  }
                }}
                onblur={() => (requesting = false)}
              />
            {/if}
            {#if !reviews.length && !pr.requestedReviewers.length && !requesting}
              <p class="empty small">No reviewers yet.</p>
            {/if}
            {#each reviews as r (r.author)}
              <div class="reviewer">
                <span class="avatar">{initials(r.author)}</span>
                <span class="grow">
                  <span title={r.author}>{personName(r.author)}</span>
                  {#if r.body}<span class="quote">{r.body}</span>{/if}
                </span>
                <span
                  class="state"
                  class:ok={r.state === 'approved'}
                  class:bad={r.state === 'changes_requested'}
                  >{r.state === 'approved'
                    ? 'Approved'
                    : r.state === 'changes_requested'
                      ? 'Asked for changes'
                      : 'Commented'}</span
                >
                <span class="meta" title={whenTip(r.submittedAt)}>{when(r.submittedAt)}</span>
              </div>
            {/each}
            {#each pr.requestedReviewers.filter((w) => !reviews.some((r) => r.author === w)) as who (who)}
              <div class="reviewer">
                <span class="avatar">{initials(who)}</span>
                <span class="grow" title={who}>{personName(who)}</span>
                <span class="state">Not reviewed yet</span>
              </div>
            {/each}
          </div>
        {/if}

        <div class="label label-row">
          <span>Conversations</span>
          {#if threads.length}
            <span class="label-meta"
              >{openThreads.length} unresolved · {doneThreads.length} resolved</span
            >
          {/if}
          <span class="grow"></span>
          {#if conversation.length > 1}
            <button
              class="link"
              title="Show the {newestFirst ? 'oldest' : 'newest'} messages first"
              onclick={toggleOrder}>{newestFirst ? 'Newest first ↓' : 'Oldest first ↑'}</button
            >
          {/if}
        </div>
        <div class="list">
          {#if !loaded}
            <p class="empty small">Loading…</p>
          {:else if !threads.length && !generalComments.length}
            <p class="empty small">No comments yet.</p>
          {/if}
          {#each conversation as entry (entry.id)}
            {#if entry.kind === 'thread'}
              {@const t = entry.thread}
              {@const first = t.comments[0]}
              <div class="comment" class:resolved={t.resolved}>
                <div class="comment-head">
                  <span class="avatar">{initials(first?.author ?? '?')}</span>
                  <span class="who" title={first?.author}>{personName(first?.author ?? '')}</span>
                  {#if t.path}{@const where = `${t.path}${t.line ? `:${t.line}` : ''}`}<span
                      class="mono meta where"
                      title={where}>{where}</span
                    >{/if}
                  <span class="grow"></span>
                  <span class="meta when">{first ? when(first.createdAt) : ''}</span>
                </div>
                {#if first}<div class="comment-body">
                    <Markdown source={first.body} repoPath={repo.path} pageUrl={pr.webUrl} />
                  </div>{/if}
                {#each t.comments.slice(1) as c (c.id)}
                  {#if c.system}
                    <div class="system-note">
                      <span class="who" title={c.author}>{personName(c.author)}</span>
                      <Markdown source={c.body} repoPath={repo.path} pageUrl={pr.webUrl} compact />
                      <span class="meta when" title={whenTip(c.createdAt)}>{when(c.createdAt)}</span
                      >
                    </div>
                  {:else}
                    <div class="thread-reply">
                      <div class="comment-head">
                        <span class="avatar small">{initials(c.author)}</span>
                        <span class="who" title={c.author}>{personName(c.author)}</span>
                        <span class="grow"></span>
                        <span class="meta when" title={whenTip(c.createdAt)}
                          >{when(c.createdAt)}</span
                        >
                      </div>
                      <div class="comment-body">
                        <Markdown source={c.body} repoPath={repo.path} pageUrl={pr.webUrl} />
                      </div>
                    </div>
                  {/if}
                {/each}
                {#if replyingTo === t.id}
                  <textarea
                    bind:this={threadReplyEl}
                    bind:value={threadReply}
                    class="reply"
                    rows="2"
                    placeholder="Reply…"
                    aria-label="Reply to this conversation"
                    onkeydown={(e) => {
                      if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) {
                        e.preventDefault();
                        void sendThreadReply(t);
                      }
                      if (e.key === 'Escape') {
                        e.stopPropagation();
                        replyingTo = null;
                      }
                    }}
                  ></textarea>
                {/if}
                <div class="thread-actions">
                  {#if replyingTo === t.id}
                    <ActionButton chord="Mod+Enter" onclick={() => sendThreadReply(t)}
                      >Send</ActionButton
                    >
                  {:else}
                    <button class="link" onclick={() => startThreadReply(t)}
                      >Reply <Kbd single chord={kb.chordFor('reply-pr') ?? ''} /></button
                    >
                  {/if}
                  {#if t.path}<button class="link" onclick={() => goToCode(t)}>Go to code</button
                    >{/if}
                  <button class="link" onclick={() => resolve(t, !t.resolved)}
                    >{t.resolved ? 'Unresolve' : 'Resolve'}</button
                  >
                </div>
              </div>
            {:else}
              {@const c = entry.comment}
              <div class="comment">
                <div class="comment-head">
                  <span class="avatar">{initials(c.author)}</span>
                  <span class="who" title={c.author}>{personName(c.author)}</span>
                  {#if c.path}{@const where = `${c.path}${c.line ? `:${c.line}` : ''}`}<span
                      class="mono meta where"
                      title={where}>{where}</span
                    >{/if}
                  <span class="grow"></span>
                  <span class="meta when" title={whenTip(c.createdAt)}>{when(c.createdAt)}</span>
                </div>
                <div class="comment-body">
                  <Markdown source={c.body} repoPath={repo.path} pageUrl={pr.webUrl} />
                </div>
              </div>
            {/if}
          {/each}
          {#if doneThreads.length}
            <button class="link show-resolved" onclick={() => (showResolved = !showResolved)}
              >{showResolved ? 'Hide' : 'Show'}
              {plural(doneThreads.length, 'resolved conversation')}</button
            >
          {/if}
          <textarea
            bind:this={replyEl}
            bind:value={reply}
            class="reply"
            rows="2"
            placeholder="Comment…"
            aria-label="Comment"
            onkeydown={(e) => {
              if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) {
                e.preventDefault();
                void sendReply();
              }
              if (e.key === 'Escape') {
                e.stopPropagation();
                replyEl?.blur();
              }
            }}
          ></textarea>
          {#if reply.trim()}
            <div class="reply-row">
              <ActionButton chord="Mod+Enter" onclick={sendReply}>Send</ActionButton>
            </div>
          {/if}
        </div>

        <div class="actions">
          {#if isOpen}
            <div class="merge-row">
              <button
                class="act"
                disabled={repo.busy || reviewing}
                title="Approve it on {forge}, with what's in the comment box, if anything"
                onclick={() => review('approve')}>Approve</button
              >
              <button
                class="act"
                disabled={repo.busy || reviewing}
                title="Ask for changes on {forge}: say what in the comment box first"
                onclick={() => review('requestChanges')}>Request changes</button
              >
            </div>
            {#if pr.draft}
              <button
                class="act"
                disabled={repo.busy}
                title="Take it out of draft, so it can be reviewed and merged"
                onclick={markReady}>Ready for review</button
              >
            {/if}
            {#if details?.autoMerge != null}
              <label
                class="auto-merge"
                title="Merge it by itself, with the method chosen below, once its checks pass and it's approved"
              >
                <input
                  type="checkbox"
                  checked={details.autoMerge}
                  disabled={repo.busy}
                  onchange={(e) => toggleAutoMerge(e.currentTarget as HTMLInputElement)}
                />
                Merge by itself when ready
              </label>
            {/if}
            <div class="merge-row">
              <Select
                class="method"
                aria-label="How to merge"
                size="md"
                value={method}
                options={allowedMethods.map((m) => ({ value: m, label: METHOD_LABEL[m] }))}
                onchange={(v) => setMethod(v as MergeMethod)}
              />
              <button
                class="act"
                class:primary={mergeable}
                disabled={!mergeable || repo.busy}
                title={mergeable ? '' : verdict}
                onclick={merge}
                ><span>{mergeable ? `${METHOD_LABEL[method]}…` : 'Merge (blocked)'}</span>
                {#if mergeable && kb.chordFor('merge-pr')}<Kbd
                    single
                    chord={kb.chordFor('merge-pr') ?? ''}
                  />{/if}</button
              >
            </div>
          {/if}
          {#if isOpen && conflicts(pr) === true}
            <button
              class="act"
              disabled={repo.busy || preparingRebase}
              title="Replay its commits on top of {pr.targetBranch}, so it no longer conflicts"
              onclick={() => rebasePr(pr)}
              >{preparingRebase ? 'Getting ready…' : `Rebase onto ${pr.targetBranch}…`}</button
            >
          {/if}
          <div class="merge-row">
            <button class="act" disabled={repo.busy || !isOpen} onclick={() => checkOut(pr)}>
              <span>Check out</span><Kbd single chord="Enter" />
            </button>
            <button class="act" onclick={() => openExternal(pr.webUrl)}>Open on {forge}</button>
          </div>
          {#if isOpen}
            <button class="act subtle" disabled={repo.busy} onclick={() => (confirmingClose = pr)}
              >Close without merging…</button
            >
          {:else if pr.state === 'closed'}
            <button class="act" disabled={repo.busy} onclick={() => setOpen(true)}>Reopen</button>
          {/if}
        </div>
      </div>
    </aside>
  {/if}
</div>

<RebaseDialog {repo} bind:base={rebaseRef} onto={rebaseName} />

{#if menu}
  <ObjectActionsMenu
    x={menu.x}
    y={menu.y}
    actions={prActions(menu.pr)}
    onclose={() => (menu = null)}
  />
{/if}

{#if confirmingClose}
  {@const pr = confirmingClose}
  <ConfirmDialog
    title="Close #{pr.number} without merging?"
    message="#{pr.number} “{pr.title}” is closed on {forge} for everyone; its branch stays.{forge ===
    'Bitbucket'
      ? " Bitbucket calls this declining, and it can't be reopened."
      : ' You can reopen it later.'}"
    confirmText="Close"
    danger
    onconfirm={() => setOpen(false, pr)}
    oncancel={() => (confirmingClose = null)}
  />
{/if}

{#if confirmingMerge}
  {@const pr = confirmingMerge}
  <ConfirmDialog
    title="{METHOD_LABEL[method]} #{pr.number}?"
    message="#{pr.number} “{pr.title}” goes into {pr.targetBranch} on {forge}. Everyone sees it, and it can't be undone from here."
    confirmText={METHOD_LABEL[method]}
    onconfirm={confirmMerge}
    oncancel={() => (confirmingMerge = null)}
  >
    {#if repo.prs.canDeletePrBranch(pr)}
      <label class="delete-after">
        <input
          type="checkbox"
          checked={deleteAfter}
          onchange={(e) => setDeleteAfter((e.currentTarget as HTMLInputElement).checked)}
        />
        Delete branch {pr.sourceBranch} afterwards (on {repo.syncRemote} and here)
      </label>
    {:else if pr.fromFork}
      <p class="delete-after-note">Its branch is on a fork, so it's left alone.</p>
    {/if}
  </ConfirmDialog>
{/if}

<style>
  .auto-merge {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .act.subtle {
    color: var(--color-text-muted);
  }
  .prs {
    display: flex;
    flex: 1;
    min-width: 0;
    height: 100%;
    min-height: 0;
  }
  .main-col {
    flex: 1;
    min-width: 0;
    overflow: auto;
    padding: 20px var(--spacing-6);
  }
  .column {
    display: flex;
    flex-direction: column;
    gap: 14px;
    max-width: 860px;
    margin: 0 auto;
  }
  .toolbar {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px var(--spacing-3);
    min-width: 0;
  }
  .toolbar > :global(*) {
    flex-shrink: 0;
  }
  .chips {
    display: flex;
    gap: var(--spacing-2);
  }
  .search {
    display: flex;
    align-items: center;
    width: 200px;
    height: var(--control-height-sm);
    padding: 0 10px;
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-lg);
    background: var(--color-bg-tertiary);
  }
  .search:focus-within {
    border-color: var(--color-accent-border);
  }
  .search input {
    flex: 1;
    min-width: 0;
    border: 0;
    outline: none;
    background: transparent;
    color: var(--color-text-primary);
    font-size: var(--font-size-sm);
  }
  .sr-only {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip: rect(0 0 0 0);
    white-space: nowrap;
  }
  .more {
    display: flex;
    justify-content: center;
    padding: var(--spacing-3) 0;
  }
  .chip {
    display: inline-flex;
    align-items: center;
    height: var(--control-height-sm);
    padding: 0 var(--spacing-3);
    border: 1px solid var(--color-border-strong);
    border-radius: 999px;
    background: var(--color-bg-control);
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
  }
  .chip:hover {
    background: var(--color-bg-hover);
  }
  .chip.on {
    border-color: var(--color-accent-border);
    background: var(--color-accent-subtle);
    color: var(--color-text-primary);
  }
  .checks {
    font-size: var(--font-size-sm);
    white-space: nowrap;
  }
  .checks.bad {
    color: var(--color-danger-text);
  }
  .checks.wait {
    color: var(--color-warning-text);
  }
  .checks.ok {
    color: var(--color-success-text);
  }
  .add {
    color: var(--color-success);
  }
  .del {
    color: var(--color-danger);
  }
  .description {
    /* .detail-scroll is a flex column: without this, a clamped (overflow:
     * hidden) description is squashed to a sliver when the panel is full. */
    flex-shrink: 0;
    margin: 0 20px;
    padding: 10px 12px;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-md);
    background: var(--color-bg-card);
    min-width: 0;
  }
  /* About ten lines, then Show all. */
  .description.clamped {
    max-height: 15em;
    overflow: hidden;
  }
  .description.faded {
    -webkit-mask-image: linear-gradient(to bottom, #000 70%, transparent);
    mask-image: linear-gradient(to bottom, #000 70%, transparent);
  }
  .label-row {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 8px;
    padding-right: 20px;
  }
  .label-row .link {
    text-transform: none;
    letter-spacing: 0;
    font-weight: var(--font-weight-medium);
  }
  .label-meta {
    font-weight: var(--font-weight-normal);
    letter-spacing: 0;
    text-transform: none;
    color: var(--color-text-muted);
  }
  .check-text {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .info > .mark {
    color: var(--color-text-muted);
  }
  .text-input {
    height: var(--control-height);
    padding: 0 var(--spacing-2);
    border: 1px solid var(--color-accent-border);
    border-radius: var(--radius-md);
    background: var(--color-bg-input);
    color: var(--color-text-primary);
    font-size: var(--font-size-sm);
  }
  .comment.resolved {
    opacity: 0.7;
  }
  /* A reply reads like the comment it answers: who and when on top, then
     what they said at full width. */
  .thread-reply {
    margin-top: 10px;
    padding-left: 10px;
    border-left: 2px solid var(--color-divider);
    min-width: 0;
  }
  .avatar.small {
    width: 18px;
    height: 18px;
    font-size: 9px;
  }
  /* Notes the forge writes ("changed this line in version 3 of the diff"). */
  .system-note {
    display: flex;
    align-items: baseline;
    gap: 6px;
    margin-top: 8px;
    padding-left: 12px;
    font-size: var(--font-size-xs);
    color: var(--color-text-muted);
    min-width: 0;
  }
  .system-note .who {
    flex-shrink: 0;
    font-weight: var(--font-weight-medium);
  }
  .system-note :global(.md) {
    flex: 1;
  }
  .system-note .when {
    flex-shrink: 0;
  }
  .thread-actions {
    display: flex;
    align-items: center;
    gap: 14px;
    margin-top: 8px;
  }
  .thread-actions .link {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }
  .comment .reply {
    margin-top: 8px;
  }
  .show-resolved {
    align-self: flex-start;
  }
  .toolbar > .synced {
    flex-shrink: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .synced {
    font-size: var(--font-size-sm);
    color: var(--color-text-muted);
  }
  .link {
    padding: 0;
    background: none;
    border: 0;
    color: var(--color-accent-text, var(--color-accent));
    font-size: var(--font-size-sm);
  }
  .link:hover:not(:disabled) {
    text-decoration: underline;
  }
  .grow {
    flex: 1;
    min-width: 0;
  }
  .group-label {
    margin: 6px 0 6px 2px;
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--color-text-faint);
  }
  .card {
    margin-bottom: 14px;
    border: 1px solid var(--color-border-card);
    border-radius: var(--radius-xl);
    background: var(--color-bg-card);
    overflow: hidden;
  }
  /* A row at the card's rounded corner rounds with it, so the selection tint
     and its accent bar (an inset shadow, which follows the radius) curve
     with the corner instead of being cropped by it. */
  .card > .row:first-child {
    border-top-left-radius: calc(var(--radius-xl) - 1px);
    border-top-right-radius: calc(var(--radius-xl) - 1px);
  }
  .card > .row:last-child {
    border-bottom-left-radius: calc(var(--radius-xl) - 1px);
    border-bottom-right-radius: calc(var(--radius-xl) - 1px);
  }
  .row {
    display: flex;
    flex-direction: column;
    gap: 6px;
    width: 100%;
    min-width: 0;
    /* Never wider than its card, whatever the engine makes of a flex button. */
    overflow: hidden;
    padding: 11px 14px;
    text-align: left;
    transition: background-color var(--duration-state) var(--ease-out);
  }
  .row + .row {
    border-top: 1px solid var(--color-divider);
  }
  .row:hover {
    background: var(--color-bg-row-hover);
  }
  .line1,
  .line2,
  .head-line {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    min-width: 0;
  }
  .head-line {
    flex-wrap: wrap;
  }
  .title {
    flex: 1;
    min-width: 0;
    font-weight: var(--font-weight-semibold);
  }
  /* In a row a long title wraps to a second line rather than being cut off
     (the details panel has it in full). */
  .row .title {
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    overflow: hidden;
    overflow-wrap: anywhere;
  }
  .row .line1 {
    align-items: flex-start;
  }
  .row .line1 > .pill,
  .row .line1 > .when {
    margin-top: 1px;
  }
  /* #, author and branch first; checks, comments and size keep to the right,
     dropping to a line of their own when there isn't room, so the branch
     isn't squeezed to nothing. */
  .row .line2 {
    flex-wrap: wrap;
    row-gap: 4px;
  }
  .row-meta {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    margin-left: auto;
    flex-shrink: 0;
  }
  .when,
  .meta {
    flex-shrink: 0;
    font-size: var(--font-size-sm);
    color: var(--color-text-muted);
  }
  .pill {
    flex-shrink: 0;
    padding: 1px 8px;
    border-radius: 9px;
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
    white-space: nowrap;
  }
  .pill.success {
    background: var(--color-success-subtle);
    color: var(--color-success-text);
  }
  .pill.danger {
    background: var(--color-danger-subtle);
    color: var(--color-danger-text);
  }
  .pill.warning {
    background: var(--color-warning-subtle);
    color: var(--color-warning-text);
  }
  .pill.accent {
    background: var(--color-accent-subtle);
    color: var(--color-text-primary);
  }
  .pill.muted {
    background: var(--color-bg-active);
    color: var(--color-text-secondary);
  }
  .avatar {
    display: inline-grid;
    place-items: center;
    flex-shrink: 0;
    width: 20px;
    height: 20px;
    border-radius: 50%;
    background: var(--color-bg-active);
    color: var(--color-text-secondary);
    font-size: 9px;
    font-weight: var(--font-weight-semibold);
  }
  .branch {
    max-width: 260px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    padding: 1px 7px;
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-sm);
    background: var(--color-bg-control);
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
  }
  .label-tag {
    padding: 1px 7px;
    border-radius: 9px;
    border: 1px solid var(--color-border-strong);
    font-size: var(--font-size-xs);
    color: var(--color-text-secondary);
  }
  .hints {
    display: flex;
    flex-wrap: wrap;
    gap: 18px;
    font-size: var(--font-size-sm);
    color: var(--color-text-muted);
  }
  .hints span {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }
  .needs-account {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: var(--spacing-2);
  }
  .empty {
    margin: 0;
    padding: var(--spacing-4) 0;
    color: var(--color-text-faint);
  }
  .empty.small {
    padding: 4px 0;
    font-size: var(--font-size-sm);
  }

  /* ── Details ── */
  .detail {
    position: relative;
    display: flex;
    flex-direction: column;
    flex-shrink: 0;
    /* Width from the panels store (drag its left edge); the list keeps room. */
    max-width: calc(100% - 320px);
    background: var(--color-bg-secondary);
    border-left: 1px solid var(--color-border);
    transition: width var(--transition-panel);
  }
  .detail.no-anim {
    transition: none;
  }
  .detail-scroll {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    overflow: auto;
  }
  .detail-head {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 18px 20px 14px;
    border-bottom: 1px solid var(--color-border);
  }
  .detail-title {
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-semibold);
  }
  .verdict {
    margin: 14px 20px 0;
    padding: 12px 14px;
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-lg);
    background: var(--color-bg-card);
  }
  .verdict.bad {
    border-color: var(--color-danger-border, var(--color-danger));
  }
  .verdict.ok {
    border-color: var(--color-success-border, var(--color-success));
  }
  .verdict-line {
    font-weight: var(--font-weight-semibold);
  }
  .checklist {
    margin: 8px 0 0;
    padding: 0;
    list-style: none;
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-size: var(--font-size-sm);
  }
  .fine {
    margin: 6px 0 0;
    font-size: var(--font-size-sm);
    color: var(--color-text-muted);
  }
  .branch-text {
    flex: 0 1 auto;
    min-width: 0;
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .checklist li {
    display: flex;
    gap: 8px;
  }
  .mark {
    width: 14px;
    flex-shrink: 0;
    text-align: center;
  }
  .bad > .mark,
  .mark.bad {
    color: var(--color-danger);
  }
  .wait > .mark,
  .mark.wait {
    color: var(--color-warning);
  }
  .ok > .mark,
  .mark.ok {
    color: var(--color-success);
  }
  .label {
    padding: 16px 20px 6px;
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--color-text-faint);
  }
  .list {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 0 20px;
  }
  .check,
  .reviewer {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    font-size: var(--font-size-sm);
  }
  .check.passed {
    color: var(--color-text-secondary);
  }
  .reviewer .grow {
    display: flex;
    flex-direction: column;
  }
  .quote {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--color-text-muted);
  }
  .state {
    font-size: var(--font-size-xs);
    color: var(--color-text-muted);
  }
  .state.ok {
    color: var(--color-success-text);
  }
  .state.bad {
    color: var(--color-danger-text);
  }
  .comment {
    min-width: 0;
    padding: 8px 10px;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-md);
    background: var(--color-bg-card);
  }
  .comment-head {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    font-size: var(--font-size-sm);
  }
  .comment-head .who,
  .comment-head .when {
    flex-shrink: 0;
  }
  /* A long file path gives way first, keeping its end in view (it shrinks,
     unlike other .meta text, so it can't widen the panel). */
  .comment-head .where {
    flex-shrink: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    direction: rtl;
    text-align: left;
  }
  .who {
    font-weight: var(--font-weight-semibold);
  }
  .comment-body {
    margin: 6px 0 0;
    font-size: var(--font-size-sm);
    min-width: 0;
  }
  .reply {
    width: 100%;
    padding: 6px 8px;
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-md);
    background: var(--color-bg-input);
    color: var(--color-text-primary);
    font: inherit;
    font-size: var(--font-size-sm);
    resize: vertical;
  }
  .reply:focus {
    border-color: var(--color-accent-border);
    outline: none;
  }
  /* The comment box sits last in the conversation: room below it before the
     actions. */
  .list > .reply:last-child,
  .list > .reply-row:last-child {
    margin-bottom: 16px;
  }
  .reply-row {
    display: flex;
    justify-content: flex-end;
  }
  .actions {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin-top: auto;
    padding: 14px 20px 18px;
    border-top: 1px solid var(--color-border);
    position: sticky;
    bottom: 0;
    /* No background of its own: it shows whatever is behind the panel (the
       window's, see-through or not), and what scrolls beneath is blurred
       away rather than covered. */
    background: transparent;
    -webkit-backdrop-filter: blur(18px);
    backdrop-filter: blur(18px);
  }
  /* A button too wide to share the row (a narrow panel) drops onto its own
     line at full width rather than wrapping its words. */
  .delete-after {
    display: flex;
    align-items: flex-start;
    gap: var(--spacing-2);
    margin-top: var(--spacing-3);
    font-size: var(--font-size-sm);
  }
  .delete-after input {
    margin-top: 2px;
  }
  .delete-after-note {
    margin-top: var(--spacing-3);
    color: var(--color-text-muted);
    font-size: var(--font-size-sm);
  }
  .merge-row {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .merge-row > :global(*) {
    flex: 1 1 auto;
  }
  .act {
    flex: 1 1 auto;
    white-space: nowrap;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: var(--spacing-2);
    height: 34px;
    padding: 0 10px;
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-md);
    background: var(--color-bg-control);
    color: var(--color-text-primary);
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
  .mono {
    font-family: var(--font-family-mono);
  }
</style>
