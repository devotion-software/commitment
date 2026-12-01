<script lang="ts">
  import { useProjects } from '$lib/stores/projects.svelte';
  import { useRepo, type RepoStore } from '$lib/stores/repo.svelte';
  import type { ProjectGroup, RecentRepo } from '$lib/commands/config';
  import ConfirmDialog from '$lib/components/ui/ConfirmDialog.svelte';
  import ContextMenu from '$lib/components/ui/ContextMenu.svelte';
  import CtxItem from '$lib/components/ui/CtxItem.svelte';
  import CtxSep from '$lib/components/ui/CtxSep.svelte';
  import CtxSubmenuItem from '$lib/components/ui/CtxSubmenuItem.svelte';
  import RepoSettingsDialog from '$lib/components/RepoSettingsDialog.svelte';
  import { copyText, revealPath } from '$lib/util/os';
  import ChevronIcon from '$lib/components/icons/ChevronIcon.svelte';
  import FolderIcon from '$lib/components/icons/FolderIcon.svelte';
  import FolderPlusIcon from '$lib/components/icons/FolderPlusIcon.svelte';
  import PlusIcon from '$lib/components/icons/PlusIcon.svelte';
  import CloseIcon from '$lib/components/icons/CloseIcon.svelte';
  import GearIcon from '$lib/components/icons/GearIcon.svelte';
  import PencilSmIcon from '$lib/components/icons/PencilSmIcon.svelte';
  import TrashSmIcon from '$lib/components/icons/TrashSmIcon.svelte';
  import DragHandleIcon from '$lib/components/icons/DragHandleIcon.svelte';

  let {
    onOpen,
    onAddRepo,
    onNewRepo,
    onClone,
  }: {
    onOpen: (_path: string) => void;
    onAddRepo: () => void;
    onNewRepo: () => void;
    onClone: () => void;
  } = $props();

  const projects = useProjects();

  // Section collapse state, keyed by group id or 'ungrouped'.
  let collapsed = $state<Record<string, boolean>>({});
  let renamingId = $state<number | null>(null);
  let renameValue = $state('');
  let dragPath = $state<string | null>(null);
  let dragOverKey = $state<string | null>(null);
  // Id of the folder currently being dragged to reorder (null = dragging a project).
  let dragGroupId = $state<number | null>(null);
  let pendingDeleteGroup = $state<ProjectGroup | null>(null);

  let cardMenu = $state<{ x: number; y: number; project: RecentRepo } | null>(null);
  let folderMenu = $state<{ x: number; y: number; group: ProjectGroup } | null>(null);

  // Repository-settings dialog, opened per-project from the card button or menu.
  let settingsRepo = $state<RepoStore | null>(null);
  let settingsOpen = $state(false);

  function openRepoSettings(path: string) {
    const repo = useRepo(path);
    settingsRepo = repo;
    settingsOpen = true;
    // The backend opens the repo on demand, but signing + LFS state only loads
    // during a full refresh — pull it in here so the dialog isn't blank for a
    // repo that isn't currently open in a tab.
    if (!repo.loadedOnce) repo.loadAdvanced();
  }

  function openCardMenu(e: MouseEvent, project: RecentRepo) {
    e.preventDefault();
    folderMenu = null;
    cardMenu = { x: e.clientX, y: e.clientY, project };
  }
  function openFolderMenu(e: MouseEvent, group: ProjectGroup) {
    e.preventDefault();
    cardMenu = null;
    folderMenu = { x: e.clientX, y: e.clientY, group };
  }

  function keyOf(group: ProjectGroup | null): string {
    return group ? `g${group.id}` : 'ungrouped';
  }

  function relTime(epochSeconds: number): string {
    const secs = Math.floor(Date.now() / 1000) - epochSeconds;
    if (secs < 60) return 'just now';
    const mins = Math.floor(secs / 60);
    if (mins < 60) return `${mins}m ago`;
    const hrs = Math.floor(mins / 60);
    if (hrs < 24) return `${hrs}h ago`;
    const days = Math.floor(hrs / 24);
    if (days < 30) return `${days}d ago`;
    const months = Math.floor(days / 30);
    if (months < 12) return `${months}mo ago`;
    return `${Math.floor(months / 12)}y ago`;
  }

  async function addFolder() {
    const id = await projects.createGroup('New folder');
    // Immediately enter rename mode on the fresh folder.
    startRename({ id, name: 'New folder', sortOrder: 0 });
  }

  function startRename(group: ProjectGroup) {
    renamingId = group.id;
    renameValue = group.name;
  }

  async function commitRename() {
    if (renamingId != null) await projects.renameGroup(renamingId, renameValue);
    renamingId = null;
  }

  async function onDrop(e: DragEvent, group: ProjectGroup | null) {
    e.preventDefault();
    dragOverKey = null;
    // Reordering a folder onto another folder.
    if (dragGroupId != null) {
      const dragged = dragGroupId;
      dragGroupId = null;
      if (group) await projects.moveGroupBefore(dragged, group.id);
      return;
    }
    // Otherwise a project card was dropped into this section.
    const path = e.dataTransfer?.getData('text/plain') || dragPath;
    dragPath = null;
    if (path) await projects.moveToGroup(path, group?.id ?? null);
  }
