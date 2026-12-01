<script lang="ts">
  import type { TabsStore } from '$lib/stores/tabs.svelte';
  import ContextMenu from '$lib/components/ui/ContextMenu.svelte';
  import CtxItem from '$lib/components/ui/CtxItem.svelte';
  import CtxSep from '$lib/components/ui/CtxSep.svelte';
  import { copyText, revealPath } from '$lib/util/os';

  let {
    tabs,
    onOpenRepo,
    onCloseTab,
  }: { tabs: TabsStore; onOpenRepo?: () => void; onCloseTab?: (_id: string) => void } = $props();

  let menu = $state<{ x: number; y: number; id: string; path: string } | null>(null);

  function closeTab(id: string) {
    if (onCloseTab) onCloseTab(id);
    else tabs.close(id);
  }

  function closeOthers(id: string) {
    for (const t of [...tabs.tabs]) if (t.id !== id) closeTab(t.id);
  }
  function closeAll() {
    for (const t of [...tabs.tabs]) closeTab(t.id);
  }

  function openMenu(e: MouseEvent, id: string, path: string) {
    e.preventDefault();
    menu = { x: e.clientX, y: e.clientY, id, path };
  }
</script>

<div class="tab-bar" role="tablist" aria-label="Open repositories">
  {#each tabs.tabs as tab (tab.id)}
    <div
      class="tab"
      class:active={tab.id === tabs.activeId}
      role="tab"
      tabindex="0"
      aria-selected={tab.id === tabs.activeId}
      title={tab.path}
      onclick={() => tabs.select(tab.id)}
      oncontextmenu={(e) => openMenu(e, tab.id, tab.path)}
      onkeydown={(e) => {
        if (e.key === 'Enter' || e.key === ' ') {
          e.preventDefault();
          tabs.select(tab.id);
        }
      }}
    >
      <span class="tab-name">{tab.name}</span>
      <button
        class="tab-close"
        aria-label={`Close ${tab.name}`}
        title={`Close ${tab.name}`}
        onclick={(e) => {
          e.stopPropagation();
          closeTab(tab.id);
        }}
      >
        ×
      </button>
    </div>
  {/each}
  <button
    class="tab-add"
    aria-label="Open a repository"
    title="Open a repository"
    onclick={onOpenRepo}
  >
    +
  </button>
</div>

{#if menu}
  {@const m = menu}
  <ContextMenu x={m.x} y={m.y} open onclose={() => (menu = null)}>
    <CtxItem
      onclick={() => {
        closeTab(m.id);
        menu = null;
      }}>Close</CtxItem
    >
    <CtxItem
      disabled={tabs.tabs.length < 2}
      onclick={() => {
        closeOthers(m.id);
        menu = null;
      }}>Close others</CtxItem
    >
    <CtxItem
      onclick={() => {
        closeAll();
        menu = null;
      }}>Close all</CtxItem
    >
    <CtxSep />
    <CtxItem
      onclick={() => {
        copyText(m.path, 'Path copied');
        menu = null;
      }}>Copy path</CtxItem
    >
    <CtxItem
      onclick={() => {
        revealPath(m.path);
        menu = null;
      }}>Reveal in file manager</CtxItem
    >
  </ContextMenu>
{/if}

<style>
  .tab-bar {
    display: flex;
    align-items: stretch;
    height: var(--tabbar-height);
    background: var(--color-bg-secondary);
    /* Floating strip, matching the header: inset on top/left/right, the
       workspace's top padding supplies the gap below. */
    margin: var(--panel-spacing) var(--panel-spacing) 0;
    border: 1px solid var(--color-border);
    border-radius: var(--panel-radius);
    -webkit-backdrop-filter: var(--glass-blur);
    backdrop-filter: var(--glass-blur);
    opacity: var(--panel-opacity);
    padding: 0 var(--spacing-2);
    gap: var(--spacing-1);
    overflow-x: auto;
    overflow-y: hidden;
  }

  .tab {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    padding: 0 var(--spacing-2) 0 var(--spacing-3);
    min-width: 120px;
    max-width: 220px;
    border-radius: var(--radius-md) var(--radius-md) 0 0;
    color: var(--color-text-secondary);
    cursor: default;
    border-bottom: 2px solid transparent;
    transition: background var(--transition-fast);
  }

  .tab:hover {
    background: var(--color-bg-hover);
  }

  .tab.active {
    background: var(--color-bg-primary);
    color: var(--color-text-primary);
    border-bottom-color: var(--color-accent);
  }

  .tab-name {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
  }

  .tab-close {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 18px;
    height: 18px;
    border-radius: var(--radius-sm);
    color: var(--color-text-muted);
    font-size: 15px;
    line-height: 1;
  }

  .tab-close:hover {
    background: var(--color-bg-active);
    color: var(--color-text-primary);
  }

  .tab-add {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 28px;
    align-self: center;
    height: 24px;
    margin-left: var(--spacing-1);
    border-radius: var(--radius-sm);
    color: var(--color-text-muted);
    font-size: 16px;
  }

  .tab-add:hover {
    background: var(--color-bg-hover);
    color: var(--color-text-primary);
  }
</style>
