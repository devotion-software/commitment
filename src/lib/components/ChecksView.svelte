<!--
  ChecksView — the Checks screen: recent GitHub Actions runs or GitLab
  pipelines, for this branch or all of them, refreshed while any is running.
  The selected run's details panel (⌘I) lists its jobs and their steps, with
  Re-run failed / Re-run all and Open on the forge; a job's log opens there
  too, scrolled to its first error.
-->
<script lang="ts">
  import { describeError } from '$lib/errors';
  import { radioGroups } from '$lib/actions/radioGroups';
  import { onMount, tick, untrack } from 'svelte';
  import { panelSlide } from '$lib/util/motion';
  import type { RepoStore } from '$lib/stores/repo.svelte';
  import type { AppError, CiJob, CiRun, CiRunStatus } from '$lib/types';
  import { listCiRuns, listCiJobs, getCiJobLog, rerunCiRun } from '$lib/commands/forge';
  import { usePanels } from '$lib/stores/panels.svelte';
  import PanelResizer from '$lib/components/ui/PanelResizer.svelte';
  import { useAccounts } from '$lib/stores/accounts.svelte';
  import { useToast } from '$lib/stores/toast.svelte';
  import ActionButton from '$lib/components/ui/ActionButton.svelte';
  import Kbd from '$lib/components/ui/Kbd.svelte';
  import { handleListKeydown, mayGrabFocus } from '$lib/util/listNav';
  import { forgeFromUrl } from '$lib/util/wording';
  import { relTime, timeTip } from '$lib/util/time';
  import { copyText, openExternal } from '$lib/util/os';

  let {
    repo,
    onManageAccounts,
  }: {
    repo: RepoStore;
    /** Open Settings › Accounts (to link the forge account CI needs). */
    onManageAccounts?: () => void;
  } = $props();

  const panels = usePanels();
  const accounts = useAccounts();
  const toast = useToast();

  const forge = $derived.by(() => {
    const origin = repo.remotes.find((r) => r.name === 'origin') ?? repo.remotes[0];
    return (origin && forgeFromUrl(origin.url)) ?? 'the forge';
  });
  const isGitLab = $derived(forge === 'GitLab');

  // ── Runs ───────────────────────────────────────────────────────────────────
  const branch = $derived(repo.status?.branch ?? null);
  let scope = $state<'branch' | 'all'>('branch');
  /** The branch filter in effect: none when detached or "All branches". */
  const filter = $derived(scope === 'branch' ? branch : null);

  let runs = $state<CiRun[] | null>(null);
  let loading = $state(false);
  let error = $state<AppError | null>(null);
  let syncedAt = $state<number | null>(null);
  /** Bumped per load, so a slow answer for an old filter is dropped. */
  let generation = 0;

  async function load(quiet = false) {
    const gen = ++generation;
    const f = filter;
    if (!quiet) loading = true;
    try {
      const list = await listCiRuns(repo.path, f);
      if (gen !== generation) return;
      runs = list;
      error = null;
      syncedAt = Math.floor(Date.now() / 1000);
    } catch (e) {
      if (gen !== generation) return;
      error = e as AppError;
      runs = null;
    } finally {
      if (gen === generation) loading = false;
    }
  }

  const needsAccount = $derived(error?.code === 'NO_ACCOUNT' || error?.code === 'NO_TOKEN');

  onMount(() => {
    void accounts.load();
  });

  // Load on open and whenever the filter changes.
  $effect(() => {
    void filter;
    untrack(() => {
      runs = null;
      void load();
    });
  });

  // Linking an account makes the runs fetchable: try again.
  $effect(() => {
    void accounts.accounts.length;
    if (untrack(() => needsAccount && !loading)) void load();
  });

  const active = (s: CiRunStatus) => s === 'running' || s === 'pending';
  const anyActive = $derived(!!runs?.some((r) => active(r.status)));

  // Keep watching while something is running.
  $effect(() => {
    if (!anyActive) return;
    const timer = setInterval(() => {
      void load(true);
      if (selected && active(selected.status)) void loadJobs(selected, true);
    }, 15_000);
    return () => clearInterval(timer);
  });

  // ── Selection ──────────────────────────────────────────────────────────────
  let selectedId = $state<string | null>(null);
  const list = $derived(runs ?? []);
  const selected = $derived(list.find((r) => r.id === selectedId) ?? null);
  const selectedIndex = $derived(list.findIndex((r) => r.id === selectedId));
  $effect(() => {
    const l = list;
    if (!l.length || l.some((r) => r.id === selectedId)) return;
    untrack(() => (selectedId = l[0].id));
  });

  let listEl = $state<HTMLElement>();
  function selectAt(i: number) {
    const r = list[i];
    if (!r) return;
    selectedId = r.id;
    listEl?.querySelector<HTMLElement>(`[data-nav-index="${i}"]`)?.focus();
  }
  let grabbed = false;
  $effect(() => {
    if (grabbed || !list.length) return;
    grabbed = true;
    if (mayGrabFocus()) void tick().then(() => selectAt(Math.max(0, selectedIndex)));
  });

  function onListKeydown(e: KeyboardEvent) {
    handleListKeydown(e, {
      count: list.length,
      index: selectedIndex,
      select: selectAt,
      activate: (i) => {
        selectAt(i);
        if (!panels.details) panels.toggleDetails();
      },
    });
  }

  // ── Jobs and logs ──────────────────────────────────────────────────────────
  let jobs = $state<CiJob[] | null>(null);
  let jobsError = $state<string | null>(null);
  let jobsFor = $state<string | null>(null);

  /** Refresh: the runs, the selected run's jobs and the open log. */
  async function refreshAll() {
    const run = selected;
    const open = log?.job;
    await Promise.all([load(), run && panels.details ? loadJobs(run, true) : null]);
    if (open && log?.job.id === open.id) {
      const job = jobs?.find((j) => j.id === open.id) ?? open;
      await openLog(job);
    }
  }

  async function loadJobs(run: CiRun, quiet = false) {
    if (!quiet) {
      jobs = null;
      jobsError = null;
    }
    jobsFor = run.id;
    try {
      const j = await listCiJobs(repo.path, run.id);
      if (jobsFor === run.id) jobs = j;
    } catch (e) {
      if (jobsFor === run.id) jobsError = describeError(e).message;
    }
  }

  $effect(() => {
    const r = selected;
    if (!r || !panels.details) return;
    untrack(() => {
      if (jobsFor !== r.id) {
        log = null;
        void loadJobs(r);
      }
    });
  });

  let log = $state<{ job: CiJob; text: string | null; error: string | null } | null>(null);
  let logEl = $state<HTMLElement>();

  async function openLog(job: CiJob) {
    log = { job, text: null, error: null };
    let text: string;
    try {
      text = await getCiJobLog(repo.path, job.id);
    } catch (e) {
      if (log?.job.id === job.id) log = { job, text: null, error: describeError(e).message };
      return;
    }
    if (log?.job.id !== job.id) return;
    log = { job, text, error: null };
    await tick();
    jumpToError();
  }

  const ERROR_LINE = /##\[error\]|\berror\b|\bfailed\b|\bFAIL(ED)?\b|panicked at|Traceback/i;
  const logLines = $derived(log?.text ? log.text.split('\n') : []);
  const errorLines = $derived(logLines.flatMap((l, i) => (ERROR_LINE.test(l) ? [i] : [])));

  function jumpToError() {
    const first = errorLines[0];
    if (first === undefined) {
      if (logEl) logEl.scrollTop = logEl.scrollHeight;
      return;
    }
    logEl
      ?.querySelector<HTMLElement>(`[data-line="${first}"]`)
      ?.scrollIntoView?.({ block: 'center' });
  }

  let rerunning = $state(false);
  async function rerun(run: CiRun, failedOnly: boolean) {
    rerunning = true;
    try {
      await rerunCiRun(repo.path, run.id, failedOnly);
      toast.addToast(
        failedOnly ? 'Re-running the failed jobs.' : `Re-running ${label(run)}.`,
        'success',
        2500,
      );
      await load(true);
      if (selected) void loadJobs(selected, true);
    } catch (e) {
      toast.error(e, {
        prefix: `Couldn't re-run ${label(run)}`,
        retry: () => rerun(run, failedOnly),
      });
    } finally {
      rerunning = false;
    }
  }

  // ── Words ──────────────────────────────────────────────────────────────────
  type Tone = 'success' | 'danger' | 'warning' | 'muted' | 'accent';
  const STATUS: Record<CiRunStatus, { label: string; tone: Tone; mark: string }> = {
    success: { label: 'Passed', tone: 'success', mark: '✓' },
    failure: { label: 'Failed', tone: 'danger', mark: '✕' },
    running: { label: 'Running', tone: 'warning', mark: '◐' },
    pending: { label: 'Queued', tone: 'muted', mark: '○' },
    cancelled: { label: 'Cancelled', tone: 'muted', mark: '⊘' },
    skipped: { label: 'Skipped', tone: 'muted', mark: '–' },
  };
  const label = (r: CiRun) => (r.number != null ? `${r.name} #${r.number}` : r.name);
  const when = (iso: string) => {
    const t = Date.parse(iso);
    return isNaN(t) ? '' : relTime(Math.floor(t / 1000));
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
  const failedJobs = $derived((jobs ?? []).filter((j) => j.status === 'failure'));
  /** Jobs grouped by GitLab stage (one unnamed group on GitHub). */
  const stages = $derived.by(() => {
    const out: { stage: string | null; jobs: CiJob[] }[] = [];
    for (const j of jobs ?? []) {
      const last = out[out.length - 1];
      if (last && last.stage === j.stage) last.jobs.push(j);
      else out.push({ stage: j.stage, jobs: [j] });
    }
    return out;
  });
</script>

<div class="checks-view">
  <div class="main-col" data-focus-region="checks">
    <div class="column">
      <div class="toolbar">
        <div class="chips" role="radiogroup" aria-label="Show" data-scope-chips use:radioGroups>
          <button
            class="chip"
            class:on={scope === 'branch'}
            role="radio"
            aria-checked={scope === 'branch'}
            disabled={!branch}
            onclick={() => (scope = 'branch')}
            >This branch{#if branch}&nbsp;<span class="mono">({branch})</span>{/if}</button
          >
          <button
            class="chip"
            class:on={scope === 'all' || !branch}
            role="radio"
            aria-checked={scope === 'all' || !branch}
            onclick={() => (scope = 'all')}>All branches</button
          >
        </div>
        <span class="synced">
          {#if loading}
            Syncing with {forge}…
          {:else if syncedAt}
            Synced with {forge} {relTime(syncedAt)}{anyActive ? ' · watching' : ''}
          {/if}
        </span>
        <ActionButton
          size="md"
          disabled={loading}
          onclick={refreshAll}
          title="Fetch the runs, jobs and log again">Refresh</ActionButton
        >
      </div>

      {#if needsAccount}
        <div class="needs-account">
          <p class="empty">Link your {forge} account to see this repository's checks.</p>
          {#if onManageAccounts}
            <ActionButton size="md" variant="primary" onclick={onManageAccounts}
              >Link an account…</ActionButton
            >
          {/if}
        </div>
      {:else if error}
        <p class="empty" role="alert">{describeError(error).message}</p>
      {:else if runs === null}
        <p class="empty">Loading checks…</p>
      {:else if !runs.length}
        <p class="empty">
          {filter
            ? `No ${isGitLab ? 'pipelines' : 'workflow runs'} on ${filter} yet.`
            : `No ${isGitLab ? 'pipelines' : 'workflow runs'} yet.`}
        </p>
      {:else}
        <div
          role="listbox"
          aria-label={isGitLab ? 'Pipelines' : 'Workflow runs'}
          bind:this={listEl}
          tabindex="-1"
          onkeydown={onListKeydown}
        >
          <section class="card" role="presentation">
            {#each runs as run, i (run.id)}
              {@const s = STATUS[run.status]}
              <button
                class="row"
                role="option"
                aria-selected={selectedId === run.id}
                data-nav-index={i}
                tabindex={selectedId === run.id || (selectedIndex < 0 && i === 0) ? 0 : -1}
                onclick={() => (selectedId = run.id)}
                ondblclick={() => {
                  selectedId = run.id;
                  if (!panels.details) panels.toggleDetails();
                }}
              >
                <span class="line1">
                  <span class="pill {s.tone}">{s.label}</span>
                  <span class="title">{run.title || label(run)}</span>
                  <span class="when" title={whenTip(run.createdAt)}>{when(run.createdAt)}</span>
                </span>
                <span class="line2">
                  <span class="meta">{label(run)}</span>
                  {#if run.branch}<span class="branch mono">{run.branch}</span>{/if}
                  <span class="meta mono">{run.sha.slice(0, 7)}</span>
                  {#if run.event}<span class="meta">{run.event.replace(/_/g, ' ')}</span>{/if}
                  {#if run.actor}<span class="meta">by {run.actor}</span>{/if}
                  {#if run.durationSecs != null && !active(run.status)}
                    <span class="meta">{duration(run.durationSecs)}</span>
                  {/if}
                </span>
              </button>
            {/each}
          </section>
        </div>
        <div class="hints">
          <span><Kbd single chord="ArrowUp" /> <Kbd single chord="ArrowDown" /> Pick one</span>
          <span><Kbd single chord="Enter" /> Jobs and logs</span>
        </div>
      {/if}
    </div>
  </div>

  {#if panels.details && selected}
    {@const run = selected}
    {@const s = STATUS[run.status]}
    <aside
      class="detail"
      transition:panelSlide
      class:no-anim={panels.dragging}
      style:width="{panels.widths.checks}px"
      aria-label="Run details"
      data-focus-region="detail"
    >
      <PanelResizer panel="checks" edge="left" label="Resize run details" />
      <div class="detail-scroll">
        <div class="detail-head">
          <div class="head-line">
            <span class="pill {s.tone}">{s.label}</span>
            <span class="meta">{label(run)} · {when(run.createdAt)}</span>
          </div>
          <div class="detail-title">{run.title || label(run)}</div>
          <div class="head-line">
            {#if run.branch}<span class="branch mono">{run.branch}</span>{/if}
            <span class="meta mono">{run.sha.slice(0, 7)}</span>
            {#if run.durationSecs != null}<span class="meta">{duration(run.durationSecs)}</span
              >{/if}
          </div>
          <div class="head-actions">
            {#if run.status === 'failure' || run.status === 'cancelled'}
              <ActionButton
                size="md"
                variant="primary"
                disabled={rerunning}
                onclick={() => rerun(run, true)}>Re-run failed</ActionButton
              >
            {/if}
            {#if !active(run.status)}
              <ActionButton size="md" disabled={rerunning} onclick={() => rerun(run, false)}
                >Re-run all</ActionButton
              >
            {/if}
            {#if run.url}
              <button class="link" onclick={() => openExternal(run.url!)}>Open on {forge}</button>
            {/if}
          </div>
        </div>

        {#if log}
          {@const job = log.job}
          <div class="label label-row">
            <button class="link" onclick={() => (log = null)}>← Jobs</button>
            <span class="log-title">{job.name}</span>
            {#if log.text}
              <span class="log-actions">
                {#if errorLines.length}
                  <button class="link" onclick={jumpToError}>First error</button>
                {/if}
                <button class="link" onclick={() => copyText(log?.text ?? '', 'Log copied')}
                  >Copy</button
                >
              </span>
            {/if}
          </div>
          {#if log.error}
            <p class="empty small pad" role="alert">{log.error}</p>
          {:else if log.text === null}
            <p class="empty small pad">Loading the log…</p>
          {:else}
            <pre
              class="log"
              bind:this={logEl}
              aria-label="Log of {job.name}">{#each logLines as line, i (i)}<span
                  class="log-line"
                  class:err={errorLines.includes(i)}
                  data-line={i}
                  >{line}
</span>{/each}</pre>
          {/if}
        {:else}
          <div class="label label-row">
            <span>Jobs</span>
            {#if failedJobs.length}
              <span class="label-meta"
                >{failedJobs.length === (jobs ?? []).length && failedJobs.length > 1
                  ? 'All failed'
                  : `${failedJobs.length} failed`}</span
              >
            {/if}
          </div>
          {#if jobsError}
            <p class="empty small pad" role="alert">{jobsError}</p>
          {:else if jobs === null}
            <p class="empty small pad">Loading jobs…</p>
          {:else if !jobs.length}
            <p class="empty small pad">No jobs in this run.</p>
          {:else}
            <div class="list">
              {#each stages as g, gi (gi)}
                {#if g.stage}<div class="stage">{g.stage}</div>{/if}
                {#each g.jobs as job (job.id)}
                  {@const js = STATUS[job.status]}
                  <div class="job">
                    <div class="job-line">
                      <span class="mark {js.tone}" aria-hidden="true">{js.mark}</span>
                      <span class="job-name">{job.name}</span>
                      <span class="meta"
                        >{js.label}{job.durationSecs != null
                          ? ` · ${duration(job.durationSecs)}`
                          : ''}</span
                      >
                      <button
                        class="link"
                        aria-label="Log of {job.name}"
                        onclick={() => openLog(job)}>Log</button
                      >
                    </div>
                    {#if job.steps.length && job.status !== 'success'}
                      <ul class="steps">
                        {#each job.steps as step (step.number)}
                          {@const ss = STATUS[step.status]}
                          <li class:dim={step.status === 'success' || step.status === 'skipped'}>
                            <span class="mark {ss.tone}" aria-hidden="true">{ss.mark}</span>
                            {step.name}
                          </li>
                        {/each}
                      </ul>
                    {/if}
                  </div>
                {/each}
              {/each}
            </div>
          {/if}
        {/if}
      </div>
    </aside>
  {/if}
</div>

<style>
  .checks-view {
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
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: var(--spacing-2);
    min-width: 0;
  }
  .chip {
    display: inline-flex;
    align-items: center;
    max-width: 100%;
    height: var(--control-height-sm);
    padding: 0 var(--spacing-3);
    border: 1px solid var(--color-border-strong);
    border-radius: 999px;
    background: var(--color-bg-control);
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .chip:hover:not(:disabled) {
    background: var(--color-bg-hover);
  }
  .chip:disabled {
    opacity: 0.5;
  }
  .chip.on {
    border-color: var(--color-accent-border);
    background: var(--color-accent-subtle);
    color: var(--color-text-primary);
  }
  .synced {
    flex-shrink: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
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
  .card {
    border: 1px solid var(--color-border-card);
    border-radius: var(--radius-xl);
    background: var(--color-bg-card);
    overflow: hidden;
  }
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
  .head-line,
  .head-actions {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    min-width: 0;
  }
  .line2,
  .head-line,
  .head-actions {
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
  .pill.muted {
    background: var(--color-bg-active);
    color: var(--color-text-secondary);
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
  .pad {
    padding-left: 20px;
    padding-right: 20px;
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
    overflow-wrap: anywhere;
  }
  .label {
    padding: 16px 20px 6px;
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--color-text-faint);
  }
  .label-row {
    display: flex;
    align-items: baseline;
    gap: 10px;
  }
  .label-row .link,
  .label-meta,
  .log-title {
    text-transform: none;
    letter-spacing: 0;
  }
  .label-meta {
    font-weight: var(--font-weight-normal);
    color: var(--color-danger-text);
  }
  .log-title {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--color-text-primary);
    font-size: var(--font-size-sm);
  }
  .log-actions {
    display: flex;
    gap: 12px;
  }
  .list {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 0 20px 20px;
  }
  .stage {
    margin-top: 6px;
    font-size: var(--font-size-xs);
    color: var(--color-text-muted);
  }
  .job-line {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    font-size: var(--font-size-sm);
  }
  .job-name {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .steps {
    margin: 4px 0 0 22px;
    padding: 0;
    list-style: none;
    display: flex;
    flex-direction: column;
    gap: 2px;
    font-size: var(--font-size-sm);
  }
  .steps li {
    display: flex;
    gap: 8px;
  }
  .steps li.dim {
    color: var(--color-text-muted);
  }
  .mark {
    width: 14px;
    flex-shrink: 0;
    text-align: center;
  }
  .mark.danger {
    color: var(--color-danger);
  }
  .mark.warning {
    color: var(--color-warning);
  }
  .mark.success {
    color: var(--color-success);
  }
  .mark.muted {
    color: var(--color-text-muted);
  }
  .log {
    flex: 1;
    min-height: 200px;
    margin: 0 12px 16px;
    padding: 8px 10px;
    overflow: auto;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-md);
    background: var(--color-bg-primary);
    font-family: var(--font-family-mono);
    font-size: var(--font-size-xs);
    line-height: 1.5;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .log-line.err {
    display: inline-block;
    width: 100%;
    background: var(--color-danger-subtle);
    color: var(--color-danger-text);
  }
  .mono {
    font-family: var(--font-family-mono);
  }
</style>