</script>

<div class="projects-home">
  <header class="ph-header">
    <div class="ph-title">
      <h1>Projects</h1>
      <span class="ph-count">{projects.projects.length}</span>
    </div>
    <div class="ph-actions">
      <button class="ph-btn" onclick={addFolder}>
        <FolderPlusIcon width={14} height={14} /> New folder
      </button>
      <button class="ph-btn" onclick={onClone}>Clone…</button>
      <button class="ph-btn" onclick={onNewRepo}>Create repository…</button>
      <button class="ph-btn primary" onclick={onAddRepo}>
        <PlusIcon width={14} height={14} /> Add repository…
      </button>
    </div>
  </header>

  {#if projects.projects.length === 0 && projects.groups.length === 0}
    <div class="ph-empty">
      <p>No projects yet.</p>
      <p class="muted">Add a repository to keep it here for one-click access.</p>
    </div>
  {/if}

  <div class="ph-sections">
    {#each projects.sections as section (keyOf(section.group))}
      {@const key = keyOf(section.group)}
      {@const isOpen = !collapsed[key]}
      <section
        class="ph-section"
        class:drag-over={dragOverKey === key && dragGroupId === null}
        class:reorder-target={dragOverKey === key && dragGroupId !== null && section.group != null}
        ondragover={(e) => {
          e.preventDefault();
          if (e.dataTransfer) e.dataTransfer.dropEffect = 'move';
          dragOverKey = key;
        }}
        ondragleave={(e) => {
          // Moving between cards inside the section fires dragleave too;
          // only clear the highlight when the pointer really leaves it.
          const to = e.relatedTarget as Node | null;
          if (to && (e.currentTarget as HTMLElement).contains(to)) return;
          if (dragOverKey === key) dragOverKey = null;
        }}
        ondrop={(e) => onDrop(e, section.group)}
        role="group"
        aria-label={section.group ? section.group.name : 'Ungrouped projects'}
      >
        <div
          class="ph-section-head"
          oncontextmenu={section.group
            ? (e) => openFolderMenu(e, section.group as ProjectGroup)
            : null}
          role="presentation"
        >
          {#if section.group}
            <span
              class="ph-drag"
              role="button"
              aria-label={`Drag to reorder ${(section.group as ProjectGroup).name}`}
              tabindex="-1"
              title="Drag to reorder folder"
              draggable="true"
              ondragstart={(e) => {
                dragGroupId = (section.group as ProjectGroup).id;
                e.dataTransfer?.setData('application/x-folder', String(dragGroupId));
              }}
              ondragend={() => (dragGroupId = null)}
            >
              <DragHandleIcon />
            </span>
          {:else}
            <span class="ph-drag-spacer"></span>
          {/if}
          <button
            class="ph-collapse"
            aria-label={isOpen ? 'Collapse folder' : 'Expand folder'}
            aria-expanded={isOpen}
            onclick={() => (collapsed[key] = isOpen)}
          >
            <ChevronIcon direction={isOpen ? 'down' : 'right'} width={13} height={13} />
          </button>
          {#if section.group}
            <FolderIcon width={13} height={13} />
          {/if}
          {#if renamingId === section.group?.id}
            <!-- svelte-ignore a11y_autofocus -->
            <input
              class="ph-rename"
              autofocus
              bind:value={renameValue}
              onblur={commitRename}
              onkeydown={(e) => {
                if (e.key === 'Enter') commitRename();
                else if (e.key === 'Escape') renamingId = null;
              }}
            />
          {:else}
            <span class="ph-section-name">{section.group ? section.group.name : 'Ungrouped'}</span>
          {/if}
          <span class="ph-section-count">{section.projects.length}</span>
          {#if section.group}
            <div class="ph-section-tools">
              <button
                class="ph-icon-btn"
                title="Rename folder"
                aria-label="Rename folder"
                onclick={() => startRename(section.group as ProjectGroup)}
              >
                <PencilSmIcon width={13} height={13} />
              </button>
              <button
                class="ph-icon-btn danger"
                title="Delete folder"
                aria-label="Delete folder"
                onclick={() => (pendingDeleteGroup = section.group)}
              >
                <TrashSmIcon width={13} height={13} />
              </button>
            </div>
          {/if}
        </div>

        {#if isOpen}
          <div class="ph-grid">
            {#each section.projects as project (project.path)}
              <div
                class="ph-card"
                class:dragging={dragPath === project.path}
                role="button"
                tabindex="0"
                draggable="true"
                ondragstart={(e) => {
                  dragPath = project.path;
                  if (e.dataTransfer) {
                    e.dataTransfer.effectAllowed = 'move';
                    e.dataTransfer.setData('text/plain', project.path);
                  }
                }}
                ondragend={() => (dragPath = null)}
                onclick={() => onOpen(project.path)}
                oncontextmenu={(e) => openCardMenu(e, project)}
                onkeydown={(e) => {
                  if (e.key === 'Enter' || e.key === ' ') {
                    e.preventDefault();
                    onOpen(project.path);
                  }
                }}
                title={project.path}
              >
                <div class="ph-card-body">
                  <span class="ph-card-name">{project.name}</span>
                  <span class="ph-card-path">{project.path}</span>
                </div>
                <div class="ph-card-meta">
                  <span class="ph-card-time">{relTime(project.lastOpened)}</span>
                  <button
                    class="ph-settings"
                    title="Repository settings"
                    aria-label={`Settings for ${project.name}`}
                    onclick={(e) => {
                      e.stopPropagation();
                      openRepoSettings(project.path);
                    }}
                  >
                    <GearIcon width={13} height={13} />
                  </button>
                  <button
                    class="ph-remove"
                    title="Remove from list (does not delete the repository)"
                    aria-label={`Remove ${project.name} from list`}
                    onclick={(e) => {
                      e.stopPropagation();
                      projects.remove(project.path);
                    }}
                  >
                    <CloseIcon width={12} height={12} />
                  </button>
                </div>
              </div>
            {:else}
              <p class="ph-section-empty">
                {section.group ? 'Drag projects here.' : 'No ungrouped projects.'}
              </p>
            {/each}
          </div>
        {/if}
      </section>
    {/each}
  </div>
</div>

{#if cardMenu}
  {@const p = cardMenu.project}
  <ContextMenu x={cardMenu.x} y={cardMenu.y} open onclose={() => (cardMenu = null)}>
    <CtxItem
      onclick={() => {
        onOpen(p.path);
        cardMenu = null;
      }}>Open</CtxItem
    >
    <CtxSep />
    <CtxItem
      onclick={() => {
        openRepoSettings(p.path);
        cardMenu = null;
      }}>Repository settings…</CtxItem
    >
    <CtxSep />
    <CtxItem
      onclick={() => {
        revealPath(p.path);
        cardMenu = null;
      }}>Reveal in file manager</CtxItem
    >
    <CtxItem
      onclick={() => {
        copyText(p.path, 'Path copied');
        cardMenu = null;
      }}>Copy path</CtxItem
    >
    <CtxSubmenuItem label="Move to folder">
      {#each projects.groups as g (g.id)}
        <CtxItem
          disabled={(p.groupId ?? null) === g.id}
          onclick={() => {
            projects.moveToGroup(p.path, g.id);
            cardMenu = null;
          }}>{g.name}</CtxItem
        >
      {/each}
      {#if projects.groups.length > 0}<CtxSep />{/if}
      <CtxItem
        disabled={(p.groupId ?? null) === null}
        onclick={() => {
          projects.moveToGroup(p.path, null);
          cardMenu = null;
        }}>Ungrouped</CtxItem
      >
    </CtxSubmenuItem>
    <CtxSep />
    <CtxItem
      danger
      onclick={() => {
        projects.remove(p.path);
        cardMenu = null;
      }}>Remove from list</CtxItem
    >
  </ContextMenu>
{/if}

{#if folderMenu}
  {@const g = folderMenu.group}
  <ContextMenu x={folderMenu.x} y={folderMenu.y} open onclose={() => (folderMenu = null)}>
    <CtxItem
      onclick={() => {
        startRename(g);
        folderMenu = null;
      }}>Rename folder</CtxItem
    >
    <CtxItem
      onclick={() => {
        addFolder();
        folderMenu = null;
      }}>New folder</CtxItem
    >
    <CtxSep />
    <CtxItem
      danger
      onclick={() => {
        pendingDeleteGroup = g;
        folderMenu = null;
      }}>Delete folder</CtxItem
    >
  </ContextMenu>
{/if}

{#if settingsRepo}
  <RepoSettingsDialog repo={settingsRepo} bind:open={settingsOpen} />
{/if}

{#if pendingDeleteGroup}
  <ConfirmDialog
    title="Delete folder?"
    message={`Delete “${pendingDeleteGroup.name}”? Its projects move back to Ungrouped — the repositories on disk are untouched.`}
    confirmText="Delete folder"
    danger
    onconfirm={() => {
      if (pendingDeleteGroup) projects.deleteGroup(pendingDeleteGroup.id);
      pendingDeleteGroup = null;
    }}
    oncancel={() => (pendingDeleteGroup = null)}
  />
{/if}

<style>
  .projects-home {
    flex: 1;
    overflow-y: auto;
    padding: var(--spacing-6) var(--spacing-8);
    display: flex;
    flex-direction: column;
    gap: var(--spacing-5);
    /* Floating panel (fills the workspace on the home screen). */
    background: var(--color-bg-primary);
    border: 1px solid var(--color-border);
    border-radius: var(--panel-radius);
    -webkit-backdrop-filter: var(--glass-blur);
    backdrop-filter: var(--glass-blur);
    opacity: var(--panel-opacity);
  }

  .ph-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--spacing-4);
    flex-wrap: wrap;
  }

  .ph-title {
    display: flex;
    align-items: baseline;
    gap: var(--spacing-2);
  }
  .ph-title h1 {
    font-size: 22px;
    font-weight: var(--font-weight-semibold);
  }
  .ph-count {
    font-size: var(--font-size-sm);
    color: var(--color-text-muted);
  }

  .ph-actions {
    display: flex;
    gap: var(--spacing-2);
    flex-wrap: wrap;
  }
  .ph-btn {
    display: inline-flex;
    align-items: center;
    gap: var(--spacing-1);
    padding: var(--spacing-2) var(--spacing-3);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-md);
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
    transition:
      background var(--transition-fast),
      color var(--transition-fast);
  }
  .ph-btn:hover {
    background: var(--color-bg-hover);
    color: var(--color-text-primary);
  }
  .ph-btn.primary {
    background: var(--color-accent);
    border-color: transparent;
    color: var(--color-text-on-accent);
  }
  .ph-btn.primary:hover {
    background: var(--color-accent-hover);
  }

  .ph-empty {
    text-align: center;
    padding: var(--spacing-8) 0;
  }
  .ph-empty .muted,
  .muted {
    color: var(--color-text-muted);
    font-size: var(--font-size-sm);
  }

  .ph-sections {
    display: flex;
    flex-direction: column;
    gap: var(--spacing-4);
  }

  .ph-section {
    border: 1px solid transparent;
    border-radius: var(--radius-md);
    transition: border-color var(--transition-fast);
  }
  .ph-section.drag-over {
    border-color: var(--color-accent);
    background: var(--color-bg-hover);
  }
  .ph-section.reorder-target {
    border-top-color: var(--color-accent);
    border-top-width: 2px;
  }

  .ph-drag {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 16px;
    color: var(--color-text-muted);
    cursor: grab;
    opacity: 0;
    transition: opacity var(--transition-fast);
  }
  .ph-drag:active {
    cursor: grabbing;
  }
  .ph-section-head:hover .ph-drag {
    opacity: 1;
  }
  .ph-drag-spacer {
    width: 16px;
    flex-shrink: 0;
  }

  .ph-section-head {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    padding: var(--spacing-1) var(--spacing-2);
    color: var(--color-text-secondary);
  }
  .ph-section-head:hover .ph-section-tools {
    opacity: 1;
  }

  .ph-collapse {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 18px;
    height: 18px;
    color: var(--color-text-muted);
    border-radius: var(--radius-sm);
  }
  .ph-collapse:hover {
    background: var(--color-bg-hover);
  }

  .ph-section-name {
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-semibold);
    letter-spacing: 0.02em;
  }
  .ph-section-count {
    font-size: var(--font-size-xs);
    color: var(--color-text-muted);
  }
  .ph-rename {
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-semibold);
    padding: 1px var(--spacing-1);
    border: 1px solid var(--color-accent);
    border-radius: var(--radius-sm);
    background: var(--color-bg-primary);
    color: var(--color-text-primary);
  }

  .ph-section-tools {
    display: flex;
    gap: 2px;
    margin-left: auto;
    opacity: 0;
    transition: opacity var(--transition-fast);
  }
  .ph-icon-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 22px;
    height: 22px;
    border-radius: var(--radius-sm);
    color: var(--color-text-muted);
  }
  .ph-icon-btn:hover {
    background: var(--color-bg-hover);
    color: var(--color-text-primary);
  }
  .ph-icon-btn.danger:hover {
    color: var(--color-danger, #e5534b);
  }

  .ph-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(240px, 1fr));
    gap: var(--spacing-2);
    padding: var(--spacing-1) var(--spacing-2) var(--spacing-2) 26px;
  }

  .ph-card {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--spacing-2);
    padding: var(--spacing-2) var(--spacing-3);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-md);
    background: var(--color-bg-secondary);
    cursor: pointer;
    transition:
      border-color var(--transition-fast),
      background var(--transition-fast);
  }
  .ph-card:hover {
    border-color: var(--color-border-strong);
    background: var(--color-bg-primary);
  }
  /* Keyboard focus: an accent border plus a soft halo that follows the card's
     rounded corners, instead of the default offset outline. */
  .ph-card:focus-visible {
    outline: none;
    border-color: var(--color-accent);
    background: var(--color-bg-primary);
    box-shadow: 0 0 0 3px var(--color-accent-subtle);
  }
  .ph-card:focus-visible .ph-remove,
  .ph-card:focus-visible .ph-settings {
    opacity: 1;
  }
  .ph-card:hover .ph-remove,
  .ph-card:hover .ph-settings {
    opacity: 1;
  }
  .ph-card.dragging {
    opacity: 0.4;
  }

  .ph-card-body {
    display: flex;
    flex-direction: column;
    gap: 1px;
    min-width: 0;
  }
  .ph-card-name {
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
    color: var(--color-text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .ph-card-path {
    font-size: var(--font-size-xs);
    color: var(--color-text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    direction: rtl;
    text-align: left;
  }

  .ph-card-meta {
    display: flex;
    align-items: center;
    gap: var(--spacing-1);
    flex-shrink: 0;
  }
  .ph-card-time {
    font-size: var(--font-size-xs);
    color: var(--color-text-muted);
    white-space: nowrap;
  }
  .ph-remove,
  .ph-settings {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 20px;
    height: 20px;
    border-radius: var(--radius-sm);
    color: var(--color-text-muted);
    opacity: 0;
    transition: opacity var(--transition-fast);
  }
  .ph-remove:hover,
  .ph-settings:hover {
    background: var(--color-bg-active);
    color: var(--color-text-primary);
  }

  .ph-section-empty {
    grid-column: 1 / -1;
    font-size: var(--font-size-sm);
    color: var(--color-text-muted);
    padding: var(--spacing-2);
  }
</style>
