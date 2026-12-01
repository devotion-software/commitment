<script lang="ts">
  import type { RepoStore } from '$lib/stores/repo.svelte';
  import type { SubmoduleInfo } from '$lib/types';
  import SidebarSection from '$lib/components/ui/SidebarSection.svelte';
  import { useSidebarSections } from '$lib/stores/sidebarSections.svelte';
  import ContextMenu from '$lib/components/ui/ContextMenu.svelte';
  import CtxItem from '$lib/components/ui/CtxItem.svelte';
  import CtxSep from '$lib/components/ui/CtxSep.svelte';
  import { copyText } from '$lib/util/os';
  import { handleListKeydown, focusListItem } from '$lib/util/listNav';

  let { repo, adding = $bindable(false) }: { repo: RepoStore; adding?: boolean } = $props();
  let url = $state('');
  let subPath = $state('');
  let menu = $state<{ x: number; y: number; sm: SubmoduleInfo } | null>(null);

  function openMenu(e: MouseEvent, sm: SubmoduleInfo) {
    e.preventDefault();
    menu = { x: e.clientX, y: e.clientY, sm };
  }

  // Starting an add (from the sidebar's "+" menu) expands the section so the
  // form is visible even if the user had collapsed it.
  const sections = useSidebarSections();
  $effect(() => {
    if (adding) sections.setCollapsed('submodules', false);
  });

  // Arrow keys move a highlight; Enter updates the submodule (inits if needed).
  let listEl = $state<HTMLUListElement>();
  let cursor = $state(0);
  const cursorClamped = $derived(Math.min(cursor, Math.max(0, repo.submodules.length - 1)));
  function onKeydown(e: KeyboardEvent) {
    handleListKeydown(e, {
      count: repo.submodules.length,
      index: cursorClamped,
      select: (i) => {
        cursor = i;
        focusListItem(listEl, i);
      },
      activate: (i) => {
        const sm = repo.submodules[i];
        if (sm.initialized) repo.updateSubmodule(sm.name);
        else repo.initSubmodule(sm.name);
      },
    });
  }

  async function confirm() {
    if (!url.trim() || !subPath.trim()) return;
    await repo.addSubmodule(url.trim(), subPath.trim());
    url = '';
    subPath = '';
    adding = false;
  }
</script>

{#if repo.submodules.length > 0 || adding}
  <SidebarSection id="submodules" title="Submodules" count={repo.submodules.length}>
    {#if adding}
      <div class="add-form">
        <!-- svelte-ignore a11y_autofocus -->
        <input class="field" autofocus placeholder="Repository URL" bind:value={url} />
        <input class="field" placeholder="Path within this repo" bind:value={subPath} />
        <div class="add-actions">
          <button class="mini" onclick={() => (adding = false)}>Cancel</button>
          <button class="mini primary" disabled={repo.busy} onclick={confirm}>Add</button>
        </div>
      </div>
    {/if}

    <ul
      class="list"
      role="listbox"
      aria-label="Submodules"
      bind:this={listEl}
      onkeydown={onKeydown}
    >
      {#each repo.submodules as sm, i (sm.name)}
        <li class="row-item" oncontextmenu={(e) => openMenu(e, sm)}>
          <span
            class="item-name"
            role="option"
            aria-selected={cursorClamped === i}
            data-nav-index={i}
            tabindex={cursorClamped === i ? 0 : -1}
            title={`${sm.url ?? sm.path} — Enter to ${sm.initialized ? 'update' : 'init'}`}
          >
            {sm.path}
            {#if !sm.initialized}<span class="badge">uninit</span>{/if}
          </span>
          <span class="actions">
            {#if !sm.initialized}
              <button class="mini" disabled={repo.busy} onclick={() => repo.initSubmodule(sm.name)}
                >Init</button
              >
            {/if}
            <button class="mini" disabled={repo.busy} onclick={() => repo.updateSubmodule(sm.name)}
              >Update</button
            >
          </span>
        </li>
      {/each}
    </ul>
  </SidebarSection>
{/if}

{#if menu}
  {@const sm = menu.sm}
  <ContextMenu x={menu.x} y={menu.y} open onclose={() => (menu = null)}>
    {#if !sm.initialized}
      <CtxItem
        disabled={repo.busy}
        onclick={() => {
          repo.initSubmodule(sm.name);
          menu = null;
        }}>Init</CtxItem
      >
    {/if}
    <CtxItem
      disabled={repo.busy}
      onclick={() => {
        repo.updateSubmodule(sm.name);
        menu = null;
      }}>Update</CtxItem
    >
    <CtxSep />
    <CtxItem
      onclick={() => {
        copyText(sm.path, 'Path copied');
        menu = null;
      }}>Copy path</CtxItem
    >
    {#if sm.url}
      <CtxItem
        onclick={() => {
          copyText(sm.url as string, 'URL copied');
          menu = null;
        }}>Copy URL</CtxItem
      >
    {/if}
  </ContextMenu>
{/if}

<style>
  .add-form {
    display: flex;
    flex-direction: column;
    gap: var(--spacing-1);
    padding: 0 var(--spacing-2) var(--spacing-2);
  }
  .field {
    padding: var(--spacing-1) var(--spacing-2);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-sm);
    background: var(--color-bg-primary);
    font-size: var(--font-size-sm);
    -webkit-user-select: text;
    user-select: text;
  }
  .field:focus {
    outline: none;
    border-color: var(--color-accent);
  }
  .add-actions {
    display: flex;
    justify-content: flex-end;
    gap: var(--spacing-1);
  }
  .list {
    list-style: none;
  }
  .row-item {
    display: flex;
    align-items: center;
    gap: var(--spacing-1);
    padding: 0 var(--spacing-2) 0 var(--spacing-3);
    min-height: var(--row-height);
  }
  .item-name {
    flex: 1;
    display: flex;
    align-items: center;
    gap: var(--spacing-1);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-sm);
  }
  .badge {
    font-size: var(--font-size-xs);
    color: var(--color-warning);
    background: var(--color-warning-subtle);
    border-radius: var(--radius-sm);
    padding: 0 4px;
  }
  .actions {
    display: flex;
    gap: 2px;
    opacity: 0;
  }
  .row-item:hover .actions,
  .row-item:focus-within .actions {
    opacity: 1;
  }
  .mini {
    padding: 0 var(--spacing-2);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-sm);
    background: var(--color-bg-primary);
    font-size: var(--font-size-xs);
    color: var(--color-text-secondary);
  }
  .mini:hover:not(:disabled) {
    background: var(--color-bg-hover);
    color: var(--color-text-primary);
  }
  .mini.primary {
    background: var(--color-accent);
    color: var(--color-text-on-accent);
    border-color: transparent;
  }
  .mini:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }
</style>
