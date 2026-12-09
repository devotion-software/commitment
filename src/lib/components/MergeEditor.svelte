<script lang="ts">
  import type { RepoStore } from '$lib/stores/repo.svelte';
  import type { ConflictFile } from '$lib/types';
  import {
    buildResolvedText,
    conflictIndices,
    allResolved,
    type Choice,
    type SectionResolution,
  } from '$lib/conflict/resolve';

  let { repo, file }: { repo: RepoStore; file: ConflictFile } = $props();

  // Per-conflict resolution choices, keyed by section index.
  let resolutions = $state<Map<number, SectionResolution>>(new Map());

  // Reset when the file changes.
  $effect(() => {
    void file.path;
    resolutions = new Map();
  });

  const conflicts = $derived(conflictIndices(file));

  /** Who each side is. In a rebase "ours" is the branch being rebased onto
   *  (plus the commits replayed so far) and "theirs" the branch's own commit
   *  being replayed — so name them, current branch first. */
  const rebase = $derived(repo.operation.rebase ?? null);
  const sides = $derived<{ side: 'ours' | 'theirs'; label: string; keep: string }[]>(
    rebase
      ? [
          { side: 'theirs', label: rebase.branch, keep: `Keep ${rebase.branch}'s version` },
          { side: 'ours', label: rebase.onto, keep: `Keep ${rebase.onto}'s version` },
        ]
      : [
          { side: 'ours', label: 'Ours', keep: 'Keep ours (current branch)' },
          { side: 'theirs', label: 'Theirs', keep: 'Keep theirs (incoming)' },
        ],
  );
  const nameOf = (side: 'ours' | 'theirs') => sides.find((s) => s.side === side)!.label;
  const done = $derived(allResolved(file, resolutions));
  const hasBase = $derived(file.sections.some((s) => s.kind === 'conflict' && s.base.length > 0));

  function choose(i: number, choice: Choice) {
    const next = new Map(resolutions);
    const existing = next.get(i);
    next.set(i, { choice, custom: existing?.custom ?? [] });
    resolutions = next;
  }

  function currentChoice(i: number): Choice | null {
    return resolutions.get(i)?.choice ?? null;
  }

  async function save() {
    const text = buildResolvedText(file, resolutions);
    await repo.resolveConflict(file.path, text);
  }
</script>

