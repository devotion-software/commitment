<!--
  ProjectCard — one repository on the Repositories page (SPEC §8): name, path
  and branch, status pills in plain words, a stacked language bar, remotes,
  committers, and Open / README / Show in Finder at the foot.
-->
<script lang="ts">
  import type { RecentRepo } from '$lib/commands/config';
  import { useProjectInfo } from '$lib/stores/projectInfo.svelte';
  import { relTime, timeTip } from '$lib/util/time';
  import { compactNumber, shortRemote, tildePath } from '$lib/util/projectFormat';
  import { forgeFromUrl, plural } from '$lib/util/wording';
  import { revealPath } from '$lib/util/os';
  import Kbd from '$lib/components/ui/Kbd.svelte';
  import WarningIcon from '$lib/components/icons/WarningIcon.svelte';

  let {
    project,
    active,
    navIndex,
    selected,
    onOpen,
    onMenu,
    onReadme,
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
    /** The keyboard cursor is on this card (roving tab stop). */
    selected: boolean;
    onOpen: () => void;
    onMenu: (_e: MouseEvent) => void;
    onReadme: () => void;
    /** Its remotes are being fetched. */
    fetching?: boolean;
    /** Fetch's shortcut, shown while the card is selected. */
    fetchChord?: string | null;
    onFetch?: () => void;
    /** Its current branch is being pulled. */
    pulling?: boolean;
    /** Pull's shortcut, shown while the card is selected. */
    pullChord?: string | null;
    onPull?: () => void;
    /** Its current branch is being pushed. */
    pushing?: boolean;
    /** Push's shortcut, shown while the card is selected. */
    pushChord?: string | null;
    onPush?: () => void;
  } = $props();

  const store = useProjectInfo();
  const info = $derived(store.info[project.path]);
  const lines = $derived(store.lines[project.path]);
  const i = $derived(info?.value ?? null);
  /** Behind its upstream: the card offers Pull in place of Fetch. */
  const canPull = $derived(!!onPull && !!i?.upstream && i.behind > 0);
  /** Commits its remote hasn't got (and none to pull first): Push. A branch
   *  that tracks nothing but has somewhere to go: Publish. */
  const canPush = $derived(
    !!onPush && !!i?.branch && !!i.remotes.length && (i.upstream ? i.ahead > 0 && !i.behind : true),
  );
  const busy = $derived(fetching || pulling || pushing);

  type Tone = 'warning' | 'accent' | 'info' | 'success' | 'danger' | 'muted';
  const pills = $derived.by((): { label: string; tone: Tone }[] => {
    if (!i) return [];
    const out: { label: string; tone: Tone }[] = [];
    const uncommitted = i.staged + i.modified + i.untracked;
    if (i.conflicted)
      out.push({ label: `${plural(i.conflicted, 'conflicted file')}`, tone: 'danger' });
    if (uncommitted)
      out.push({ label: `${plural(uncommitted, 'uncommitted file')}`, tone: 'warning' });
    if (i.ahead && i.behind) out.push({ label: 'Both sides changed', tone: 'danger' });
    if (i.ahead) out.push({ label: `↑ ${i.ahead} to push`, tone: 'accent' });
    if (i.behind) out.push({ label: `↓ ${i.behind} to pull`, tone: 'info' });
    const forge = i.remotes.length
      ? (forgeFromUrl(i.remotes[0].url) ?? i.remotes[0].name)
      : 'the remote';
    if (i.detached) out.push({ label: 'Not on a branch', tone: 'muted' });
    else if (i.upstreamGone && i.mergedInto)
      out.push({ label: `Merged · deleted on ${forge}`, tone: 'success' });
    else if (i.upstreamGone) out.push({ label: `Branch deleted on ${forge}`, tone: 'warning' });
    else if (!i.upstream && i.remotes.length)
      out.push({ label: `Branch not on ${forge} yet`, tone: 'danger' });
    if (!out.length) out.push({ label: 'Clean · up to date', tone: 'success' });
    return out;
  });

  // Language bar: shades of the accent, darkest for the biggest language.
  const langs = $derived(lines?.value?.languages ?? []);
  const langTotal = $derived(langs.reduce((sum, l) => sum + l.lines, 0));
  function shade(idx: number, name: string): string {
    if (name === 'Other') return 'var(--color-border-strong)';
    return `color-mix(in srgb, var(--color-accent) ${Math.max(30, 100 - idx * 14)}%, transparent)`;
  }

  const initials = (name: string) =>
    name
      .split(/[\s._-]+/)
      .filter(Boolean)
      .slice(0, 2)
      .map((w) => w[0])
      .join('')
      .toUpperCase() || '?';
  const firstName = (name: string | null) => (name ?? '').split(' ')[0];

  function stop(e: Event) {
    e.stopPropagation();
  }
