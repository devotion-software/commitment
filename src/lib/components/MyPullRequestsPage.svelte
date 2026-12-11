<!--
  My pull requests: your open pull requests across every saved repository,
  with their checks, and the ones waiting for your review. Fills the window
  like the Repos page, with a details panel (⌘I) for the selected one; Enter
  opens it in its repository's Pull requests view.
-->
<script lang="ts">
  import { personName } from '$lib/util/people';
  import { onMount, tick } from 'svelte';
  import { open as openShell } from '@tauri-apps/plugin-shell';
  import type { CiStatus, MyPullRequest, PrDetails, Review } from '$lib/types';
  import * as forge from '$lib/commands/forge';
  import { useMyPrs } from '$lib/stores/myPrs.svelte';
  import { usePanels } from '$lib/stores/panels.svelte';
  import { checksSummary } from '$lib/util/checks';
  import { handleListKeydown } from '$lib/util/listNav';
  import { panelSlide } from '$lib/util/motion';
  import { relTime } from '$lib/util/time';
  import { forgeFromUrl, plural } from '$lib/util/wording';
  import Kbd from '$lib/components/ui/Kbd.svelte';
  import ErrorMessage from '$lib/components/ErrorMessage.svelte';

  let {
    backName = null,
    onBack,
    onOpen,
  }: {
    /** The open repository's name, for "Back to …". */
    backName?: string | null;
    onBack?: () => void;
    /** Open a pull request in its repository. */
    onOpen: (_item: MyPullRequest) => void;
  } = $props();

  const store = useMyPrs();
  const panels = usePanels();

  const items = $derived(store.data?.items ?? []);
  const groups = $derived(
    [
      { id: 'author', label: 'Yours', items: items.filter((i) => i.role === 'author') },
      {
        id: 'reviewer',
        label: 'Waiting for your review',
        items: items.filter((i) => i.role === 'reviewer'),
      },
    ].filter((g) => g.items.length),
  );
  /** Rows in display order, for the arrow keys. */
  const ordered = $derived(groups.flatMap((g) => g.items));
  const keyOf = (i: MyPullRequest) => `${i.repoPath}#${i.pr.number}`;
  const indexOf = $derived(new Map(ordered.map((it, i) => [keyOf(it), i])));

  let selected = $state(0);
  const at = $derived(Math.min(selected, Math.max(0, ordered.length - 1)));
  const current = $derived(ordered[at] ?? null);
  let listEl = $state<HTMLElement>();

  function selectAt(i: number) {
    selected = i;
    listEl?.querySelector<HTMLElement>(`[data-nav-index="${i}"]`)?.focus();
  }

  const since = (iso: string) => {
    const t = Date.parse(iso);
    return Number.isNaN(t) ? '' : relTime(Math.floor(t / 1000));
  };

  function pill(i: MyPullRequest): { label: string; tone: string } {
    if (i.pr.draft || i.pr.state === 'draft') return { label: 'Draft', tone: 'draft' };
    if (i.pr.hasConflicts) return { label: 'Conflicts', tone: 'bad' };
    return { label: 'Open', tone: 'open' };
  }

  function openOnForge(url: string | null | undefined) {
    if (url) void openShell(url).catch(() => {});
  }

  // ── Details of the selected one, fetched once each and kept ──────────────
  type More = { details: PrDetails | null; reviews: Review[]; ci: CiStatus | null };
  let more = $state<Record<string, More | 'loading'>>({});

  $effect(() => {
    const item = current;
    if (!item || !panels.details) return;
    const key = keyOf(item);
    if (more[key]) return;
    more[key] = 'loading';
    void Promise.all([
      forge.getPrDetails(item.repoPath, item.pr.number).catch(() => null),
      forge.getPrReviews(item.repoPath, item.pr.number).catch(() => []),
      item.ci
        ? Promise.resolve(item.ci)
        : forge
            .getCiStatus(item.repoPath, item.pr.headSha ?? item.pr.sourceBranch)
            .catch(() => null),
    ]).then(([details, reviews, ci]) => {
      more[key] = { details, reviews: Array.isArray(reviews) ? reviews : [], ci };
    });
  });

  const extra = $derived.by<More | null>(() => {
    const m = current ? more[keyOf(current)] : undefined;
    return m && m !== 'loading' ? m : null;
  });
  const ci = $derived(extra?.ci ?? current?.ci ?? null);
  const checks = $derived((ci?.checks ?? []).filter((c) => c.status !== 'skipped'));
  const failing = $derived(checks.filter((c) => c.status === 'failure'));
  const running = $derived(checks.filter((c) => c.status === 'pending'));
  const passed = $derived(checks.filter((c) => c.status === 'success'));
  const forgeName = $derived(current ? (forgeFromUrl(current.pr.webUrl) ?? 'the web') : '');

  function reviewWords(state: string): { text: string; tone: string } {
    if (state === 'approved') return { text: 'approved', tone: 'ok' };
    if (state === 'changes_requested') return { text: 'asked for changes', tone: 'bad' };
    return { text: 'commented', tone: 'info' };
  }

  function duration(s: number): string {
    if (s < 60) return `${s}s`;
    if (s < 3600) return `${Math.floor(s / 60)}m ${s % 60}s`;
    return `${Math.floor(s / 3600)}h ${Math.floor((s % 3600) / 60)}m`;
  }

  // ── Keeping up with checks that are still running ──────────────────────────
  /** How often to look again while any check is running. */
  const WATCH_MS = 20_000;
  const anyRunning = $derived(
    running.length > 0 || items.some((i) => checksSummary(i.ci)?.tone === 'wait'),
  );
  $effect(() => {
    if (!anyRunning) return;
    const timer = setInterval(() => void watchTick(), WATCH_MS);
    return () => clearInterval(timer);
  });
  async function watchTick() {
    const item = current;
    await store.load(true);
    // Kept details take the list's fresh checks; the selected one's are
    // fetched again (a pull request you're reviewing has none in the list).
    for (const i of items) {
      const m = more[keyOf(i)];
      if (m && m !== 'loading' && i.ci) m.ci = i.ci;
    }
    if (!item) return;
    const m = more[keyOf(item)];
    if (!m || m === 'loading' || !m.ci?.checks.some((c) => c.status === 'pending')) return;
    const fresh = await forge
      .getCiStatus(item.repoPath, item.pr.headSha ?? item.pr.sourceBranch)
      .catch(() => null);
    if (fresh) m.ci = fresh;
  }

  onMount(async () => {
    await store.load();
    // A refresh may have changed things: details are fetched afresh.
    more = {};
    await tick();
    if (ordered.length) selectAt(Math.min(selected, ordered.length - 1));
  });