<div class="merge-editor">
  <div class="me-toolbar">
    <span class="me-file mono">{file.path}</span>
    <span class="me-count">
      {conflicts.length} conflict{conflicts.length === 1 ? '' : 's'}
    </span>
    <span class="spacer"></span>
    {#each sides as s (s.side)}
      <button
        class="ext"
        title="Resolve the whole file with this version"
        disabled={repo.busy}
        onclick={() => repo.takeConflictSide(file.path, s.side)}>{s.keep}</button
      >
    {/each}
    <button
      class="ext"
      title="Open in external editor"
      onclick={() => repo.openInExternalEditor(file.path)}>Open externally</button
    >
    <button
      class="ext"
      title="Mark resolved using the file on disk"
      onclick={() => repo.markResolved(file.path)}>Use file on disk</button
    >
    {#if !file.unparseable}
      <button class="save" disabled={!done || repo.busy} onclick={save}>Mark resolved</button>
    {/if}
  </div>

  {#if file.binary}
    <div class="placeholder">
      This is a binary file, so it can't be merged line by line. Keep one version whole with
      <em>{sides[0].keep}</em> or <em>{sides[1].keep}</em>, or edit it in another app and click
      <em>Use file on disk</em>.
    </div>
  {:else if file.unparseable}
    <div class="placeholder">
      Conflict markers couldn't be parsed. Resolve this file in an external editor, then click
      <em>Use file on disk</em>.
    </div>
  {:else}
    <div class="sections">
      {#each file.sections as section, i (i)}
        {#if section.kind === 'clean'}
          <pre class="clean">{section.lines.join('\n')}</pre>
        {:else}
          {@const chosen = currentChoice(i)}
          <div class="conflict" class:resolved={chosen !== null}>
            <div class="conflict-bar">
              <span class="tag">Conflict</span>
              <span class="spacer"></span>
              {#each sides as s (s.side)}
                <button class:sel={chosen === s.side} onclick={() => choose(i, s.side)}
                  >{s.label}</button
                >
              {/each}
              <button class:sel={chosen === 'both-ot'} onclick={() => choose(i, 'both-ot')}
                >Both</button
              >
              {#if section.base.length > 0}
                <button class:sel={chosen === 'base'} onclick={() => choose(i, 'base')}>Base</button
                >
              {/if}
            </div>
            <div class="sides" class:with-base={hasBase}>
              <div class="side ours" class:active={chosen === 'ours' || chosen === 'both-ot'}>
                <div class="side-label">{nameOf('ours')}</div>
                <pre>{section.ours.join('\n')}</pre>
              </div>
              {#if hasBase}
                <div class="side base" class:active={chosen === 'base'}>
                  <div class="side-label">Base</div>
                  <pre>{section.base.join('\n')}</pre>
                </div>
              {/if}
              <div class="side theirs" class:active={chosen === 'theirs' || chosen === 'both-ot'}>
                <div class="side-label">{nameOf('theirs')}</div>
                <pre>{section.theirs.join('\n')}</pre>
              </div>
            </div>
          </div>
        {/if}
      {/each}
    </div>
  {/if}
</div>

<style>
  .merge-editor {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
    container-type: inline-size;
    background: var(--color-bg-primary);
  }
  .me-toolbar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    row-gap: var(--spacing-1);
    gap: var(--spacing-2);
    padding: var(--spacing-2) var(--spacing-3);
    border-bottom: 1px solid var(--color-border);
    background: var(--color-bg-secondary);
  }
  .me-file {
    min-width: 0;
    overflow-wrap: anywhere;
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .me-count {
    font-size: var(--font-size-xs);
    color: var(--color-text-muted);
  }
  .spacer {
    flex: 1;
  }
  .ext,
  .save,
  .me-count {
    white-space: nowrap;
  }
  .ext {
    padding: 1px var(--spacing-2);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-sm);
    font-size: var(--font-size-xs);
    color: var(--color-text-secondary);
  }
  .ext:hover {
    background: var(--color-bg-hover);
    color: var(--color-text-primary);
  }
  .save {
    padding: 1px var(--spacing-3);
    background: var(--color-accent);
    color: var(--color-text-on-accent);
    border-radius: var(--radius-sm);
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-medium);
  }
  .save:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }
  .placeholder {
    padding: var(--spacing-6);
    color: var(--color-text-muted);
    font-size: var(--font-size-sm);
  }
  .sections {
    flex: 1;
    overflow: auto;
    font-family: var(--font-family-mono);
    font-size: var(--font-size-sm);
  }
  pre {
    white-space: pre-wrap;
    word-break: break-word;
    -webkit-user-select: text;
    user-select: text;
  }
  .clean {
    padding: 2px var(--spacing-3);
    color: var(--color-diff-context-text);
  }
  .conflict {
    margin: var(--spacing-1) 0;
    border: 1px solid var(--color-conflict-marker);
    border-radius: var(--radius-sm);
    overflow: hidden;
  }
  .conflict.resolved {
    border-color: var(--color-success);
  }
  .conflict-bar {
    display: flex;
    align-items: center;
    gap: var(--spacing-1);
    padding: 2px var(--spacing-2);
    background: var(--color-warning-subtle);
    font-family: var(--font-family-ui);
  }
  .tag {
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
    color: var(--color-warning);
  }
  .conflict-bar button {
    padding: 0 var(--spacing-2);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-sm);
    background: var(--color-bg-primary);
    font-size: var(--font-size-xs);
    color: var(--color-text-secondary);
  }
  .conflict-bar button:hover {
    background: var(--color-bg-hover);
    color: var(--color-text-primary);
  }
  .conflict-bar button.sel {
    background: var(--color-accent);
    color: var(--color-text-on-accent);
    border-color: transparent;
  }
  .sides {
    display: grid;
    grid-template-columns: 1fr 1fr;
  }
  .sides.with-base {
    grid-template-columns: 1fr 1fr 1fr;
  }
  /* Too narrow for side by side: stack them. */
  @container (max-width: 560px) {
    .sides,
    .sides.with-base {
      grid-template-columns: 1fr;
    }
    .side + .side {
      border-left: none;
    }
  }
  .side {
    border-top: 1px solid var(--color-border);
    opacity: 0.65;
  }
  .side + .side {
    border-left: 1px solid var(--color-border);
  }
  .side.active {
    opacity: 1;
  }
  .side-label {
    padding: 1px var(--spacing-2);
    font-family: var(--font-family-ui);
    font-size: var(--font-size-xs);
    color: var(--color-text-muted);
    background: var(--color-bg-secondary);
  }
  .side.ours {
    background: var(--color-conflict-ours-bg);
  }
  .side.theirs {
    background: var(--color-conflict-theirs-bg);
  }
  .side.base {
    background: var(--color-conflict-base-bg);
  }
  .side pre {
    padding: 2px var(--spacing-2);
  }
  .mono {
    font-family: var(--font-family-mono);
  }
</style>