</script>

<!-- A list item, not an option: it holds its own buttons (Open, README, …),
     which listbox options may not. It takes the roving focus so arrows move
     between cards; clicking anywhere on it is a mouse shortcut for Open. -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
<div
  class="card"
  class:active
  data-nav-pill
  role="listitem"
  aria-current={selected ? 'true' : undefined}
  aria-label={project.name}
  data-nav-index={navIndex}
  tabindex={selected ? 0 : -1}
  onclick={onOpen}
  oncontextmenu={onMenu}
  onkeydown={() => {}}
>
  <header class="head">
    {#if navIndex >= 0 && navIndex < 9}<Kbd single chord={String(navIndex + 1)} />{/if}
    <span class="name">{project.name}</span>
    {#if active}<span class="open-now">Open now</span>{/if}
    <span class="grow"></span>
    {#if i?.branch}
      <span class="branch mono" title={i.branch}>{i.branch}</span>
    {/if}
  </header>
  <div class="path mono" title={project.path}>{tildePath(project.path)}</div>

  {#if info?.error}
    <p class="error"><WarningIcon width={13} height={13} /> {info.error}</p>
  {:else if !i}
    <p class="placeholder">Loading details…</p>
  {:else}
    <div class="pills">
      {#each pills as p (p.label)}<span class="pill {p.tone}">{p.label}</span>{/each}
    </div>

    <div class="section">
      <div class="label">
        Code
        {#if lines?.value}
          <span class="label-meta">
            {compactNumber(lines.value.totalLines)}{lines.value.capped ? '+' : ''} lines · {compactNumber(
              lines.value.files,
            )} files</span
          >
        {/if}
      </div>
      {#if lines?.error}
        <p class="placeholder">Couldn't count lines.</p>
      {:else if !lines?.value}
        <p class="placeholder">Counting lines…</p>
      {:else if langTotal}
        <div class="bar" aria-hidden="true">
          {#each langs as l, li (l.name)}
            <span
              style:width="{(l.lines / langTotal) * 100}%"
              style:background={shade(li, l.name)}
              title="{l.name} {l.lines.toLocaleString()}"
            ></span>
          {/each}
        </div>
        <div class="legend">
          {#each langs as l, li (l.name)}
            <span
              ><i style:background={shade(li, l.name)}></i>{l.name} {compactNumber(l.lines)}</span
            >
          {/each}
        </div>
      {/if}
    </div>

    {#if i.remotes.length}
      <div class="section">
        <div class="label">Remotes</div>
        {#each i.remotes as r (r.name)}
          <div class="remote" title={r.url}>
            <b>{r.name}</b> <span class="mono">{shortRemote(r.url)}</span>
          </div>
        {/each}
      </div>
    {/if}

    <div class="section committers">
      <span class="faces" aria-hidden="true">
        {#each i.committers.slice(0, 4) as c, ci (ci)}
          <span class="face" title={c.name}>{initials(c.name)}</span>
        {/each}
      </span>
      <span class="who">
        {plural(i.committerCount, 'committer')}
        {#if i.lastCommitTime != null}
          · last commit <span title={timeTip(i.lastCommitTime)}>{relTime(i.lastCommitTime)}</span>
          by {firstName(i.lastCommitAuthor)}
        {:else}
          · no commits yet
        {/if}
      </span>
    </div>
  {/if}

  <footer class="foot">
    <button class="btn" class:primary={active} onclick={(e) => (stop(e), onOpen())}>
      Open <Kbd single chord="Enter" />
    </button>
    <button
      class="btn"
      disabled={!!i && !i.readme}
      title={i && !i.readme ? 'No README in this repository' : 'Read the README'}
      onclick={(e) => (stop(e), onReadme())}
    >
      README <Kbd single chord="Space" />
    </button>
    {#if canPush && onPush}
      <button
        class="btn"
        disabled={busy}
        title={i?.upstream
          ? `Push ${plural(i?.ahead ?? 0, 'commit')} to ${i.upstream}`
          : `Publish ${i?.branch} to ${i?.remotes.some((r) => r.name === 'origin') ? 'origin' : i?.remotes[0]?.name}`}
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
        class="btn"
        disabled={busy}
        title="Fetch its remotes, to see what's new"
        onclick={(e) => (stop(e), onFetch())}
      >
        {fetching ? 'Fetching…' : 'Fetch'}
        {#if selected && fetchChord}<Kbd single chord={fetchChord} />{/if}
      </button>
    {/if}
    <button class="btn" onclick={(e) => (stop(e), revealPath(project.path))}>Show in Finder</button>
    <span class="grow"></span>
    <button
      class="btn icon"
      title="More"
      aria-label={`More for ${project.name}`}
      onclick={(e) => (stop(e), onMenu(e))}>···</button
    >
  </footer>
</div>

<style>
  .card {
    display: flex;
    flex-direction: column;
    gap: 12px;
    min-width: 0;
    padding: 16px 18px 14px;
    border: 1px solid var(--color-border-card);
    border-radius: var(--radius-xl);
    background: var(--color-bg-card);
    cursor: pointer;
    transition:
      border-color var(--duration-state) var(--ease-out),
      box-shadow var(--duration-state) var(--ease-out);
  }
  .card:hover {
    border-color: var(--color-border-strong);
  }
  .card[aria-current='true'] {
    background: var(--color-accent-faint, var(--color-bg-card));
    border-color: var(--color-accent-border);
    box-shadow: 0 0 0 1px var(--color-accent-border);
  }
  .head {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    min-width: 0;
  }
  .name {
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-semibold);
    white-space: nowrap;
  }
  .open-now {
    flex-shrink: 0;
    padding: 1px 8px;
    border-radius: 9px;
    background: var(--color-accent-subtle);
    color: var(--color-text-primary);
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
  }
  .grow {
    flex: 1;
    min-width: 0;
  }
  .branch {
    min-width: 0;
    max-width: 55%;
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
  .path {
    margin-top: -6px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-sm);
    color: var(--color-text-muted);
  }
  .placeholder,
  .error {
    margin: 0;
    font-size: var(--font-size-sm);
    color: var(--color-text-faint);
  }
  .error {
    display: flex;
    align-items: center;
    gap: 6px;
    color: var(--color-danger-text);
  }
  .pills {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .pill {
    padding: 2px 9px;
    border-radius: 10px;
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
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
  .section {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
  }
  .label {
    display: flex;
    align-items: baseline;
    gap: 8px;
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--color-text-faint);
  }
  .label-meta {
    font-weight: var(--font-weight-normal);
    letter-spacing: 0;
    text-transform: none;
    color: var(--color-text-muted);
  }
  .bar {
    display: flex;
    gap: 2px;
    height: 7px;
    border-radius: 4px;
    overflow: hidden;
  }
  .legend {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 12px;
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .legend span {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }
  .legend i {
    width: 8px;
    height: 8px;
    border-radius: 2px;
  }
  .remote {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .remote b {
    color: var(--color-text-primary);
    font-weight: var(--font-weight-semibold);
  }
  .committers {
    flex-direction: row;
    align-items: center;
    gap: 10px;
    font-size: var(--font-size-sm);
    color: var(--color-text-muted);
  }
  .faces {
    display: inline-flex;
    flex-shrink: 0;
  }
  .face {
    display: inline-grid;
    place-items: center;
    width: 22px;
    height: 22px;
    margin-left: -6px;
    border: 2px solid var(--color-bg-opaque, var(--color-bg-secondary));
    border-radius: 50%;
    background: var(--color-bg-active);
    color: var(--color-text-secondary);
    font-size: 9px;
    font-weight: var(--font-weight-semibold);
  }
  .face:first-child {
    margin-left: 0;
  }
  .who {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  /* Wraps rather than running past the card's edge when the card is narrow
     or a button carries its shortcut. */
  .foot {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    margin-top: auto;
    padding-top: 12px;
    border-top: 1px solid var(--color-divider);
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
    transition:
      background-color var(--duration-state) var(--ease-out),
      transform var(--duration-state) var(--ease-out);
  }
  /* The selected card's accent tint is close to the buttons' own colour:
     outline them in the accent so they still read as buttons. */
  .card[aria-current='true'] .btn:not(.primary) {
    border-color: var(--color-accent-border);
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
  .btn.icon {
    padding: 0 8px;
    color: var(--color-text-secondary);
  }
  .btn.primary {
    border-color: var(--color-accent);
    background: var(--color-accent);
    color: var(--color-text-on-accent);
  }
  .btn.primary:hover:not(:disabled) {
    background: var(--color-accent-hover);
  }
  .btn.primary :global(kbd) {
    background: var(--color-accent-press);
    border-color: var(--color-accent-press);
    color: var(--color-text-on-accent);
  }
  .mono {
    font-family: var(--font-family-mono);
  }
</style>
