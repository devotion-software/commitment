<script lang="ts">
  import type { RecentRepo } from '$lib/commands/config';
  import { useProjectInfo } from '$lib/stores/projectInfo.svelte';
  import { relTime, fullTime } from '$lib/util/time';
  import { compactNumber, shortRemote, tildePath } from '$lib/util/projectFormat';
  import { revealPath } from '$lib/util/os';
  import Spinner from '$lib/components/ui/Spinner.svelte';
  import FileDocIcon from '$lib/components/icons/FileDocIcon.svelte';
  import FolderIcon from '$lib/components/icons/FolderIcon.svelte';
  import GearIcon from '$lib/components/icons/GearIcon.svelte';
  import RefreshIcon from '$lib/components/icons/RefreshIcon.svelte';
  import WarningIcon from '$lib/components/icons/WarningIcon.svelte';

  let {
    project,
    active,
    navIndex,
    selected,
    onOpen,
    onMenu,
    onReadme,
    onSettings,
  }: {
    project: RecentRepo;
    /** The project open in the current tab. */
    active: boolean;
    navIndex: number;
    /** The keyboard cursor is on this card (roving tab stop). */
    selected: boolean;
    onOpen: () => void;
    onMenu: (_e: MouseEvent) => void;
    onReadme: () => void;
    /** Open this repository's settings. */
    onSettings: () => void;
  } = $props();

  const store = useProjectInfo();
  const info = $derived(store.info[project.path]);
  const lines = $derived(store.lines[project.path]);
  const i = $derived(info?.value ?? null);

  const changes = $derived(
    i
      ? [
          { n: i.conflicted, label: 'conflicted', tone: 'danger' },
          { n: i.staged, label: 'staged', tone: 'ok' },
          { n: i.modified, label: 'modified', tone: 'warn' },
          { n: i.untracked, label: 'untracked', tone: 'muted' },
        ].filter((c) => c.n > 0)
      : [],
  );

  // Language bar: shades of the accent, darkest for the biggest language.
  const langs = $derived(lines?.value?.languages ?? []);
  const langTotal = $derived(langs.reduce((sum, l) => sum + l.lines, 0));
  function shade(idx: number, name: string): string {
    if (name === 'Other') return 'var(--color-border-strong)';
    return `color-mix(in srgb, var(--color-accent) ${Math.max(30, 100 - idx * 14)}%, transparent)`;
  }

  function stop(e: Event) {
    e.stopPropagation();
  }
</script>

<div
  class="card"
  class:active
  data-nav-pill
  role="option"
  aria-selected={selected}
  data-nav-index={navIndex}
  tabindex={selected ? 0 : -1}
  onclick={onOpen}
  oncontextmenu={onMenu}
  onkeydown={(e) => {
    // Enter is handled by the list; Space opens too, like a button.
    if (e.key === ' ' && e.target === e.currentTarget) {
      e.preventDefault();
      onOpen();
    }
  }}
