<script lang="ts">
  import { describeError } from '$lib/errors';
  import { open as openShell } from '@tauri-apps/plugin-shell';
  import { openInExternalEditor } from '$lib/commands/advanced';
  import Spinner from '$lib/components/ui/Spinner.svelte';
  import CloseIcon from '$lib/components/icons/CloseIcon.svelte';
  import { projectReadme } from '$lib/commands/git';
  import { renderMarkdown } from '$lib/util/markdown';
  import type { Readme } from '$lib/types';

  let {
    path,
    projectName,
    onclose,
  }: {
    path: string;
    projectName: string;
    onclose: () => void;
  } = $props();

  let readme = $state<Readme | null>(null);
  let error = $state<string | null>(null);
  let loading = $state(true);

  $effect(() => {
    const p = path;
    loading = true;
    error = null;
    projectReadme(p)
      .then((r) => {
        readme = r;
        if (!r) error = 'This project has no README.';
      })
      .catch((e) => (error = describeError(e).message))
      .finally(() => (loading = false));
  });

  const isMarkdown = $derived(!!readme && /\.(md|markdown|mdx)$/i.test(readme.name));
  // renderMarkdown escapes everything from the file; see its module docs.
  const html = $derived(readme && isMarkdown ? renderMarkdown(readme.content) : '');

  // Links open in the browser, never inside the app's own window. (A
  // listener rather than onclick: links are the only interactive parts, and
  // Enter on a focused link fires click too.)
  let bodyEl = $state<HTMLDivElement>();
  // Focus the drawer when it opens, and return focus to the card on close.
  let closeEl = $state<HTMLButtonElement>();
  $effect(() => {
    const before = document.activeElement as HTMLElement | null;
    closeEl?.focus();
    return () => before?.focus?.();
  });
  $effect(() => {
    const el = bodyEl;
    el?.addEventListener('click', onContentClick);
    return () => el?.removeEventListener('click', onContentClick);
  });
  function onContentClick(e: MouseEvent) {
    const a = (e.target as HTMLElement).closest('a');
    if (!a) return;
    e.preventDefault();
    const href = a.getAttribute('href');
    if (href) openShell(href).catch(() => {});
  }
</script>

<svelte:window
  onkeydown={(e) => {
    if (e.key === 'Escape') {
      e.preventDefault();
      onclose();
    }
  }}
/>

