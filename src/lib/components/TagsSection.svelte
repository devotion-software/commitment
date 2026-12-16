<!--
  TagsSection — the repository's tags, newest first: the commit each marks and
  an annotated tag's message. Clicking one (or arrowing to it) shows its commit
  in the details panel. Enter (or Check out) looks at the code as
  tagged; the menu shows it in History, pushes it to the remote or deletes it
  there, and deletes it here (⌘⌫, asking first).
-->
<script lang="ts">
  import { onMount } from 'svelte';
  import type { RepoStore } from '$lib/stores/repo.svelte';
  import type { TagInfo } from '$lib/commands/git';
  import SidebarSection from '$lib/components/ui/SidebarSection.svelte';
  import ConfirmDialog from '$lib/components/ui/ConfirmDialog.svelte';
  import ContextMenu from '$lib/components/ui/ContextMenu.svelte';
  import CtxItem from '$lib/components/ui/CtxItem.svelte';
  import CtxSep from '$lib/components/ui/CtxSep.svelte';
  import { copyText } from '$lib/util/os';
  import { relTime } from '$lib/util/time';
  import { handleListKeydown, focusListItem } from '$lib/util/listNav';
  import { useToast } from '$lib/stores/toast.svelte';

  let {
    repo,
    selected = null,
    onselect,
  }: {
    repo: RepoStore;
    /** The tag whose commit the details panel shows, if any. */
    selected?: string | null;
    /** A tag clicked or arrowed to: show its commit. */
    onselect?: (_tag: TagInfo) => void;
  } = $props();
  const toast = useToast();

  onMount(() => void repo.loadTags());

  const tags = $derived(repo.tags ?? []);
  const remote = $derived(repo.remotes.length ? repo.syncRemote : null);

  let pendingDelete = $state<TagInfo | null>(null);
  let menu = $state<{ x: number; y: number; tag: TagInfo } | null>(null);

  let listEl = $state<HTMLUListElement>();
  let cursor = $state(0);
  const cursorClamped = $derived(Math.min(cursor, Math.max(0, tags.length - 1)));

  function onKeydown(e: KeyboardEvent) {
    const t = tags[cursorClamped];
    if (
      t &&
      (e.key === 'Backspace' || e.key === 'Delete') &&
      (e.metaKey || e.ctrlKey) &&
      !repo.busy
    ) {
      e.preventDefault();
      pendingDelete = t;
      return;
    }
    handleListKeydown(e, {
      count: tags.length,
      index: cursorClamped,
      select: (i) => {
        cursor = i;
        focusListItem(listEl, i);
        if (tags[i]) onselect?.(tags[i]);
      },
      activate: (i) => void checkout(tags[i]),
    });
  }

  async function run(fn: () => Promise<void>, done: string) {
    // Started before the menu closes: its tag is read from the menu.
    const p = fn();
    menu = null;
    try {
      await p;
      toast.addToast(done, 'success', 2500);
    } catch {
      // Shown by the store.
    }
  }

  const checkout = (t: TagInfo) =>
    run(() => repo.checkoutTag(t.name), `Looking at ${t.name} (not on a branch).`);
</script>

