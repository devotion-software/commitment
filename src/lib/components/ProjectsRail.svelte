<script lang="ts">
  import { useProjects } from '$lib/stores/projects.svelte';
  import HomeIcon from '$lib/components/icons/HomeIcon.svelte';
  import FolderIcon from '$lib/components/icons/FolderIcon.svelte';
  import SidebarLeftIcon from '$lib/components/icons/SidebarLeftIcon.svelte';
  import PanelResizer from '$lib/components/ui/PanelResizer.svelte';
  import { usePanels } from '$lib/stores/panels.svelte';

  let {
    activePath,
    onOpen,
    onHome,
  }: {
    activePath: string | null;
    onOpen: (_path: string) => void;
    onHome: () => void;
  } = $props();

  const projects = useProjects();
  const panels = usePanels();
  const collapsed = $derived(panels.collapsed.rail);

  function initials(name: string): string {
    return name.slice(0, 2).toUpperCase();
  }
</script>

<nav class="rail" class:collapsed class:no-anim={panels.dragging} aria-label="Projects">
  <div class="rail-head">
    <button class="rail-btn home" title="Projects home" aria-label="Projects home" onclick={onHome}>
      <HomeIcon width={16} height={16} />
      {#if !collapsed}<span>Projects</span>{/if}
    </button>
    <button
      class="rail-collapse"
      title={collapsed ? 'Expand' : 'Collapse'}
      aria-label={collapsed ? 'Expand projects rail' : 'Collapse projects rail'}
      onclick={() => panels.toggleCollapsed('rail')}
    >
      <SidebarLeftIcon />
    </button>
  </div>

  <div class="rail-list">
    {#each projects.sections as section (section.group ? section.group.id : 'ungrouped')}
      {#if section.projects.length > 0}
        {#if section.group && !collapsed}
          <div class="rail-group">
            <FolderIcon width={11} height={11} />
            <span>{section.group.name}</span>
          </div>
        {/if}
        {#each section.projects as project (project.path)}
          <button
            class="rail-item"
            class:active={project.path === activePath}
            title={project.path}
            onclick={() => onOpen(project.path)}
          >
            {#if collapsed}
              <span class="rail-initials">{initials(project.name)}</span>
            {:else}
              <span class="rail-name">{project.name}</span>
            {/if}
          </button>
        {/each}
      {/if}
    {/each}
  </div>
  {#if !collapsed}
    <PanelResizer panel="rail" edge="right" label="Resize projects rail" />
  {/if}
</nav>

<style>
  .rail {
    position: relative;
    display: flex;
    flex-direction: column;
    width: var(--rail-width, 200px);
    flex-shrink: 0;
    background: var(--color-bg-secondary);
    border: 1px solid var(--color-border);
    border-radius: var(--panel-radius);
    opacity: var(--panel-opacity);
    overflow: hidden;
    transition: width var(--transition-md) ease;
  }
  .rail.collapsed {
    width: 48px;
  }
  .rail.no-anim {
    transition: none;
  }

  .rail-head {
    display: flex;
    align-items: center;
    gap: var(--spacing-1);
    padding: var(--spacing-2);
    border-bottom: 1px solid var(--color-border);
  }
  .rail.collapsed .rail-head {
    flex-direction: column;
  }

  .rail-btn.home {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    flex: 1;
    padding: var(--spacing-1) var(--spacing-2);
    border-radius: var(--radius-sm);
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
  }
  .rail-btn.home:hover {
    background: var(--color-bg-hover);
    color: var(--color-text-primary);
  }

  .rail-collapse {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 26px;
    height: 26px;
    border-radius: var(--radius-sm);
    color: var(--color-text-muted);
    flex-shrink: 0;
  }
  .rail-collapse:hover {
    background: var(--color-bg-hover);
    color: var(--color-text-primary);
  }

  .rail-list {
    flex: 1;
    overflow-y: auto;
    padding: var(--spacing-2);
    display: flex;
    flex-direction: column;
    gap: 1px;
  }

  .rail-group {
    display: flex;
    align-items: center;
    gap: var(--spacing-1);
    padding: var(--spacing-2) var(--spacing-1) var(--spacing-1);
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--color-text-muted);
  }

  .rail-item {
    display: flex;
    align-items: center;
    padding: var(--spacing-1) var(--spacing-2);
    border-radius: var(--radius-sm);
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
    text-align: left;
    border-left: 2px solid transparent;
  }
  .rail.collapsed .rail-item {
    justify-content: center;
    padding: var(--spacing-1);
  }
  .rail-item:hover {
    background: var(--color-bg-hover);
    color: var(--color-text-primary);
  }
  .rail-item.active {
    background: var(--color-bg-active);
    color: var(--color-text-primary);
    border-left-color: var(--color-accent);
  }

  .rail-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .rail-initials {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 26px;
    height: 26px;
    border-radius: var(--radius-sm);
    background: var(--color-bg-tertiary);
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
  }
</style>
