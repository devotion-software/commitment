<script lang="ts">
  import type { RepoStore } from '$lib/stores/repo.svelte';
  import type { StatusEntry } from '$lib/types';

  let { repo }: { repo: RepoStore } = $props();

  let message = $state('');

  const statusGlyph: Record<string, string> = {
    new: 'A',
    modified: 'M',
    deleted: 'D',
    renamed: 'R',
    typechange: 'T',
    conflicted: 'C',
    ignored: 'I',
  };

  const staged = $derived(repo.status?.staged ?? []);
  const unstaged = $derived(repo.status?.unstaged ?? []);
  const canCommit = $derived(staged.length > 0 && message.trim().length > 0 && !repo.busy);

  function isSelected(entry: StatusEntry, stagedSide: boolean): boolean {
    return repo.selection?.file === entry.path && repo.selection?.staged === stagedSide;
  }

  async function doCommit() {
    if (!canCommit) return;
    await repo.commit(message.trim());
    message = '';
  }
</script>

<div class="changes">
  <section class="pane">
    <header class="pane-header">
      <span>Staged</span>
      <span class="count">{staged.length}</span>
    </header>
    <ul class="file-list">
      {#each staged as entry (entry.path)}
        <li class="file-row" class:selected={isSelected(entry, true)}>
          <button class="file-main" onclick={() => repo.select(entry.path, true)}>
            <span class="glyph {entry.status}">{statusGlyph[entry.status] ?? '?'}</span>
            <span class="file-name">{entry.path}</span>
          </button>
          <button
            class="row-action"
            title="Unstage"
            aria-label={`Unstage ${entry.path}`}
            onclick={() => repo.unstage(entry.path)}>−</button
          >
        </li>
      {:else}
        <li class="empty">Nothing staged</li>
      {/each}
    </ul>
  </section>

  <section class="pane">
    <header class="pane-header">
      <span>Changes</span>
      <span class="count">{unstaged.length}</span>
    </header>
    <ul class="file-list">
      {#each unstaged as entry (entry.path)}
        <li class="file-row" class:selected={isSelected(entry, false)}>
          <button class="file-main" onclick={() => repo.select(entry.path, false)}>
            <span class="glyph {entry.status}">{statusGlyph[entry.status] ?? '?'}</span>
            <span class="file-name">{entry.path}</span>
          </button>
          <button
            class="row-action"
            title="Discard changes"
            aria-label={`Discard ${entry.path}`}
            onclick={() => repo.discard(entry.path)}>⌫</button
          >
          <button
            class="row-action"
            title="Stage"
            aria-label={`Stage ${entry.path}`}
            onclick={() => repo.stage(entry.path)}>+</button
          >
        </li>
      {:else}
        <li class="empty">No changes</li>
      {/each}
    </ul>
  </section>

  <section class="commit-box">
    <textarea
      bind:value={message}
      placeholder="Commit message"
      rows="3"
      onkeydown={(e) => {
        if ((e.metaKey || e.ctrlKey) && e.key === 'Enter') {
          e.preventDefault();
          doCommit();
        }
      }}
    ></textarea>
    <button class="commit-btn" disabled={!canCommit} onclick={doCommit}>
      Commit {staged.length} file{staged.length === 1 ? '' : 's'}
    </button>
  </section>
</div>

<style>
  .changes {
    display: flex;
    flex-direction: column;
    height: 100%;
    background: var(--color-bg-secondary);
  }

  .pane {
    display: flex;
    flex-direction: column;
    min-height: 0;
    flex: 1;
    border-bottom: 1px solid var(--color-border);
  }

  .pane-header {
    display: flex;
    justify-content: space-between;
    padding: var(--spacing-2) var(--spacing-3);
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--color-text-muted);
  }

  .count {
    color: var(--color-text-disabled);
  }

  .file-list {
    list-style: none;
    overflow-y: auto;
    flex: 1;
  }

  .file-row {
    display: flex;
    align-items: center;
    gap: var(--spacing-1);
    padding-right: var(--spacing-2);
    height: var(--row-height);
  }
  .file-row:hover {
    background: var(--list-row-hover);
  }
  .file-row.selected {
    background: var(--list-row-selected);
  }

  .file-main {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    flex: 1;
    min-width: 0;
    height: 100%;
    padding-left: var(--spacing-3);
    text-align: left;
  }

  .glyph {
    width: 14px;
    text-align: center;
    font-family: var(--font-family-mono);
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
  }
  .glyph.new {
    color: var(--color-success);
  }
  .glyph.modified {
    color: var(--color-warning);
  }
  .glyph.deleted {
    color: var(--color-danger);
  }
  .glyph.conflicted {
    color: var(--color-danger);
  }

  .file-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-sm);
  }

  .row-action {
    width: 22px;
    height: 22px;
    border-radius: var(--radius-sm);
    color: var(--color-text-muted);
    opacity: 0;
  }
  .file-row:hover .row-action {
    opacity: 1;
  }
  .row-action:hover {
    background: var(--color-bg-active);
    color: var(--color-text-primary);
  }

  .empty {
    padding: var(--spacing-2) var(--spacing-3);
    color: var(--color-text-disabled);
    font-size: var(--font-size-sm);
  }

  .commit-box {
    display: flex;
    flex-direction: column;
    gap: var(--spacing-2);
    padding: var(--spacing-3);
  }

  textarea {
    resize: none;
    padding: var(--spacing-2);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-md);
    background: var(--color-bg-primary);
    -webkit-user-select: text;
    user-select: text;
  }
  textarea:focus {
    outline: none;
    border-color: var(--color-accent);
  }

  .commit-btn {
    padding: var(--spacing-2);
    background: var(--color-accent);
    color: var(--color-text-on-accent);
    border-radius: var(--radius-md);
    font-weight: var(--font-weight-medium);
  }
  .commit-btn:disabled {
    background: var(--color-bg-active);
    color: var(--color-text-disabled);
    cursor: not-allowed;
  }
</style>