<div class="scrim" role="presentation" onclick={onclose}></div>
<div class="readme-card" role="dialog" aria-modal="true" aria-label={`README for ${projectName}`}>
  <div class="readme-inner">
    <header class="readme-head">
      <div class="readme-title">
        <span class="readme-project">{projectName}</span>
        {#if readme}<span class="readme-file">{readme.name}</span>{/if}
      </div>
      {#if readme}
        <button
          class="readme-edit"
          onclick={() => readme && openInExternalEditor(path, readme.name).catch(() => {})}
          >Open in editor</button
        >
      {/if}
      <button
        bind:this={closeEl}
        class="readme-close"
        aria-label="Close README"
        title="Close (Esc)"
        onclick={onclose}
      >
        <CloseIcon width={13} height={13} />
      </button>
    </header>
    <div class="readme-body" bind:this={bodyEl}>
      {#if loading}
        <div class="readme-state"><Spinner /></div>
      {:else if error}
        <p class="readme-state">{error}</p>
      {:else if readme && isMarkdown}
        <!-- eslint-disable-next-line svelte/no-at-html-tags -- escaped by renderMarkdown -->
        <article class="md">{@html html}</article>
      {:else if readme}
        <pre class="readme-plain">{readme.content}</pre>
      {/if}
    </div>
  </div>
</div>

<style>
  .scrim {
    position: fixed;
    inset: 0;
    z-index: 900;
    background: rgb(0 0 0 / 0.28);
    animation: scrim-in var(--duration-panel, 200ms) ease both;
  }
  .readme-card {
    position: fixed;
    top: 0;
    right: 0;
    bottom: 0;
    z-index: 901;
    width: 680px;
    max-width: 92vw;
    background: var(--color-bg-overlay);
    -webkit-backdrop-filter: var(--glass-blur);
    backdrop-filter: var(--glass-blur);
    border-left: 1px solid var(--color-border-strong);
    box-shadow: var(--shadow-overlay);
    animation: drawer-in var(--duration-panel, 260ms) var(--ease-out, ease) both;
  }
  .readme-inner {
    display: flex;
    flex-direction: column;
    height: 100%;
  }
  .readme-edit {
    height: var(--control-height-sm);
    padding: 0 10px;
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-md);
    background: var(--color-bg-control);
    color: var(--color-text-primary);
    font-size: var(--font-size-sm);
  }
  .readme-edit:hover {
    background: var(--color-bg-hover);
  }
  @keyframes drawer-in {
    from {
      opacity: 0;
      transform: translateX(24px);
    }
  }
  @keyframes scrim-in {
    from {
      opacity: 0;
    }
  }

  .readme-head {
    padding-top: 40px;
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    padding: var(--spacing-3) var(--spacing-4);
    border-bottom: 1px solid var(--color-border);
  }
  .readme-title {
    display: flex;
    align-items: baseline;
    gap: var(--spacing-2);
    flex: 1;
    min-width: 0;
  }
  .readme-project {
    font-weight: var(--font-weight-semibold);
    color: var(--color-text-primary);
  }
  .readme-file {
    font-family: var(--font-family-mono);
    font-size: var(--font-size-xs);
    color: var(--color-text-muted);
  }
  .readme-close {
    display: inline-flex;
    padding: var(--spacing-1);
    border-radius: var(--radius-sm);
    color: var(--color-text-secondary);
  }
  .readme-close:hover {
    background: var(--color-bg-hover);
    color: var(--color-text-primary);
  }

  .readme-body {
    flex: 1;
    overflow-y: auto;
    padding: var(--spacing-4) var(--spacing-6, 24px);
  }
  .readme-state {
    display: flex;
    justify-content: center;
    padding: var(--spacing-6, 24px);
    color: var(--color-text-muted);
  }
  .readme-plain {
    margin: 0;
    font-family: var(--font-family-mono);
    font-size: var(--font-size-sm);
    white-space: pre-wrap;
    word-break: break-word;
    color: var(--color-text-primary);
  }

  /* Rendered Markdown. */
  .md {
    color: var(--color-text-primary);
    font-size: var(--font-size-md);
    line-height: 1.6;
    overflow-wrap: anywhere;
  }
  .md :global(h1),
  .md :global(h2),
  .md :global(h3),
  .md :global(h4),
  .md :global(h5),
  .md :global(h6) {
    margin: 1.3em 0 0.5em;
    font-weight: var(--font-weight-semibold);
    line-height: 1.25;
  }
  .md :global(h1) {
    font-size: 1.6em;
    padding-bottom: 0.3em;
    border-bottom: 1px solid var(--color-border);
  }
  .md :global(h2) {
    font-size: 1.3em;
    padding-bottom: 0.25em;
    border-bottom: 1px solid var(--color-border);
  }
  .md :global(h3) {
    font-size: 1.1em;
  }
  .md :global(:first-child) {
    margin-top: 0;
  }
  .md :global(p),
  .md :global(ul),
  .md :global(ol),
  .md :global(pre),
  .md :global(table),
  .md :global(blockquote) {
    margin: 0 0 0.9em;
  }
  .md :global(ul),
  .md :global(ol) {
    padding-left: 1.6em;
  }
  .md :global(ul ul),
  .md :global(ol ol),
  .md :global(ul ol),
  .md :global(ol ul) {
    margin: 0.2em 0 0;
  }
  .md :global(ul) {
    list-style: disc;
  }
  .md :global(ol) {
    list-style: decimal;
  }
  .md :global(a) {
    color: var(--color-accent);
    text-decoration: none;
  }
  .md :global(a:hover) {
    text-decoration: underline;
  }
  .md :global(code) {
    font-family: var(--font-family-mono);
    font-size: 0.88em;
    padding: 0.1em 0.35em;
    border-radius: var(--radius-sm);
    background: var(--color-bg-tertiary);
  }
  .md :global(pre) {
    padding: var(--spacing-3);
    border-radius: var(--radius-md);
    border: 1px solid var(--color-border);
    background: var(--color-bg-secondary);
    overflow-x: auto;
  }
  .md :global(pre code) {
    padding: 0;
    background: none;
    font-size: var(--font-size-sm);
  }
  .md :global(blockquote) {
    padding: 0 1em;
    border-left: 3px solid var(--color-border-strong);
    color: var(--color-text-secondary);
  }
  .md :global(hr) {
    border: 0;
    border-top: 1px solid var(--color-border);
    margin: 1.4em 0;
  }
  .md :global(table) {
    border-collapse: collapse;
    display: block;
    overflow-x: auto;
  }
  .md :global(th),
  .md :global(td) {
    padding: 0.35em 0.8em;
    border: 1px solid var(--color-border);
  }
  .md :global(th) {
    font-weight: var(--font-weight-semibold);
    background: var(--color-bg-secondary);
  }
</style>
