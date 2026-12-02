<!--
  PullRequestsView — the Pull requests screen (SPEC §7): open pull requests
  grouped into yours, waiting for your review and the rest, each with a status
  pill; the selected one's details panel (⌘I) leads with a verdict and a
  checklist of what stands between it and merging, then checks, reviewers and
  conversations, with Merge / Check out / Open on the forge at the foot.
-->
<script lang="ts">
  import type { RepoStore } from '$lib/stores/repo.svelte';
  import type { MergeMethod, PullRequest } from '$lib/types';
  import { usePanels } from '$lib/stores/panels.svelte';
  import { useAccounts } from '$lib/stores/accounts.svelte';
  import { useToast } from '$lib/stores/toast.svelte';
  import ActionButton from '$lib/components/ui/ActionButton.svelte';
  import Kbd from '$lib/components/ui/Kbd.svelte';
  import { handleListKeydown, mayGrabFocus } from '$lib/util/listNav';
  import { forgeFromUrl, newPullRequestUrl, plural } from '$lib/util/wording';
  import { relTime } from '$lib/util/time';
  import { openExternal } from '$lib/util/os';
  import { onMount, tick, untrack } from 'svelte';

  let { repo }: { repo: RepoStore } = $props();

  const panels = usePanels();
  const accounts = useAccounts();
  const toast = useToast();

  onMount(() => {
    void accounts.load();
    if (repo.hasForge && !repo.prLoaded && !repo.prLoading) void repo.loadPullRequests();
  });

  const origin = $derived(repo.remotes.find((r) => r.name === 'origin') ?? repo.remotes[0] ?? null);
  const forge = $derived((origin && forgeFromUrl(origin.url)) ?? 'the forge');
  const mine = $derived(new Set(accounts.accounts.map((a) => a.username.toLowerCase())));
  const isMine = (who: string) => mine.has(who.toLowerCase());

  // ── Groups ─────────────────────────────────────────────────────────────────
  const prs = $derived(repo.pullRequests);
  const groups = $derived.by(() => {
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

  // ── Selection ──────────────────────────────────────────────────────────────
  let selectedNumber = $state<number | null>(null);
  const selected = $derived(ordered.find((p) => p.number === selectedNumber) ?? null);
  const selectedIndex = $derived(ordered.findIndex((p) => p.number === selectedNumber));
  $effect(() => {
    const list = ordered;
    if (!list.length || list.some((p) => p.number === selectedNumber)) return;
    untrack(() => (selectedNumber = list[0].number));
  });
  // Load the selected PR's details (reviews, checks, comments).
  $effect(() => {
    const pr = selected;
    if (!pr) return;
    untrack(() => {
      if (repo.selectedPr?.number !== pr.number) void repo.selectPr(pr);
    });
  });
  /** Details for the selected PR, once they've arrived. */
  const loaded = $derived(
    selected && repo.selectedPr?.number === selected.number && !repo.prDiffLoading,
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
  function onListKeydown(e: KeyboardEvent) {
    if (e.key.toLowerCase() === 'r' && !e.metaKey && !e.ctrlKey && !e.altKey && selected) {
      e.preventDefault();
      replyEl?.focus();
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
  type Item = { tone: 'bad' | 'wait' | 'ok'; text: string };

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

  const ci = $derived(loaded ? repo.prCiStatus : null);
  const checks = $derived(ci?.checks ?? []);
  const failing = $derived(checks.filter((c) => c.status === 'failure'));
  const running = $derived(checks.filter((c) => c.status === 'pending'));
  const passed = $derived(checks.filter((c) => c.status === 'success'));
  const reviews = $derived(loaded ? repo.prReviews : []);

  /** What stands between the selected PR and merging. */
  const checklist = $derived.by((): Item[] => {
    const pr = selected;
    if (!pr || !loaded) return [];
    const out: Item[] = [];
    if (pr.draft) out.push({ tone: 'bad', text: "It's still a draft" });
    for (const r of reviews.filter((r) => r.state === 'changes_requested'))
      out.push({ tone: 'bad', text: `${r.author} asked for changes` });
    for (const c of failing) out.push({ tone: 'bad', text: `${c.name} is failing` });
    if (pr.hasConflicts === true)
      out.push({ tone: 'bad', text: `Conflicts with ${pr.targetBranch}` });
    if (running.length)
      out.push({
        tone: 'wait',
        text: `${plural(running.length, 'check')} still running`,
      });
    const reviewed = new Set(reviews.map((r) => r.author));
    for (const who of pr.requestedReviewers.filter((w) => !reviewed.has(w)))
      out.push({ tone: 'wait', text: `Waiting for a review from ${who}` });
    for (const r of reviews.filter((r) => r.state === 'approved'))
      out.push({ tone: 'ok', text: `Approved by ${r.author}` });
    if (checks.length && !failing.length && !running.length)
      out.push({ tone: 'ok', text: 'All checks passed' });
    if (pr.hasConflicts === false)
      out.push({ tone: 'ok', text: `No conflicts with ${pr.targetBranch}` });
    return out;
  });
  const toFix = $derived(checklist.filter((i) => i.tone === 'bad').length);
  const waiting = $derived(checklist.filter((i) => i.tone === 'wait').length);
  const mergeable = $derived(!!loaded && !toFix && !waiting);
  const verdict = $derived(
    !loaded
      ? 'Checking…'
      : toFix
        ? `Can't merge yet: ${plural(toFix, 'thing')} to fix`
        : waiting
          ? `Almost there: waiting on ${plural(waiting, 'thing')}`
          : 'Ready to merge',
  );

  /** The status pill: what's most worth knowing about a PR. */
  function pill(pr: PullRequest): { label: string; tone: Tone } {
    if (pr.draft) return { label: 'Draft', tone: 'muted' };
    if (pr.hasConflicts) return { label: 'Has conflicts', tone: 'danger' };
    if (pr.number === selected?.number && loaded) {
      if (reviews.some((r) => r.state === 'changes_requested'))
        return { label: 'Changes requested', tone: 'danger' };
      if (failing.length) return { label: 'Checks failing', tone: 'danger' };
      if (running.length) return { label: 'Checks running', tone: 'warning' };
      if (mergeable) return { label: 'Ready to merge', tone: 'success' };
    }
    if (pr.requestedReviewers.length) return { label: 'Needs review', tone: 'accent' };
    return { label: 'Open', tone: 'muted' };
  }

  // ── Actions ────────────────────────────────────────────────────────────────
  const METHODS: { id: MergeMethod; label: string }[] = [
    { id: 'squash', label: 'Squash and merge' },
    { id: 'merge', label: 'Merge' },
    { id: 'rebase', label: 'Rebase and merge' },
  ];
  let method = $state<MergeMethod>('squash');
  const methodLabel = $derived(METHODS.find((m) => m.id === method)?.label ?? 'Merge');

  async function merge() {
    const pr = selected;
    if (!pr || !mergeable) return;
    await repo.mergePr(method);
    if (!repo.error) toast.addToast(`Merged #${pr.number}.`, 'success', 2500);
  }

  async function checkOut(pr: PullRequest | null) {
    if (!pr) return;
    try {
      const local = await repo.checkoutPr(pr);
      toast.addToast(`Switched to ${local}.`, 'success', 2500);
    } catch {
      // Shown by the store.
    }
  }

  function newPullRequest() {
    const branch = repo.status?.branch;
    const url = origin && branch && newPullRequestUrl(origin.url, branch, 'main');
    if (url) void openExternal(url);
    else toast.addToast(`Couldn't work out where to open a pull request.`, 'info');
  }

  let reply = $state('');
  async function sendReply() {
    const body = reply.trim();
    if (!body) return;
    try {
      await repo.postPrComment(body);
      reply = '';
    } catch {
      // Kept so it can be retried; the error shows from the store.
    }
  }
</script>

<div class="prs">
  <div class="main-col" data-focus-region="sidebar">
    <div class="column">
      <div class="toolbar">
        <span class="chip on" aria-current="true">Open · {prs.length}</span>
        <span class="synced">
          {#if repo.prLoading}
            Syncing with {forge}…
          {:else if repo.prSyncedAt}
            Synced with {forge} {relTime(repo.prSyncedAt)}
          {/if}
        </span>
        <button
          class="link"
          disabled={repo.prLoading}
          onclick={() => repo.loadPullRequests()}
          title="Fetch the list again">Refresh</button
        >
        <span class="grow"></span>
        <ActionButton size="md" onclick={newPullRequest}>New pull request</ActionButton>
      </div>

      {#if !repo.prLoaded}
        <p class="empty">Loading pull requests…</p>
      {:else if !prs.length}
        <p class="empty">No open pull requests.</p>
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
                {@const i = ordered.indexOf(pr)}
                {@const p = pill(pr)}
                <button
                  class="row"
                  role="option"
                  aria-selected={selectedNumber === pr.number}
                  data-nav-index={i}
                  tabindex={selectedNumber === pr.number || (selectedIndex < 0 && i === 0) ? 0 : -1}
                  onclick={() => (selectedNumber = pr.number)}
                  ondblclick={() => checkOut(pr)}
                >
                  <span class="line1">
                    <span class="pill {p.tone}">{p.label}</span>
                    <span class="title">{pr.title}</span>
                    <span class="when">{when(pr.updatedAt)}</span>
                  </span>
                  <span class="line2">
                    <span class="meta">#{pr.number}</span>
                    <span class="avatar" title={pr.author}>{initials(pr.author)}</span>
                    <span class="branch mono">{pr.sourceBranch}</span>
                    {#if pr.commentCount}
                      <span
                        class="meta"
                        aria-label={plural(pr.commentCount, 'comment')}
                        title={plural(pr.commentCount, 'comment')}>💬 {pr.commentCount}</span
                      >
                    {/if}
                    {#each pr.labels as l (l)}<span class="label-tag">{l}</span>{/each}
                  </span>
                </button>
              {/each}
            </section>
          {/each}
        </div>
        <div class="hints">
          <span><Kbd single chord="ArrowUp" /> <Kbd single chord="ArrowDown" /> Pick one</span>
          <span><Kbd single chord="Enter" /> Check out</span>
          <span><Kbd single chord="r" /> Reply</span>
        </div>
      {/if}
    </div>
  </div>

  {#if panels.details && selected}
    {@const pr = selected}
    {@const p = pill(pr)}
    <aside class="detail motion-slide" aria-label="Pull request details" data-focus-region="detail">
      <div class="detail-head">
        <div class="head-line">
          <span class="pill {p.tone}">{p.label}</span>
          <span class="meta">#{pr.number} · opened {when(pr.createdAt)} by {pr.author}</span>
        </div>
        <div class="detail-title">{pr.title}</div>
        <div class="head-line">
          <span class="branch mono">{pr.sourceBranch}</span>
          <span class="meta">→</span>
          <span class="branch mono">{pr.targetBranch}</span>
          {#if loaded && repo.prDiffs.length}
            <span class="meta">{plural(repo.prDiffs.length, 'file')}</span>
          {/if}
          {#each pr.labels as l (l)}<span class="label-tag">{l}</span>{/each}
        </div>
      </div>

      <div class="verdict" class:ok={mergeable} class:bad={!!toFix}>
        <div class="verdict-line">{verdict}</div>
        {#if checklist.length}
          <ul class="checklist">
            {#each checklist as item (item.text)}
              <li class={item.tone}>
                <span class="mark" aria-hidden="true"
                  >{item.tone === 'bad' ? '✕' : item.tone === 'wait' ? '◐' : '✓'}</span
                >
                {item.text}
              </li>
            {/each}
          </ul>
        {/if}
      </div>

      {#if checks.length}
        <div class="label">Checks</div>
        <div class="list">
          {#each [...failing, ...running] as c (c.name)}
            <div class="check">
              <span class="mark {c.status === 'failure' ? 'bad' : 'wait'}"
                >{c.status === 'failure' ? '✕' : '◐'}</span
              >
              <span class="grow">{c.name}</span>
              <span class="meta">{c.status === 'failure' ? 'failing' : 'running'}</span>
              {#if c.url}
                <button class="link" onclick={() => openExternal(c.url ?? '')}>Logs</button>
              {/if}
            </div>
          {/each}
          {#if passed.length}
            <div class="check passed">
              <span class="mark ok">✓</span>
              <span class="grow"
                >{failing.length || running.length ? '+ ' : ''}{plural(passed.length, 'check')} passed:
                {passed.map((c) => c.name).join(', ')}</span
              >
            </div>
          {/if}
        </div>
      {/if}

      {#if loaded && (reviews.length || pr.requestedReviewers.length)}
        <div class="label">Reviewers</div>
        <div class="list">
          {#each reviews as r (r.author)}
            <div class="reviewer">
              <span class="avatar">{initials(r.author)}</span>
              <span class="grow">
                <span>{r.author}</span>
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
              <span class="meta">{when(r.submittedAt)}</span>
            </div>
          {/each}
          {#each pr.requestedReviewers.filter((w) => !reviews.some((r) => r.author === w)) as who (who)}
            <div class="reviewer">
              <span class="avatar">{initials(who)}</span>
              <span class="grow">{who}</span>
              <span class="state">Not reviewed yet</span>
            </div>
          {/each}
        </div>
      {/if}

      <div class="label">
        Conversation{loaded && repo.prComments.length ? ` · ${repo.prComments.length}` : ''}
      </div>
      <div class="list">
        {#if !loaded}
          <p class="empty small">Loading…</p>
        {:else if !repo.prComments.length}
          <p class="empty small">No comments yet.</p>
        {/if}
        {#each loaded ? repo.prComments : [] as c (c.id)}
          <div class="comment">
            <div class="comment-head">
              <span class="avatar">{initials(c.author)}</span>
              <span class="who">{c.author}</span>
              {#if c.path}<span class="mono meta">{c.path}{c.line ? `:${c.line}` : ''}</span>{/if}
              <span class="grow"></span>
              <span class="meta">{when(c.createdAt)}</span>
            </div>
            <p class="comment-body selectable">{c.body}</p>
          </div>
        {/each}
        <textarea
          bind:this={replyEl}
          bind:value={reply}
          class="reply"
          rows="2"
          placeholder="Reply…"
          aria-label="Reply"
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
        <div class="merge-row">
          <select class="method" aria-label="How to merge" bind:value={method}>
            {#each METHODS as m (m.id)}<option value={m.id}>{m.label}</option>{/each}
          </select>
          <button
            class="act primary"
            disabled={!mergeable || repo.busy}
            title={mergeable ? '' : verdict}
            onclick={merge}>{mergeable ? methodLabel : 'Merge (blocked)'}</button
          >
        </div>
        <div class="merge-row">
          <button class="act" disabled={repo.busy} onclick={() => checkOut(pr)}>
            <span>Check out</span><Kbd single chord="Enter" />
          </button>
          <button class="act" onclick={() => openExternal(pr.webUrl)}>Open on {forge}</button>
        </div>
      </div>
    </aside>
  {/if}
</div>

<style>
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
    gap: var(--spacing-3);
    min-width: 0;
  }
  .toolbar > :global(*) {
    flex-shrink: 0;
  }
  .chip {
    display: inline-flex;
    align-items: center;
    height: var(--control-height-sm);
    padding: 0 var(--spacing-3);
    border: 1px solid var(--color-accent-border);
    border-radius: 999px;
    background: var(--color-accent-subtle);
    font-size: var(--font-size-sm);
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
  .row {
    display: flex;
    flex-direction: column;
    gap: 6px;
    width: 100%;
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
  .line2,
  .head-line {
    flex-wrap: wrap;
  }
  .title {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: var(--font-weight-semibold);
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
    display: flex;
    flex-direction: column;
    flex-shrink: 0;
    width: 470px;
    max-width: 50%;
    overflow: auto;
    background: var(--color-bg-secondary);
    border-left: 1px solid var(--color-border);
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
    padding: 8px 10px;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-md);
    background: var(--color-bg-card);
  }
  .comment-head {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: var(--font-size-sm);
  }
  .who {
    font-weight: var(--font-weight-semibold);
  }
  .comment-body {
    margin: 6px 0 0;
    font-size: var(--font-size-sm);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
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
    background:
      linear-gradient(var(--color-bg-secondary), var(--color-bg-secondary)), var(--color-bg-opaque);
  }
  .merge-row {
    display: flex;
    gap: 6px;
  }
  .method {
    height: 34px;
    padding: 0 6px;
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-md);
    background: var(--color-bg-control);
    color: var(--color-text-primary);
    font-size: var(--font-size-sm);
  }
  .act {
    flex: 1;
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