>
  <header class="head">
    <div class="title">
      <span class="name">{project.name}</span>
      {#if i?.branch}
        <span
          class="branch"
          class:detached={i.detached}
          title={i.detached ? 'Detached HEAD' : 'Current branch'}>{i.branch}</span
        >
      {/if}
      {#if active}<span class="open-badge">Open</span>{/if}
    </div>
    <div class="tools">
      {#if info?.loading}<Spinner size={12} />{/if}
      {#if i?.readme}
        <button class="tool" title={`View ${i.readme}`} onclick={(e) => (stop(e), onReadme())}>
          <FileDocIcon size={13} /> README
        </button>
      {/if}
      <button
        class="tool icon"
        title="Repository settings"
        aria-label={`Settings for ${project.name}`}
        onclick={(e) => (stop(e), onSettings())}
      >
        <GearIcon width={13} height={13} />
      </button>
      <button
        class="tool icon"
        title="Reveal in file manager"
        aria-label={`Reveal ${project.name} in file manager`}
        onclick={(e) => (stop(e), revealPath(project.path))}
      >
        <FolderIcon width={13} height={13} />
      </button>
      <button
        class="tool icon"
        title="Refresh details and recount lines"
        aria-label={`Refresh details for ${project.name}`}
        onclick={(e) => {
          stop(e);
          store.loadInfo(project.path);
          store.loadLines(project.path, true);
        }}
      >
        <RefreshIcon width={13} height={13} />
      </button>
    </div>
  </header>

  <div class="path" title={project.path}>{tildePath(project.path)}</div>

  {#if info?.error}
    <p class="error"><WarningIcon width={13} height={13} /> {info.error}</p>
  {:else if !i}
    <p class="placeholder">Loading details…</p>
  {:else}
    <dl class="facts">
      <dt>Changes</dt>
      <dd class="chips">
        {#each changes as c (c.label)}
          <span class="chip {c.tone}">{c.n} {c.label}</span>
        {:else}
          <span class="chip ok">Clean</span>
        {/each}
      </dd>

      <dt>Sync</dt>
      <dd>
        {#if i.upstream}
          {#if i.ahead === 0 && i.behind === 0}
            <span class="ok">Up to date</span>
          {:else}
            {#if i.ahead > 0}<span class="warn" title="Commits to push">↑{i.ahead} to push</span
              >{/if}
            {#if i.behind > 0}<span class="warn" title="Commits to pull">↓{i.behind} to pull</span
              >{/if}
          {/if}
          <span class="muted">with {i.upstream}</span>
        {:else if i.detached}
          <span class="muted">Detached HEAD</span>
        {:else}
          <span class="muted">No upstream branch</span>
        {/if}
      </dd>

      <dt>Last commit</dt>
      <dd class="ellipsis">
        {#if i.lastCommitTime != null}
          <span title={i.lastCommitSummary ?? ''}>{i.lastCommitSummary}</span>
          <span class="muted"
            >· {i.lastCommitAuthor} ·
            <span title={fullTime(i.lastCommitTime)}>{relTime(i.lastCommitTime)}</span></span
          >
        {:else}
          <span class="muted">No commits yet</span>
        {/if}
      </dd>

      <dt>Remotes</dt>
      <dd class="remotes">
        {#each i.remotes as r (r.name)}
          <span class="remote" title={r.url}><b>{r.name}</b> {shortRemote(r.url)}</span>
        {:else}
          <span class="muted">None</span>
        {/each}
      </dd>

      <dt>Committers</dt>
      <dd class="ellipsis">
        {#each i.committers as c, ci (c.name)}
          {#if ci > 0}<span class="muted">, </span>{/if}<span
            title={`${c.commits} commit${c.commits === 1 ? '' : 's'}`}
            >{c.name} <span class="muted">{compactNumber(c.commits)}</span></span
          >
        {:else}
          <span class="muted">None</span>
        {/each}
        {#if i.committerCount > i.committers.length}
          <span class="muted"> +{i.committerCount - i.committers.length} more</span>
        {/if}
      </dd>

      <dt>Lines</dt>
      <dd>
        {#if lines?.value}
          {@const lc = lines.value}
          <div class="lines">
            <span
              class="total"
              title={`${lc.totalLines.toLocaleString()} lines in ${lc.files.toLocaleString()} tracked text files${lc.capped ? ' (stopped early: very large repository)' : ''}`}
              >{compactNumber(lc.totalLines)}{lc.capped ? '+' : ''}</span
            >
            {#if langTotal > 0}
              <div class="bar" aria-hidden="true">
                {#each langs as l, li (l.name)}
                  <span style:flex-grow={l.lines} style:background={shade(li, l.name)}></span>
                {/each}
              </div>
            {/if}
          </div>
          <div class="legend">
            {#each langs as l, li (l.name)}
              <span
                title={`${l.lines.toLocaleString()} lines in ${l.files} file${l.files === 1 ? '' : 's'}`}
                ><i style:background={shade(li, l.name)}></i>{l.name}
                <span class="muted">{compactNumber(l.lines)}</span></span
              >
            {/each}
          </div>
        {:else if lines?.error}
          <span class="muted">Couldn't count lines</span>
        {:else}
          <span class="muted">Counting…</span>
        {/if}
      </dd>
    </dl>

    <footer class="stats">
      <span title="Commits on the current branch"
        ><b>{compactNumber(i.commitCount)}{i.commitCountCapped ? '+' : ''}</b> commits</span
      >
      <span><b>{i.localBranches}</b> branch{i.localBranches === 1 ? '' : 'es'}</span>
      <span><b>{i.tags}</b> tag{i.tags === 1 ? '' : 's'}</span>
      {#if i.stashes > 0}<span><b>{i.stashes}</b> stash{i.stashes === 1 ? '' : 'es'}</span>{/if}
      <span class="opened" title={fullTime(project.lastOpened)}
        >Opened {relTime(project.lastOpened)}</span
      >
    </footer>
  {/if}
</div>

<style>
  .card {
    display: flex;
    flex-direction: column;
    gap: var(--spacing-2);
    min-width: 0;
    padding: var(--spacing-3) var(--spacing-4);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-md);
    background: var(--color-bg-tertiary);
    cursor: pointer;
    text-align: left;
    transition:
      border-color 120ms ease,
      background 120ms ease;
  }
  .card:hover {
    border-color: var(--color-border-strong);
    background: var(--color-bg-hover);
  }
  .card.active {
    border-color: color-mix(in srgb, var(--color-accent) 60%, transparent);
  }

  .head {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
  }
  .title {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: var(--spacing-2);
    flex: 1;
    min-width: 0;
  }
  .name {
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-semibold);
    color: var(--color-text-primary);
    overflow-wrap: anywhere;
  }
  .branch {
    padding: 1px var(--spacing-2);
    border-radius: var(--radius-sm);
    background: var(--color-accent-subtle);
    color: var(--color-accent);
    font-family: var(--font-family-mono);
    font-size: var(--font-size-xs);
    overflow-wrap: anywhere;
  }
  .branch.detached {
    background: var(--color-warning-subtle);
    color: var(--color-warning);
  }
  .open-badge {
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-medium);
    color: var(--color-accent);
  }

  .tools {
    display: flex;
    align-items: center;
    gap: var(--spacing-1);
    flex-shrink: 0;
  }
  .tool {
    display: inline-flex;
    align-items: center;
    gap: var(--spacing-1);
    padding: 2px var(--spacing-2);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-sm);
    color: var(--color-text-secondary);
    font-size: var(--font-size-xs);
  }
  .tool.icon {
    padding: 3px;
  }
  .tool:hover {
    background: var(--color-bg-active);
    color: var(--color-text-primary);
  }

  .path {
    margin-top: -4px;
    font-family: var(--font-family-mono);
    font-size: var(--font-size-xs);
    color: var(--color-text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .placeholder,
  .error {
    margin: 0;
    font-size: var(--font-size-sm);
    color: var(--color-text-muted);
  }
  .error {
    display: flex;
    align-items: center;
    gap: var(--spacing-1);
    color: var(--color-warning);
  }

  .facts {
    display: grid;
    grid-template-columns: max-content minmax(0, 1fr);
    column-gap: var(--spacing-3);
    row-gap: 6px;
    margin: 0;
    font-size: var(--font-size-sm);
    color: var(--color-text-primary);
  }
  dt {
    color: var(--color-text-muted);
    font-size: var(--font-size-xs);
    line-height: 20px;
  }
  dd {
    margin: 0;
    min-width: 0;
    line-height: 20px;
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    column-gap: var(--spacing-2);
  }
  dd.ellipsis {
    display: block;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .chip {
    padding: 0 var(--spacing-2);
    border-radius: var(--radius-sm);
    font-size: var(--font-size-xs);
    line-height: 18px;
  }
  .chip.ok {
    background: var(--color-success-subtle);
    color: var(--color-success);
  }
  .chip.warn {
    background: var(--color-warning-subtle);
    color: var(--color-warning);
  }
  .chip.danger {
    background: var(--color-danger-subtle);
    color: var(--color-danger);
  }
  .chip.muted {
    background: var(--color-bg-active);
    color: var(--color-text-secondary);
  }
  .ok {
    color: var(--color-success);
  }
  .warn {
    color: var(--color-warning);
  }
  .muted {
    color: var(--color-text-muted);
  }

  .remotes {
    flex-direction: column;
    align-items: stretch;
  }
  .remote {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-family: var(--font-family-mono);
    font-size: var(--font-size-xs);
    color: var(--color-text-secondary);
  }
  .remote b {
    font-weight: var(--font-weight-semibold);
    color: var(--color-text-primary);
  }

  .lines {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    width: 100%;
  }
  .total {
    font-weight: var(--font-weight-semibold);
  }
  .bar {
    display: flex;
    flex: 1;
    height: 6px;
    gap: 2px;
    border-radius: 3px;
    overflow: hidden;
  }
  .bar span {
    flex-basis: 0;
    min-width: 2px;
  }
  .legend {
    display: flex;
    flex-wrap: wrap;
    column-gap: var(--spacing-3);
    font-size: var(--font-size-xs);
    color: var(--color-text-secondary);
  }
  .legend i {
    display: inline-block;
    width: 7px;
    height: 7px;
    margin-right: 4px;
    border-radius: 2px;
  }

  .stats {
    display: flex;
    flex-wrap: wrap;
    gap: var(--spacing-1) var(--spacing-3);
    padding-top: var(--spacing-2);
    border-top: 1px solid var(--color-border);
    font-size: var(--font-size-xs);
    color: var(--color-text-muted);
  }
  .stats b {
    font-weight: var(--font-weight-semibold);
    color: var(--color-text-primary);
  }
  .stats .opened {
    margin-left: auto;
  }
</style>
