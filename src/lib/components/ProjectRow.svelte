<!--
  ProjectRow — one repository on the Repositories page in its list view: a
  single line with its name, current branch, state in plain words, last commit,
  and Push / Pull / Fetch and More at the end. Same props as ProjectCard, so the
  page swaps one for the other; clicking anywhere opens it.
-->
<script lang="ts">
  import type { RecentRepo } from '$lib/commands/config';
  import { useProjectInfo } from '$lib/stores/projectInfo.svelte';
  import { relTime, timeTip } from '$lib/util/time';
  import {
    canPullProject,
    canPushProject,
    projectPills,
    publishRemote,
    tildePath,
  } from '$lib/util/projectFormat';
  import { plural } from '$lib/util/wording';
  import Kbd from '$lib/components/ui/Kbd.svelte';
  import WarningIcon from '$lib/components/icons/WarningIcon.svelte';

  let {
    project,
    active,
    navIndex,
    selected,
    onOpen,
    onMenu,
    fetching = false,
    fetchChord = null,
    onFetch,
    pulling = false,
    pullChord = null,
    onPull,
    pushing = false,
    pushChord = null,
    onPush,
  }: {
    project: RecentRepo;
    /** The repository open behind the page. */
    active: boolean;
    navIndex: number;
    /** The keyboard cursor is on this row (roving tab stop). */
    selected: boolean;
    onOpen: () => void;
    onMenu: (_e: MouseEvent) => void;
    /** Unused here (Space still opens the README); kept so rows and cards
     *  take the same props. */
    onReadme?: () => void;
    fetching?: boolean;
    fetchChord?: string | null;
    onFetch?: () => void;
    pulling?: boolean;
    pullChord?: string | null;
    onPull?: () => void;
    pushing?: boolean;
    pushChord?: string | null;
    onPush?: () => void;
  } = $props();

  const store = useProjectInfo();
  const info = $derived(store.info[project.path]);
  const i = $derived(info?.value ?? null);
  const canPull = $derived(!!onPull && canPullProject(i));
  const canPush = $derived(!!onPush && canPushProject(i));
  const busy = $derived(fetching || pulling || pushing);
  const pills = $derived(i ? projectPills(i) : []);
  const firstName = (name: string | null) => (name ?? '').split(' ')[0];

  function stop(e: Event) {
    e.stopPropagation();
  }
</script>

<!-- A list item holding its own buttons, like ProjectCard: it takes the roving
     focus, and a click anywhere on it opens the repository. -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
<div
  class="row"
  class:active
  data-nav-pill
  role="listitem"
  aria-current={selected ? 'true' : undefined}
  aria-label={project.name}
  data-nav-index={navIndex}
  tabindex={selected ? 0 : -1}
  title={tildePath(project.path)}
  onclick={onOpen}
  oncontextmenu={onMenu}
  onkeydown={() => {}}
