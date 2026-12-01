<script lang="ts">
  import { useProjects } from '$lib/stores/projects.svelte';
  import type { RecentRepo } from '$lib/commands/config';
  import HomeIcon from '$lib/components/icons/HomeIcon.svelte';
  import FolderIcon from '$lib/components/icons/FolderIcon.svelte';
  import SidebarLeftIcon from '$lib/components/icons/SidebarLeftIcon.svelte';
  import PanelResizer from '$lib/components/ui/PanelResizer.svelte';
  import ContextMenu from '$lib/components/ui/ContextMenu.svelte';
  import CtxItem from '$lib/components/ui/CtxItem.svelte';
  import CtxSep from '$lib/components/ui/CtxSep.svelte';
  import CtxSubmenuItem from '$lib/components/ui/CtxSubmenuItem.svelte';
  import { usePanels } from '$lib/stores/panels.svelte';
  import { copyText, revealPath } from '$lib/util/os';
  import { handleListKeydown, focusListItem } from '$lib/util/listNav';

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

  let menu = $state<{ x: number; y: number; project: RecentRepo } | null>(null);

  function openMenu(e: MouseEvent, project: RecentRepo) {
    e.preventDefault();
    menu = { x: e.clientX, y: e.clientY, project };
  }

  function initials(name: string): string {
    return name.slice(0, 2).toUpperCase();
  }

  // ── Keyboard navigation (GitFox-style arrow movement) ───────────────────────
  // Projects render flattened across their groups; index against that flat list.
  let railEl = $state<HTMLDivElement>();
  let railCursor = $state(-1);
  const railProjects = $derived(projects.sections.flatMap((s) => s.projects));
  function railIndexOf(path: string | null): number {
    return path == null ? -1 : railProjects.findIndex((p) => p.path === path);
  }
  // Before the user arrows, the highlight tracks the open project; after, the cursor.
  const railIndex = $derived(
    railCursor >= 0
      ? Math.min(railCursor, Math.max(0, railProjects.length - 1))
      : Math.max(0, railIndexOf(activePath)),
  );
  function onRailKeydown(e: KeyboardEvent) {
    handleListKeydown(e, {
      count: railProjects.length,
      index: railIndex,
      select: (i) => {
        railCursor = i;
        focusListItem(railEl, i);
      },
      activate: (i) => onOpen(railProjects[i].path),
    });
  }
</script>

<nav
  class="rail"
  class:collapsed
  class:no-anim={panels.dragging}
  aria-label="Projects"
  data-focus-region="rail"
>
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

  <div
    class="rail-list"
    role="listbox"
    aria-label="Projects"
    tabindex="-1"
    bind:this={railEl}
    onkeydown={onRailKeydown}
  >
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
            role="option"
            aria-selected={railIndex === railIndexOf(project.path)}
            data-nav-index={railIndexOf(project.path)}
            tabindex={railIndex === railIndexOf(project.path) ? 0 : -1}
            title={project.path}
            onclick={() => onOpen(project.path)}
            oncontextmenu={(e) => openMenu(e, project)}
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

{#if menu}
  {@const p = menu.project}
  <ContextMenu x={menu.x} y={menu.y} open onclose={() => (menu = null)}>
    <CtxItem
      onclick={() => {
        onOpen(p.path);
        menu = null;
      }}>Open</CtxItem
    >
    <CtxSep />
    <CtxItem
      onclick={() => {
        revealPath(p.path);
        menu = null;
      }}>Reveal in file manager</CtxItem
    >
    <CtxItem
      onclick={() => {
        copyText(p.path, 'Path copied');
        menu = null;
      }}>Copy path</CtxItem
    >
    <CtxSubmenuItem label="Move to folder">
      {#each projects.groups as g (g.id)}
        <CtxItem
          disabled={(p.groupId ?? null) === g.id}
          onclick={() => {
            projects.moveToGroup(p.path, g.id);
            menu = null;
          }}>{g.name}</CtxItem
        >
      {/each}
      {#if projects.groups.length > 0}<CtxSep />{/if}
      <CtxItem
        disabled={(p.groupId ?? null) === null}
        onclick={() => {
          projects.moveToGroup(p.path, null);
          menu = null;
        }}>Ungrouped</CtxItem
      >
    </CtxSubmenuItem>
    <CtxSep />
    <CtxItem
      danger
      onclick={() => {
        projects.remove(p.path);
        menu = null;
      }}>Remove from list</CtxItem
    >
  </ContextMenu>
{/if}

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
    -webkit-backdrop-filter: var(--glass-blur);
    backdrop-filter: var(--glass-blur);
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
    font-size: var(--font-size-md);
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