</script>

<svelte:window
  onkeydown={(e) => {
    if (
      e.key === 'Escape' &&
      onBack &&
      !e.defaultPrevented &&
      !document.querySelector('[aria-modal]')
    ) {
      e.preventDefault();
      onBack();
    }
  }}
/>

<div class="page motion-rise">
  <div class="main" data-focus-region="my-prs">
    <header class="head">
      <h1>My pull requests</h1>
      {#if store.data}<span class="count">{items.length}</span>{/if}
      <span class="grow"></span>
      {#if store.loading}
        <span class="note">Checking your repositories…</span>
      {:else if store.loadedAt}
        <span class="note">Updated {relTime(store.loadedAt)}</span>
      {/if}
      <button
        class="btn ghost"
        disabled={store.loading}
        onclick={async () => {
          await store.load();
          more = {};
        }}>Refresh</button
      >
      {#if onBack && backName}
        <button class="btn ghost" onclick={onBack}>
          Back to {backName}
          <Kbd single chord="Escape" />
        </button>
      {/if}
    </header>

    {#if store.error}<ErrorMessage message={store.error} />{/if}

    {#if !store.data && store.loading}
      <p class="empty">Looking through your saved repositories for pull requests…</p>
    {:else if store.data && !items.length}
      <p class="empty">
        No open pull requests of yours, and none waiting for your review, in your saved
        repositories.
      </p>
    {:else}
      <div
        class="list"
        role="listbox"
        aria-label="My pull requests"
        tabindex="-1"
        bind:this={listEl}
        onkeydown={(e) =>
          handleListKeydown(e, {
            count: ordered.length,
            index: at,
            select: selectAt,
            activate: (i) => ordered[i] && onOpen(ordered[i]),
          })}
      >
        {#each groups as g (g.id)}
          <div class="group-label" role="presentation">{g.label} · {g.items.length}</div>
          <section class="card" role="presentation">
            {#each g.items as item (keyOf(item))}
              {@const i = indexOf.get(keyOf(item)) ?? -1}
              {@const p = pill(item)}
              {@const cs = checksSummary(item.ci)}
              <div
                class="row"
                role="option"
                aria-selected={at === i}
                data-nav-index={i}
                tabindex={at === i ? 0 : -1}
                onclick={() => (selected = i)}
                ondblclick={() => onOpen(item)}
                onkeydown={() => {}}
              >
                <span class="line1">
                  <span class="pill {p.tone}">{p.label}</span>
                  <span class="title" title={item.pr.title}>{item.pr.title}</span>
                  <span class="when">{since(item.pr.updatedAt)}</span>
                </span>
                <span class="line2">
                  <span class="repo">{item.repoName}</span>
                  <span class="meta">#{item.pr.number}</span>
                  <span class="branch mono" title="{item.pr.sourceBranch} → {item.pr.targetBranch}"
                    >{item.pr.sourceBranch} → {item.pr.targetBranch}</span
                  >
                  <span class="row-meta">
                    {#if cs}
                      <span class="checks {cs.tone}">{cs.text}</span>
                    {:else if item.role === 'author'}
                      <span class="meta">No checks</span>
                    {:else}
                      <span class="meta">by {personName(item.pr.author)}</span>
                    {/if}
                  </span>
                </span>
              </div>
            {/each}
          </section>
        {/each}
      </div>
    {/if}

    {#if store.data?.problems.length}
      <section class="problems">
        <h2>Couldn’t check</h2>
        <ul>
          {#each store.data.problems as pr (pr.repoPath)}
            <li><strong>{pr.repoName}</strong> — {pr.message}</li>
          {/each}
        </ul>
      </section>
    {/if}
  </div>

  {#if panels.details && current}
    {@const pr = current.pr}
    {@const p = pill(current)}
    {@const d = extra?.details ?? null}
    <aside
      class="detail"
      transition:panelSlide
      aria-label="Pull request details"
      data-focus-region="detail"
    >
      <div class="detail-head">
        <div class="head-line">
          <span class="pill {p.tone}">{p.label}</span>
          <span class="meta">{current.repoName} #{pr.number} · by {personName(pr.author)}</span>
        </div>
        <div class="detail-title">{pr.title}</div>
        <div class="head-line">
          <span class="branch mono">{pr.sourceBranch}</span>
          <span class="meta">→</span>
          <span class="branch mono">{pr.targetBranch}</span>
        </div>
        {#if d || pr.labels.length}
          <div class="head-line">
            {#if d?.commits != null}<span class="meta">{plural(d.commits, 'commit')}</span>{/if}
            {#if d?.changedFiles != null}<span class="meta">{plural(d.changedFiles, 'file')}</span
              >{/if}
            {#if d?.additions != null}
              <span class="meta"
                ><span class="add">+{d.additions}</span>
                <span class="del">−{d.deletions ?? 0}</span></span
              >
            {/if}
            {#each pr.labels as l (l)}<span class="label-tag">{l}</span>{/each}
          </div>
        {/if}
      </div>

      <div class="section-label">Checks</div>
      <div class="block">
        {#if !checks.length}
          <p class="quiet">{extra || current.ci ? 'No checks ran.' : 'Loading…'}</p>
        {/if}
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
            {#if c.durationSecs != null}<span class="meta">{duration(c.durationSecs)}</span>{/if}
            {#if c.url}<button class="link" onclick={() => openOnForge(c.url)}>Logs</button>{/if}
          </div>
        {/each}
        {#if passed.length}
          <div class="check">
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
      </div>

      <div class="section-label">Reviews</div>
      <div class="block">
        {#if !extra}
          <p class="quiet">Loading…</p>
        {:else if !extra.reviews.length && !pr.requestedReviewers.length}
          <p class="quiet">No reviews yet.</p>
        {/if}
        {#each extra?.reviews ?? [] as r (r.author + r.submittedAt)}
          {@const w = reviewWords(r.state)}
          <div class="check">
            <span class="mark {w.tone}">{w.tone === 'ok' ? '✓' : w.tone === 'bad' ? '✕' : '·'}</span
            >
            <span class="grow">{personName(r.author)} {w.text}</span>
            <span class="meta">{since(r.submittedAt)}</span>
          </div>
        {/each}
        {#each pr.requestedReviewers as who (who)}
          <div class="check">
            <span class="mark wait">◐</span>
            <span class="grow">{personName(who)} hasn’t reviewed yet</span>
          </div>
        {/each}
      </div>

      {#if pr.body.trim()}
        <div class="section-label">Description</div>
        <div class="block body">{pr.body}</div>
      {/if}

      <div class="actions">
        <button class="act primary" onclick={() => onOpen(current)}>
          <span>Open in {current.repoName}</span><Kbd single chord="Enter" />
        </button>
        {#if pr.webUrl}
          <button class="act" onclick={() => openOnForge(pr.webUrl)}>Open on {forgeName}</button>
        {/if}
      </div>
    </aside>
  {/if}
</div>

<style>
  .page {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
  }
  .main {
    flex: 1;
    min-width: 0;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: var(--spacing-4);
    padding: 22px var(--spacing-8) 18px;
  }
  .head {
    display: flex;
    align-items: baseline;
    gap: var(--spacing-2);
  }
  .head h1 {
    margin: 0;
    font-size: 22px;
    font-weight: var(--font-weight-semibold);
  }
  .count,
  .note {
    font-size: var(--font-size-sm);
    color: var(--color-text-muted);
  }
  .grow {
    flex: 1;
    min-width: 0;
  }

  /* The Repos page's buttons. */
  .btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: var(--control-height);
    padding: 0 12px;
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-md);
    background: var(--color-bg-control);
    color: var(--color-text-primary);
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
    white-space: nowrap;
    transition:
      background-color var(--duration-state) var(--ease-out),
      transform var(--duration-state) var(--ease-out);
  }
  .btn:hover:not(:disabled) {
    background: var(--color-bg-hover);
  }
  .btn:active:not(:disabled) {
    transform: scale(0.97);
  }
  .btn:disabled {
    opacity: 0.5;
  }
  .btn.ghost {
    border-color: transparent;
    background: transparent;
    color: var(--color-text-secondary);
  }
  .btn.ghost:hover:not(:disabled) {
    background: var(--color-bg-hover);
  }

  .empty {
    margin: var(--spacing-8) auto;
    max-width: 420px;
    text-align: center;
    color: var(--color-text-muted);
  }

  .list {
    display: flex;
    flex-direction: column;
    gap: var(--spacing-2);
    outline: none;
  }
  .group-label,
  .section-label {
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
    color: var(--color-text-tertiary);
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }
  .group-label {
    margin-top: var(--spacing-2);
  }
  .card {
    display: flex;
    flex-direction: column;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-lg);
    background: var(--color-bg-card);
    overflow: hidden;
  }
  .row {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: var(--spacing-2) var(--spacing-3);
    cursor: default;
    text-align: left;
    min-width: 0;
    /* Never wider than its card. */
    overflow: hidden;
  }
  .row + .row {
    border-top: 1px solid var(--color-border);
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
    font-weight: var(--font-weight-medium);
  }
  /* A long title wraps to a second line rather than being cut off. */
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
  /* Checks keep to the right, dropping to a line of their own when there
     isn't room, so the branch isn't squeezed to nothing. */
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
  .line2 {
    font-size: var(--font-size-sm);
  }
  .repo {
    flex-shrink: 0;
    font-weight: var(--font-weight-semibold);
  }
  .branch {
    flex: 0 1 auto;
    min-width: 0;
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--color-text-secondary);
  }
  .pill {
    flex-shrink: 0;
    padding: 1px 8px;
    border-radius: 9px;
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
  }
  .pill.open {
    background: var(--color-success-subtle);
    color: var(--color-success-text);
  }
  .pill.draft {
    background: var(--color-bg-active);
    color: var(--color-text-secondary);
  }
  .pill.bad {
    background: var(--color-danger-subtle);
    color: var(--color-danger-text);
  }
  .checks {
    flex-shrink: 0;
  }
  .checks.ok {
    color: var(--color-success-text);
  }
  .checks.bad {
    color: var(--color-danger-text);
  }
  .checks.wait {
    color: var(--color-warning-text);
  }

  .problems h2 {
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-semibold);
    color: var(--color-text-secondary);
  }
  .problems ul {
    margin: var(--spacing-1) 0 0;
    padding-left: var(--spacing-4);
    font-size: var(--font-size-sm);
    color: var(--color-text-muted);
  }

  /* Details: as in a repository's Pull requests view. */
  .detail {
    display: flex;
    flex-direction: column;
    flex-shrink: 0;
    width: 420px;
    max-width: 45%;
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
  .label-tag {
    padding: 0 6px;
    border-radius: var(--radius-sm);
    background: var(--color-bg-active);
    font-size: var(--font-size-xs);
    color: var(--color-text-secondary);
  }
  .add {
    color: var(--color-success-text);
  }
  .del {
    color: var(--color-danger-text);
  }
  .section-label {
    padding: 16px 20px 6px;
  }
  .block {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 0 20px;
    font-size: var(--font-size-sm);
  }
  .quiet {
    margin: 0;
    color: var(--color-text-muted);
  }
  .check {
    display: flex;
    align-items: baseline;
    gap: var(--spacing-2);
  }
  .check-text {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .quote {
    color: var(--color-text-muted);
    font-size: var(--font-size-xs);
  }
  .mark {
    flex-shrink: 0;
    width: 12px;
    text-align: center;
  }
  .mark.ok {
    color: var(--color-success-text);
  }
  .mark.bad {
    color: var(--color-danger-text);
  }
  .mark.wait {
    color: var(--color-warning-text);
  }
  .mark.info {
    color: var(--color-text-muted);
  }
  .link {
    flex-shrink: 0;
    color: var(--color-accent);
    font-size: var(--font-size-sm);
  }
  .link:hover {
    text-decoration: underline;
  }
  .body {
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    color: var(--color-text-secondary);
    max-height: 240px;
    overflow: auto;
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
    background: transparent;
    -webkit-backdrop-filter: blur(18px);
    backdrop-filter: blur(18px);
  }
  .act {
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
  .act:hover {
    background: var(--color-bg-hover);
  }
  .act:active {
    transform: scale(0.97);
  }
  .act.primary {
    border-color: var(--color-accent);
    background: var(--color-accent);
    color: var(--color-text-on-accent);
  }
  .act.primary:hover {
    background: var(--color-accent-hover);
  }
</style>
