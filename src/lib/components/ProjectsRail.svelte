<script lang="ts">
  import { untrack } from 'svelte';
  import { useProjects } from '$lib/stores/projects.svelte';
  import type { RecentRepo } from '$lib/commands/config';
  import HomeIcon from '$lib/components/icons/HomeIcon.svelte';
  import FolderIcon from '$lib/components/icons/FolderIcon.svelte';
  import PanelResizer from '$lib/components/ui/PanelResizer.svelte';
  import ContextMenu from '$lib/components/ui/ContextMenu.svelte';
  import CtxItem from '$lib/components/ui/CtxItem.svelte';
  import CtxSep from '$lib/components/ui/CtxSep.svelte';
  import CtxSubmenuItem from '$lib/components/ui/CtxSubmenuItem.svelte';
  import { usePanels } from '$lib/stores/panels.svelte';
  import { copyText, revealPath } from '$lib/util/os';
  import { handleListKeydown, focusListItem } from '$lib/util/listNav';
  import { useProjectInfo } from '$lib/stores/projectInfo.svelte';
  import ProjectCard from '$lib/components/ProjectCard.svelte';
  import ReadmeDialog from '$lib/components/ReadmeDialog.svelte';

  let {
    activePath,
    onOpen,
    onHome,
    fill = false,
    onActivate,
  }: {
    activePath: string | null;
    onOpen: (_path: string) => void;
    onHome: () => void;
    /** Single panel mode: fill the workspace, always expanded. */
    fill?: boolean;
    /** A project was deliberately chosen (Enter / click), not just arrowed to. */
    onActivate?: () => void;
  } = $props();

  const projects = useProjects();
  const panels = usePanels();
  const collapsed = $derived(!fill && panels.collapsed.rail);
  const hidden = $derived(!fill && panels.railHidden);

  let menu = $state<{ x: number; y: number; project: RecentRepo } | null>(null);
  let readmeFor = $state<RecentRepo | null>(null);

  // Full-size (single panel) mode shows a detail card per project: refresh
  // their details each time it's shown, and pick up projects added meanwhile.
  const projectInfo = useProjectInfo();
  const projectPaths = $derived(projects.projects.map((p) => p.path).join('\n'));
  $effect(() => {
    if (!fill || !projectPaths) return;
    const paths = projectPaths.split('\n');
    // untrack: loading reads the cache it writes, which would re-run this.
    untrack(() => projectInfo.refreshAll(paths));
  });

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
  // Arrowing onto a project opens it — no Enter needed. A short pause first,
  // so running the cursor past several projects only opens the one you stop
  // on (each open loads the repository).
  let openTimer: ReturnType<typeof setTimeout> | undefined;
  function openSoon(path: string) {
    clearTimeout(openTimer);
    openTimer = setTimeout(() => {
      if (path !== activePath) onOpen(path);
    }, 180);
  }
  $effect(() => () => clearTimeout(openTimer));

  function onRailKeydown(e: KeyboardEvent) {
    // Cards flow left to right in a grid, so sideways arrows step through them too.
    if (fill && (e.key === 'ArrowLeft' || e.key === 'ArrowRight')) {
      const next = railIndex + (e.key === 'ArrowRight' ? 1 : -1);
      if (next >= 0 && next < railProjects.length) {
        e.preventDefault();
        railCursor = next;
        focusListItem(railEl, next);
        openSoon(railProjects[next].path);
      }
      return;
    }
    handleListKeydown(e, {
      count: railProjects.length,
      index: railIndex,
      select: (i) => {
        railCursor = i;
        focusListItem(railEl, i);
        openSoon(railProjects[i].path);
      },
      activate: (i) => {
        clearTimeout(openTimer);
        onOpen(railProjects[i].path);
        onActivate?.();
      },
    });
  }
</script>

<nav
  class="rail"
  class:collapsed
  class:hidden
  class:fill
  class:no-anim={panels.dragging}
  aria-label="Projects"
  aria-hidden={hidden ? 'true' : undefined}
  inert={hidden}
  data-focus-region="rail"
