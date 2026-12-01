<script lang="ts">
  import type { RepoStore } from '$lib/stores/repo.svelte';
  import { usePanels, type RightTab } from '$lib/stores/panels.svelte';
  import PanelResizer from '$lib/components/ui/PanelResizer.svelte';
  import Sidebar from './Sidebar.svelte';
  import PrPanel from './PrPanel.svelte';

  /**
   * The single panel on the right: one floating shell with a tab strip, so
   * branches, pull requests (and whatever is added later) share one place
   * instead of each opening its own panel. To add a tab, extend `RightTab`
   * in the panels store and the `tabs` list below.
   */
  let {
    repo,
    fill = null,
  }: {
    repo: RepoStore;
    /** Single panel mode: fill the workspace showing only this tab. */
    fill?: RightTab | null;
  } = $props();

  const panels = usePanels();

  const tabs = $derived<{ id: RightTab; label: string; count?: number }[]>([
    { id: 'branches', label: 'Branches' },
    ...(repo.hasForge
      ? [{ id: 'prs' as const, label: 'Pull requests', count: repo.pullRequests.length }]
      : []),
  ]);

  // A remembered tab that isn't available here (e.g. pull requests in a repo
  // with no forge remote) falls back to the first tab.
  const active = $derived(
    fill ?? (tabs.some((t) => t.id === panels.rightTab) ? panels.rightTab : 'branches'),
  );
  const collapsed = $derived(!fill && panels.collapsed.sidebar);
  const showTabs = $derived(!fill && tabs.length > 1);
</script>

<aside
  class="right-panel"
  class:collapsed
  class:fill={!!fill}
  class:no-anim={panels.dragging}
  aria-label="Side panel"
  inert={collapsed}
>
  <div class="panel-clip">
    {#if showTabs}
      <div class="tabs" role="tablist" aria-label="Side panel">
        {#each tabs as tab (tab.id)}
          <button
            class="tab"
            class:active={active === tab.id}
            role="tab"
            id="right-tab-{tab.id}"
            aria-selected={active === tab.id}
            aria-controls="right-tabpanel"
            onclick={() => panels.setRightTab(tab.id)}
          >
            {tab.label}
            {#if tab.count}<span class="count">{tab.count}</span>{/if}
          </button>
        {/each}
      </div>
    {/if}

    <div
      class="tab-body"
      id="right-tabpanel"
      role={showTabs ? 'tabpanel' : undefined}
      aria-labelledby={showTabs ? `right-tab-${active}` : undefined}
    >
      {#if active === 'prs'}
        <PrPanel {repo} />
      {:else}
        <Sidebar {repo} detailed={fill === 'branches'} />
      {/if}
    </div>
  </div>
  {#if !collapsed && !fill}
    <PanelResizer panel="sidebar" edge="left" placement="border" label="Resize side panel" />
  {/if}
</aside>

<style>
  .right-panel {
    position: relative;
    display: flex;
    flex-direction: column;
    width: var(--sidebar-width);
    flex-shrink: 0;
    background: var(--color-bg-secondary);
    border: 1px solid var(--color-border);
    border-radius: var(--panel-radius);
    -webkit-backdrop-filter: var(--glass-blur);
    backdrop-filter: var(--glass-blur);
    opacity: var(--panel-opacity);
    transition:
      width var(--transition-panel),
      margin var(--transition-panel);
  }
  /* Collapse to zero width; the negative margin absorbs the now-empty flex gap
     on its left so the center panel slides flush to the edge. */
  .right-panel.collapsed {
    width: 0;
    border-width: 0;
    margin-left: calc(-1 * var(--panel-spacing));
  }
  /* Single panel mode: the whole workspace. */
  .right-panel.fill {
    flex: 1;
    width: auto;
    /* Stay window-wide: without this the wide branch table stretches the
       whole panel (filter included) off-screen instead of scrolling inside. */
    min-width: 0;
    transition: none;
  }
  /* Suppress the transition while a resize drag is tracking the pointer. */
  .right-panel.no-anim {
    transition: none;
  }

  .tabs {
    display: flex;
    gap: 2px;
    padding: var(--spacing-2) var(--spacing-2) 0;
  }

  .tab {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 28px;
    padding: 0 var(--spacing-2);
    border-radius: var(--radius-md);
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
    color: var(--color-text-muted);
    white-space: nowrap;
  }
  .tab:hover {
    background: var(--color-bg-hover);
    color: var(--color-text-primary);
  }
  .tab.active {
    background: var(--color-bg-active);
    color: var(--color-text-primary);
  }

  .count {
    min-width: 18px;
    padding: 0 5px;
    border-radius: 9px;
    background: var(--color-accent-subtle);
    color: var(--color-accent);
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
    text-align: center;
  }

  .tab-body {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-height: 0;
  }
</style>