>
  <span class="key"
    >{#if navIndex >= 0 && navIndex < 9}<Kbd single chord={String(navIndex + 1)} />{/if}</span
  >
  <span class="name-cell">
    <span class="name">{project.name}</span>
    {#if active}<span class="open-now">Open now</span>{/if}
  </span>
  <span class="branch-cell">
    {#if i?.branch}<span class="branch mono" title={i.branch}>{i.branch}</span>
    {:else if i?.detached}<span class="faint">Not on a branch</span>{/if}
  </span>
  <span class="status">
    {#if info?.error}
      <span class="error" title={info.error}
        ><WarningIcon width={13} height={13} /> {info.error}</span
      >
    {:else if !i}
      <span class="faint">Loading…</span>
    {:else}
      {#each pills as p (p.label)}<span class="pill {p.tone}">{p.label}</span>{/each}
    {/if}
  </span>
  <span class="last">
    {#if i?.lastCommitTime != null}
      <span class="summary" title={i.lastCommitSummary ?? ''}>{i.lastCommitSummary ?? ''}</span>
      <span class="when"
        >{firstName(i.lastCommitAuthor)} ·
        <span title={timeTip(i.lastCommitTime)}>{relTime(i.lastCommitTime)}</span></span
      >
    {:else if i}
      <span class="faint">No commits yet</span>
    {/if}
  </span>
  <span class="actions">
    {#if canPush && onPush}
      <button
        class="btn"
        disabled={busy}
        title={i?.upstream
          ? `Push ${plural(i?.ahead ?? 0, 'commit')} to ${i.upstream}`
          : `Publish ${i?.branch} to ${i ? publishRemote(i) : ''}`}
        onclick={(e) => (stop(e), onPush())}
      >
        {pushing ? 'Pushing…' : i?.upstream ? `Push ↑${i?.ahead}` : 'Publish'}
        {#if selected && pushChord}<Kbd single chord={pushChord} />{/if}
      </button>
    {/if}
    {#if canPull && onPull}
      <button
        class="btn"
        disabled={busy}
        title={`Pull ${plural(i?.behind ?? 0, 'commit')} from ${i?.upstream}`}
        onclick={(e) => (stop(e), onPull())}
      >
        {pulling ? 'Pulling…' : `Pull ↓${i?.behind}`}
        {#if selected && pullChord}<Kbd single chord={pullChord} />{/if}
      </button>
    {:else if onFetch && (!i || i.remotes.length)}
      <button
        class="btn quiet"
        disabled={busy}
        title="Fetch its remotes, to see what's new"
        onclick={(e) => (stop(e), onFetch())}
      >
        {fetching ? 'Fetching…' : 'Fetch'}
        {#if selected && fetchChord}<Kbd single chord={fetchChord} />{/if}
      </button>
    {/if}
    <button
      class="btn icon"
      title="More"
      aria-label={`More for ${project.name}`}
      onclick={(e) => (stop(e), onMenu(e))}>···</button
    >
  </span>
</div>

<style>
  .row {
    /* Fixed, so every row's columns line up whatever buttons it shows
       (Push ↑2 ⌘↑ · Fetch ⌘⌥↓ · ··· at the widest). */
    --actions-width: 216px;
    display: grid;
    /* key · name · branch · state · last commit · actions */
    grid-template-columns:
      22px minmax(120px, 1.1fr) minmax(90px, 0.8fr) minmax(150px, 1.3fr)
      minmax(160px, 2fr) var(--actions-width);
    align-items: center;
    gap: var(--spacing-3);
    min-width: 0;
    min-height: 40px;
    padding: 4px 10px;
    border-radius: var(--radius-md);
    cursor: pointer;
  }
  .row:hover {
    background: var(--color-bg-hover);
  }
  .row[aria-current='true'] {
    background: var(--color-accent-faint, var(--color-bg-hover));
    box-shadow: inset 0 0 0 1px var(--color-accent-border);
  }
  .row:focus-visible {
    outline: none;
  }
  .key {
    display: inline-flex;
  }
  .name-cell {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    min-width: 0;
  }
  .name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: var(--font-weight-semibold);
  }
  .open-now {
    flex-shrink: 0;
    padding: 1px 7px;
    border-radius: 9px;
    background: var(--color-accent-subtle);
    color: var(--color-text-primary);
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
  }
  .branch-cell {
    display: flex;
    min-width: 0;
  }
  .branch {
    min-width: 0;
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    padding: 1px 7px;
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-sm);
    background: var(--color-bg-control);
    color: var(--color-text-secondary);
    font-size: var(--font-size-xs);
  }
  .status {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
    min-width: 0;
    padding: 2px 0;
  }
  .pill {
    flex-shrink: 0;
    padding: 1px 8px;
    border-radius: 10px;
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
    white-space: nowrap;
  }
  .pill.warning {
    background: var(--color-warning-subtle);
    color: var(--color-warning-text);
  }
  .pill.accent {
    background: var(--color-accent-subtle);
    color: var(--color-text-primary);
  }
  .pill.info {
    background: var(--color-info-subtle);
    color: var(--color-info);
  }
  .pill.success {
    background: var(--color-success-subtle);
    color: var(--color-success-text);
  }
  .pill.danger {
    background: var(--color-danger-subtle);
    color: var(--color-danger-text);
  }
  .pill.muted {
    background: var(--color-bg-active);
    color: var(--color-text-secondary);
  }
  .last {
    display: flex;
    align-items: baseline;
    gap: var(--spacing-2);
    min-width: 0;
    font-size: var(--font-size-sm);
  }
  .summary {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--color-text-secondary);
  }
  .when {
    flex-shrink: 0;
    white-space: nowrap;
    font-size: var(--font-size-xs);
    color: var(--color-text-faint);
  }
  .faint {
    font-size: var(--font-size-sm);
    color: var(--color-text-faint);
  }
  .error {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-sm);
    color: var(--color-danger-text);
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
  }
  .btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: var(--control-height-sm);
    padding: 0 10px;
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-md);
    background: var(--color-bg-control);
    color: var(--color-text-primary);
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
    white-space: nowrap;
  }
  .btn:hover:not(:disabled) {
    background: var(--color-bg-hover);
  }
  .btn:disabled {
    opacity: 0.5;
  }
  .btn.icon {
    padding: 0 8px;
    color: var(--color-text-secondary);
  }
  /* Fetch is always on offer: quiet until the row is hovered or selected. */
  .btn.quiet {
    opacity: 0;
  }
  .row:hover .btn.quiet,
  .row[aria-current='true'] .btn.quiet,
  .row:focus-within .btn.quiet {
    opacity: 1;
  }
  .mono {
    font-family: var(--font-family-mono);
  }

  /* Narrow page: the last commit goes first, then the branch. */
  @container repos-list (max-width: 760px) {
    .row {
      grid-template-columns: 22px minmax(110px, 1fr) minmax(90px, 0.8fr) minmax(140px, 1.4fr) var(
          --actions-width
        );
    }
    .last {
      display: none;
    }
  }
  @container repos-list (max-width: 520px) {
    .row {
      grid-template-columns: 22px minmax(100px, 1fr) minmax(120px, 1.4fr) var(--actions-width);
    }
    .branch-cell {
      display: none;
    }
  }
</style>