{#if tags.length > 0}
  <SidebarSection id="tags" title="Tags" count={tags.length}>
    <ul class="list" role="listbox" aria-label="Tags" bind:this={listEl} onkeydown={onKeydown}>
      {#each tags as t, i (t.name)}
        <li
          class="row-item"
          class:shown={selected === t.name}
          oncontextmenu={(e) => {
            e.preventDefault();
            cursor = i;
            menu = { x: e.clientX, y: e.clientY, tag: t };
          }}
        >
          <span
            class="item"
            role="option"
            aria-selected={cursorClamped === i}
            data-nav-index={i}
            tabindex={cursorClamped === i ? 0 : -1}
            title="{t.name} — Enter to check it out"
            onclick={() => {
              cursor = i;
              onselect?.(t);
            }}
            onkeydown={() => {}}
          >
            <span class="line1">
              <span class="wt-branch mono">{t.name}</span>
              <span class="badge mono">{t.target.slice(0, 7)}</span>
              <span class="state">{relTime(t.timestamp)}</span>
            </span>
            {#if t.message}<span class="path">{t.message}</span>{/if}
          </span>
          <span class="row-actions">
            <button class="mini" disabled={repo.busy} onclick={() => checkout(t)}>Check out</button>
          </span>
        </li>
      {/each}
    </ul>
  </SidebarSection>
{/if}

{#if menu}
  {@const t = menu.tag}
  <ContextMenu x={menu.x} y={menu.y} open onclose={() => (menu = null)}>
    <CtxItem disabled={repo.busy} shortcut="Enter" onclick={() => checkout(t)}
      >Check out (look at it)</CtxItem
    >
    <CtxItem
      onclick={() => {
        void repo.history.revealCommit(t.target);
        menu = null;
      }}>Show in History</CtxItem
    >
    <CtxItem
      onclick={() => {
        copyText(t.name, 'Tag name copied');
        menu = null;
      }}>Copy tag name</CtxItem
    >
    {#if remote}
      <CtxSep />
      <CtxItem
        disabled={repo.busy}
        onclick={() => run(() => repo.pushTag(t.name), `Pushed ${t.name} to ${remote}.`)}
        >Push to {remote}</CtxItem
      >
      <CtxItem
        disabled={repo.busy}
        onclick={() => run(() => repo.pushTag(t.name, true), `Deleted ${t.name} on ${remote}.`)}
        >Delete on {remote}</CtxItem
      >
    {/if}
    <CtxSep />
    <CtxItem
      danger
      disabled={repo.busy}
      shortcut="Mod+Backspace"
      onclick={() => {
        pendingDelete = t;
        menu = null;
      }}>Delete tag…</CtxItem
    >
  </ContextMenu>
{/if}

{#if pendingDelete}
  {@const t = pendingDelete}
  <ConfirmDialog
    title="Delete the tag {t.name}?"
    message="Deletes it here only; the commit {t.target.slice(0, 7)} is kept.{remote
      ? ` If it was pushed, it stays on ${remote} (Delete on ${remote} removes it there).`
      : ''}"
    confirmText="Delete"
    danger
    onconfirm={() => {
      const name = t.name;
      pendingDelete = null;
      void run(() => repo.deleteTag(name), `Deleted the tag ${name}.`);
    }}
    oncancel={() => (pendingDelete = null)}
  />
{/if}

<style>
  .list {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .row-item {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    padding: var(--spacing-1) var(--spacing-2) var(--spacing-1) var(--spacing-3);
    min-height: var(--row-height);
  }
  .row-item.shown {
    background: var(--color-accent-subtle);
  }
  .item {
    flex: 1;
    cursor: default;
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
    padding: 2px 0;
    outline: none;
  }
  .line1 {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: var(--spacing-2);
  }
  .wt-branch {
    color: var(--color-text-primary);
    font-size: var(--font-size-sm);
    white-space: normal;
    overflow-wrap: anywhere;
  }
  .path {
    font-size: var(--font-size-xs);
    color: var(--color-text-tertiary);
    overflow-wrap: anywhere;
  }
  .mono {
    font-family: var(--font-family-mono);
  }
  .badge {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    padding: 0 6px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--color-border);
    font-size: var(--font-size-xs);
    color: var(--color-text-secondary);
    white-space: nowrap;
  }
  .state {
    font-size: var(--font-size-xs);
    color: var(--color-text-tertiary);
    white-space: nowrap;
  }
  .row-actions {
    display: flex;
    gap: var(--spacing-1);
    opacity: 0;
    flex-shrink: 0;
  }
  .row-item:hover .row-actions,
  .row-item:focus-within .row-actions {
    opacity: 1;
  }
  .mini {
    padding: 1px var(--spacing-2);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-sm);
    background: var(--color-bg-primary);
    font-size: var(--font-size-xs);
    color: var(--color-text-secondary);
    cursor: pointer;
  }
  .mini:hover:not(:disabled) {
    background: var(--color-bg-hover);
    color: var(--color-text-primary);
  }
  .mini:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }
</style>