>
  <div class="panel-clip">
    <div class="rail-head">
      {#if fill}
        <!-- Single panel mode: this is the page title, not a way out (the repo
             menu still has Projects home). -->
        <h2 class="rail-title">
          Projects <span class="rail-count">{projects.projects.length}</span>
        </h2>
      {:else}
        <button
          class="rail-btn home"
          title="Projects home"
          aria-label="Projects home"
          onclick={onHome}
        >
          <HomeIcon width={16} height={16} />
          {#if !collapsed}<span>Projects</span>{/if}
        </button>
      {/if}
    </div>

    <div
      class="rail-list"
      role="listbox"
      aria-label="Projects"
      tabindex="-1"
      bind:this={railEl}
      onkeydown={onRailKeydown}
    >
      {#if fill}
        {#each projects.sections as section (section.group ? section.group.id : 'ungrouped')}
          {#if section.projects.length > 0}
            {#if section.group}
              <div class="rail-group card-group">
                <FolderIcon width={12} height={12} />
                <span>{section.group.name}</span>
              </div>
            {:else if projects.groups.length > 0}
              <div class="rail-group card-group"><span>Ungrouped</span></div>
            {/if}
            <div class="card-grid">
              {#each section.projects as project (project.path)}
                {@const idx = railIndexOf(project.path)}
                <ProjectCard
                  {project}
                  active={project.path === activePath}
                  navIndex={idx}
                  selected={railIndex === idx}
                  onOpen={() => {
                    onOpen(project.path);
                    onActivate?.();
                  }}
                  onMenu={(e) => openMenu(e, project)}
                  onReadme={() => (readmeFor = project)}
                />
              {/each}
            </div>
          {/if}
        {:else}
          <p class="cards-empty">No projects yet. Add one from Projects home.</p>
        {/each}
      {:else}
        {#each projects.sections as section, si (section.group ? section.group.id : 'ungrouped')}
          {#if section.projects.length > 0}
            {#if section.group}
              {#if collapsed}
                <!-- Collapsed: a folder glyph marks where each folder starts; its
                 name is in the tooltip. -->
                <div class="rail-group-mini" title={section.group.name}>
                  <FolderIcon width={12} height={12} />
                </div>
              {:else}
                <div class="rail-group">
                  <FolderIcon width={11} height={11} />
                  <span>{section.group.name}</span>
                </div>
              {/if}
            {:else if si > 0}
              <!-- Ungrouped projects after folders: a rule so they don't read as
               part of the last folder. -->
              <div class="rail-sep" role="separator"></div>
            {/if}
            {#each section.projects as project (project.path)}
              <button
                class="rail-item"
                class:active={project.path === activePath}
                data-nav-pill
                role="option"
                aria-selected={railIndex === railIndexOf(project.path)}
                data-nav-index={railIndexOf(project.path)}
                tabindex={railIndex === railIndexOf(project.path) ? 0 : -1}
                title={project.path}
                onclick={() => {
                  onOpen(project.path);
                  onActivate?.();
                }}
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
      {/if}
    </div>
  </div>
  {#if !collapsed && !hidden && !fill}
    <PanelResizer panel="rail" edge="right" placement="border" label="Resize projects rail" />
  {/if}
</nav>

{#if readmeFor}
  <ReadmeDialog
    path={readmeFor.path}
    projectName={readmeFor.name}
    onclose={() => (readmeFor = null)}
  />
{/if}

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
    transition:
      width var(--transition-panel),
      margin var(--transition-panel);
  }
  .rail.collapsed {
    width: 48px;
  }
  /* Hidden: slide to nothing; the negative margin absorbs the flex gap so the
     repo panels slide flush to the window edge. */
  .rail.hidden {
    width: 0;
    border-width: 0;
    margin-right: calc(-1 * var(--panel-spacing));
  }
  /* Single panel mode: the whole workspace. */
  .rail.fill {
    flex: 1;
    width: auto;
    transition: none;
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
  .rail-title {
    margin: 0;
    padding: var(--spacing-2) var(--spacing-2) 0;
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-semibold);
    color: var(--color-text-primary);
  }
  .rail-count {
    margin-left: var(--spacing-1);
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-normal);
    color: var(--color-text-muted);
  }

  .rail-btn.home:hover {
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
  .rail.fill .rail-list {
    padding: var(--spacing-2) var(--spacing-4) var(--spacing-4);
    gap: var(--spacing-2);
  }

  /* Single panel mode: a grid of detail cards. */
  .card-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(380px, 1fr));
    gap: var(--spacing-3);
    margin-bottom: var(--spacing-2);
  }
  .card-group {
    padding-top: var(--spacing-3);
  }
  .card-group:first-child {
    padding-top: 0;
  }
  .cards-empty {
    margin: var(--spacing-6) auto;
    color: var(--color-text-muted);
    font-size: var(--font-size-sm);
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

  .rail-group-mini {
    display: flex;
    justify-content: center;
    padding: var(--spacing-2) 0 2px;
    color: var(--color-text-muted);
  }
  .rail-group-mini:first-child {
    padding-top: 0;
  }

  .rail-sep {
    height: 1px;
    margin: var(--spacing-2) var(--spacing-1);
    background: var(--color-border);
  }

  .rail-item {
    display: flex;
    align-items: center;
    padding: var(--spacing-1) var(--spacing-2);
    border-radius: var(--radius-sm);
    color: var(--color-text-secondary);
    font-size: var(--font-size-md);
    text-align: left;
    position: relative;
  }
  .rail.collapsed .rail-item {
    justify-content: center;
    padding: var(--spacing-1);
  }
  .rail-item:hover {
    background: var(--color-bg-hover);
    color: var(--color-text-primary);
  }
  /* The open project: stronger text and a short accent pill on the left edge.
     Keyboard focus is shown separately by the shared list styles (a tint), so
     the two never stack into a double bar. */
  .rail-item.active {
    color: var(--color-text-primary);
    font-weight: var(--font-weight-medium);
  }
  .rail-item.active::before {
    content: '';
    position: absolute;
    left: 0;
    top: 50%;
    width: 3px;
    height: 14px;
    border-radius: 2px;
    background: var(--color-accent);
    transform: translateY(-50%);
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
