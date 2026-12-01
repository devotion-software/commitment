<script lang="ts">
  import type { RepoStore } from '$lib/stores/repo.svelte';
  import { usePanels } from '$lib/stores/panels.svelte';
  import { usePreferences } from '$lib/stores/preferences.svelte';
  import SidebarLeftIcon from '$lib/components/icons/SidebarLeftIcon.svelte';
  import SidebarRightIcon from '$lib/components/icons/SidebarRightIcon.svelte';
  import CloseIcon from '$lib/components/icons/CloseIcon.svelte';
  import { useKeybindings } from '$lib/stores/keybindings.svelte';
  import { displayChord } from '$lib/keybindings/keymap';

  /**
   * The bottom row, matching Rowmance: a status bar card with the left-panel
   * (projects) and right-panel (branches, pull requests) toggles as separate cards at either
   * end. Both parts can be hidden from Settings → Appearance.
   */
  interface Props {
    /** The open repository, or null on the projects home screen. */
    repo: RepoStore | null;
    /** Shown on the home screen in place of repository details. */
    projectCount: number;
  }

  let { repo, projectCount }: Props = $props();

  const panels = usePanels();
  const prefs = usePreferences();
  const kb = useKeybindings();
  const hint = (id: string) => {
    const k = displayChord(kb.chordFor(id));
    return k ? ` (${k})` : '';
  };

  const showBar = $derived(prefs.current.showStatusBar);
  const nextRail = $derived(
    ({ expanded: 'compact', compact: 'hidden', hidden: 'expanded' } as const)[panels.railMode],
  );
  const showToggles = $derived(prefs.current.showStatusBar && prefs.current.showPanelToggles);

  const status = $derived(repo?.status ?? null);

  /** The upstream's remote URL as `host/owner/repo` (no scheme, user or .git). */
  const remoteLabel = $derived.by(() => {
    if (!repo || repo.remotes.length === 0) return null;
    const name = status?.upstream?.split('/')[0];
    const remote =
      repo.remotes.find((r) => r.name === name) ??
      repo.remotes.find((r) => r.name === 'origin') ??
      repo.remotes[0];
    return shortUrl(remote.url);
  });

  function shortUrl(url: string): string {
    let u = url.trim().replace(/\.git$/, '');
    // scp-style: git@host:owner/repo
    const scp = /^[^@/]+@([^:/]+):(.+)$/.exec(u);
    if (scp) return `${scp[1]}/${scp[2]}`;
    u = u.replace(/^[a-z+]+:\/\//i, '').replace(/^[^@/]+@/, '');
    return u;
  }

  const changeSummary = $derived.by(() => {
    if (!status) return null;
    const paths = new Set([...status.staged, ...status.unstaged].map((e) => e.path));
    if (paths.size === 0) return 'Clean';
    const staged = status.staged.length;
    return `${paths.size} changed${staged ? ` · ${staged} staged` : ''}`;
  });

  const branchLabel = $derived(
    status?.branch ?? (status?.detached ? 'detached HEAD' : repo ? 'no branch' : null),
  );
</script>

{#if showBar}
  <div class="status-row">
    {#if showToggles}
      <button
        class="toggle"
        class:active={panels.railMode !== 'hidden'}
        class:half={panels.railMode === 'compact'}
        title={`Projects: ${panels.railMode} — click for ${nextRail}${hint('toggle-projects')}`}
        aria-label={`Projects panel ${panels.railMode}; switch to ${nextRail}`}
        disabled={!repo}
        onclick={() => panels.cycleRailMode()}
      >
        <SidebarLeftIcon />
      </button>
    {/if}

    <div class="status-bar" role="status" aria-label="Status bar">
      <div class="left">
        {#if repo}
          <span class="branch">
            <span class="dot" class:conflict={repo.inConflict}></span>
            <span class="branch-name">{branchLabel}</span>
          </span>
          {#if status?.upstream}
            <span class="item hide-xs" title="Upstream branch">→ {status.upstream}</span>
            {#if status.ahead > 0 || status.behind > 0}
              <span class="item accent" title="Commits ahead / behind upstream">
                {#if status.ahead > 0}↑{status.ahead}{/if}
                {#if status.behind > 0}↓{status.behind}{/if}
              </span>
            {/if}
          {:else if status?.branch}
            <span class="item faint hide-xs">not published</span>
          {/if}
          {#if remoteLabel}
            <span class="item faint hide-sm" title="Remote">{remoteLabel}</span>
          {/if}
        {:else}
          <span class="item">{projectCount} project{projectCount === 1 ? '' : 's'}</span>
        {/if}
      </div>

      <span class="spacer"></span>

      <div class="right">
        {#if repo?.inConflict}
          <span class="item warn">
            {repo.operation.kind} · {repo.operation.conflicted.length} conflict{repo.operation
              .conflicted.length === 1
              ? ''
              : 's'}
          </span>
        {/if}
        {#if repo?.error}
          <span class="item err" title={repo.error}>{repo.error}</span>
          <button
            class="dismiss"
            aria-label="Dismiss error"
            onclick={() => repo && (repo.error = null)}
          >
            <CloseIcon width={10} height={10} />
          </button>
        {:else if repo?.busy}
          <span class="item accent">Working…</span>
        {:else if changeSummary}
          <span class="item">{changeSummary}</span>
        {/if}
      </div>
    </div>

    {#if showToggles}
      <button
        class="toggle"
        class:active={!panels.collapsed.sidebar}
        title={`${panels.collapsed.sidebar ? 'Show' : 'Hide'} side panel${hint('toggle-sidebar')}`}
        aria-label={panels.collapsed.sidebar ? 'Show side panel' : 'Hide side panel'}
        aria-pressed={!panels.collapsed.sidebar}
        disabled={!repo}
        onclick={() => panels.toggleCollapsed('sidebar')}
      >
        <SidebarRightIcon />
      </button>
    {/if}
  </div>
{/if}

<style>
  .status-row {
    display: flex;
    align-items: stretch;
    gap: var(--panel-spacing);
    flex-shrink: 0;
    margin: 0 var(--panel-spacing) var(--panel-spacing);
  }

  .toggle {
    flex-shrink: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    width: 36px;
    height: var(--statusbar-height);
    background: var(--color-bg-primary);
    -webkit-backdrop-filter: var(--glass-blur);
    backdrop-filter: var(--glass-blur);
    border: 1px solid var(--color-border);
    border-radius: var(--panel-radius);
    color: var(--color-text-muted);
    opacity: var(--panel-opacity);
    transition:
      background var(--transition-fast),
      color var(--transition-fast);
  }
  .toggle:hover:not(:disabled) {
    background: var(--color-bg-hover);
    color: var(--color-text-primary);
  }
  .toggle.active {
    color: var(--color-accent);
  }
  /* Compact: on, but dimmer than fully expanded. */
  .toggle.half {
    color: color-mix(in srgb, var(--color-accent) 55%, var(--color-text-muted));
  }
  .toggle:disabled {
    color: var(--color-text-disabled);
    cursor: default;
  }

  .status-bar {
    container-type: inline-size;
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 10px;
    height: var(--statusbar-height);
    padding: 0 14px;
    background: var(--color-bg-primary);
    -webkit-backdrop-filter: var(--glass-blur);
    backdrop-filter: var(--glass-blur);
    border: 1px solid var(--color-border);
    border-radius: var(--panel-radius);
    font-size: var(--font-size-xs);
    font-family: var(--font-family-mono);
    color: var(--color-text-muted);
    opacity: var(--panel-opacity);
    overflow: hidden;
    white-space: nowrap;
  }

  .left,
  .right {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }
  .left {
    overflow: hidden;
  }
  .right {
    flex-shrink: 1;
    justify-content: flex-end;
  }

  .spacer {
    flex: 1;
    min-width: 0;
  }

  /* Always the full branch name: the other segments drop out first. */
  .branch {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }
  .dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    flex-shrink: 0;
    background: var(--color-success);
  }
  .dot.conflict {
    background: var(--color-warning);
  }
  .branch-name {
    color: var(--color-text-secondary);
    font-weight: var(--font-weight-medium);
    white-space: nowrap;
  }

  .item {
    flex-shrink: 0;
    color: var(--color-text-muted);
  }
  .item.faint {
    color: var(--color-text-disabled);
  }
  .item.accent {
    color: var(--color-accent);
  }
  .item.warn {
    color: var(--color-warning);
    text-transform: capitalize;
  }
  .item.err {
    flex-shrink: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--color-danger);
  }

  .dismiss {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 16px;
    height: 16px;
    flex-shrink: 0;
    border-radius: var(--radius-sm);
    color: var(--color-text-muted);
  }
  .dismiss:hover {
    background: var(--color-bg-hover);
    color: var(--color-text-primary);
  }

  /* Drop the less important segments as the bar narrows. */
  @container (max-width: 560px) {
    .hide-sm {
      display: none;
    }
  }
  @container (max-width: 400px) {
    .hide-xs {
      display: none;
    }
  }
</style>
