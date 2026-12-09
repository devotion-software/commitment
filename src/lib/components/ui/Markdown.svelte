<!--
  Markdown from a pull request: comments and descriptions. Formatted like the
  forge shows it (line breaks kept, code highlighted, suggestions labelled),
  links open in the browser, and images load through the backend so ones on
  private repositories, which need you signed in, show too.
-->
<script lang="ts" module>
  /** Loaded images by repository and URL, shared by every comment. */
  const cache = new Map<string, Promise<string>>();
</script>

<script lang="ts">
  import { open as openShell } from '@tauri-apps/plugin-shell';
  import { renderMarkdown } from '$lib/util/markdown';
  import { fetchForgeImage } from '$lib/commands/forge';

  interface Props {
    source: string;
    /** The repository, for signing in to load images. */
    repoPath: string;
    /** A page on the forge for this repository (a pull request's URL), so
     *  links and images written relative to it resolve. */
    pageUrl?: string;
    /** One line, smaller: notes the forge writes itself. */
    compact?: boolean;
  }

  let { source, repoPath, pageUrl, compact = false }: Props = $props();

  /** Site and project from a pull request URL: GitLab's "…/group/app/-/merge_requests/3",
   *  GitHub's "…/owner/app/pull/3", Bitbucket's "…/owner/app/pull-requests/3". */
  function baseOf(url: string | undefined): { origin: string; project: string } | undefined {
    if (!url) return undefined;
    try {
      const u = new URL(url);
      const path = u.pathname.split(/\/-\/|\/pull\/|\/pull-requests\//)[0].replace(/\/$/, '');
      return { origin: u.origin, project: u.origin + path };
    } catch {
      return undefined;
    }
  }

  const base = $derived(baseOf(pageUrl));
  // renderMarkdown escapes everything from the comment; see its module docs.
  const html = $derived(
    renderMarkdown(source, { images: true, base, breaks: true, highlight: true }),
  );

  let el = $state<HTMLElement>();

  // Fill in each image once the HTML is on the page.
  $effect(() => {
    void html;
    const root = el;
    if (!root) return;
    for (const img of root.querySelectorAll<HTMLImageElement>('img[data-src]')) {
      const url = img.dataset.src!;
      const key = repoPath + '\0' + url;
      let p = cache.get(key);
      if (!p) {
        p = fetchForgeImage(repoPath, url).then((r) => r.dataUrl);
        // A failure isn't remembered, so the next look tries again.
        p.catch(() => cache.delete(key));
        cache.set(key, p);
      }
      img.classList.add('loading');
      p.then(
        (src) => {
          img.src = src;
          img.classList.remove('loading');
        },
        () => {
          img.classList.remove('loading');
          img.classList.add('failed');
          img.title = `${img.alt || 'The image'} couldn't be loaded`;
        },
      );
    }
  });

  // A listener rather than onclick: links are the interactive parts, and
  // Enter on a focused link fires click too.
  $effect(() => {
    const root = el;
    root?.addEventListener('click', onclick);
    return () => root?.removeEventListener('click', onclick);
  });

  /** Links open in the browser, never inside the app's own window; an image
   *  opens its original. */
  function onclick(e: MouseEvent) {
    const target = e.target as HTMLElement;
    const a = target.closest('a');
    const img = target.closest('img');
    let href = a?.getAttribute('href') ?? null;
    if (!href && img?.dataset.src) {
      const src = img.dataset.src;
      href = src.startsWith('/') && base ? base.project + src : src;
    }
    if (!a && !img) return;
    e.preventDefault();
    if (href && /^(https?:|mailto:)/i.test(href)) openShell(href).catch(() => {});
  }
</script>

<div class="md selectable" class:compact bind:this={el}>
  <!-- eslint-disable-next-line svelte/no-at-html-tags -->
  {@html html}
</div>

<style>
  .md {
    color: var(--color-text-primary);
    line-height: 1.5;
    overflow-wrap: anywhere;
    min-width: 0;
  }
  .md.compact {
    color: var(--color-text-muted);
    font-size: var(--font-size-xs);
  }
  .md :global(> :last-child) {
    margin-bottom: 0;
  }
  .md :global(> :first-child) {
    margin-top: 0;
  }
  .md :global(h1),
  .md :global(h2),
  .md :global(h3),
  .md :global(h4),
  .md :global(h5),
  .md :global(h6) {
    margin: 0.9em 0 0.4em;
    font-size: 1em;
    font-weight: var(--font-weight-semibold);
  }
  .md :global(h1),
  .md :global(h2) {
    font-size: 1.12em;
  }
  .md :global(p),
  .md :global(ul),
  .md :global(ol),
  .md :global(pre),
  .md :global(table),
  .md :global(blockquote),
  .md :global(.suggestion) {
    margin: 0 0 0.6em;
  }
  .md :global(ul),
  .md :global(ol) {
    padding-left: 1.4em;
  }
  .md :global(ul) {
    list-style: disc;
  }
  .md :global(ol) {
    list-style: decimal;
  }
  .md :global(ul ul),
  .md :global(ol ol),
  .md :global(ul ol),
  .md :global(ol ul) {
    margin: 0.15em 0 0;
  }
  .md :global(a) {
    color: var(--color-accent-text, var(--color-accent));
    text-decoration: none;
    cursor: pointer;
  }
  .md :global(a:hover) {
    text-decoration: underline;
  }
  .md :global(code) {
    font-family: var(--font-family-mono);
    font-size: 0.9em;
    padding: 0.05em 0.35em;
    border-radius: var(--radius-sm);
    background: var(--color-bg-tertiary);
  }
  .md :global(pre) {
    padding: var(--spacing-2) var(--spacing-3);
    border-radius: var(--radius-md);
    border: 1px solid var(--color-border);
    background: var(--color-bg-secondary);
    overflow-x: auto;
    overflow-wrap: normal;
  }
  .md :global(pre code) {
    padding: 0;
    background: none;
    font-size: var(--font-size-xs);
    line-height: 1.55;
    white-space: pre;
  }
  .md :global(.suggestion) {
    border: 1px solid var(--color-border);
    border-radius: var(--radius-md);
    overflow: hidden;
  }
  .md :global(.suggestion-head) {
    padding: 4px var(--spacing-3);
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-medium);
    color: var(--color-text-secondary);
    background: var(--color-bg-tertiary);
    border-bottom: 1px solid var(--color-border);
  }
  .md :global(.suggestion pre) {
    margin: 0;
    border: 0;
    border-radius: 0;
    background: var(--color-success-subtle, var(--color-bg-secondary));
  }
  .md :global(blockquote) {
    padding: 0 0.8em;
    border-left: 3px solid var(--color-border-strong);
    color: var(--color-text-secondary);
  }
  .md :global(hr) {
    border: 0;
    border-top: 1px solid var(--color-border);
    margin: 0.8em 0;
  }
  .md :global(table) {
    border-collapse: collapse;
    display: block;
    overflow-x: auto;
  }
  .md :global(th),
  .md :global(td) {
    padding: 0.25em 0.6em;
    border: 1px solid var(--color-border);
  }
  .md :global(th) {
    font-weight: var(--font-weight-semibold);
    background: var(--color-bg-secondary);
  }
  .md :global(img) {
    display: block;
    max-width: 100%;
    height: auto;
    max-height: 360px;
    object-fit: contain;
    margin: 0.3em 0;
    border-radius: var(--radius-md);
    cursor: zoom-in;
  }
  .md :global(img.loading) {
    min-width: 120px;
    min-height: 72px;
    background: var(--color-bg-tertiary);
  }
  .md :global(img.failed) {
    min-height: 0;
    padding: 6px 10px;
    border: 1px dashed var(--color-border-strong);
    color: var(--color-text-muted);
    font-size: var(--font-size-xs);
  }
  /* highlight.js tokens on the theme's colours. */
  .md :global(.hljs-keyword),
  .md :global(.hljs-selector-tag),
  .md :global(.hljs-built_in) {
    color: var(--color-accent);
  }
  .md :global(.hljs-string),
  .md :global(.hljs-attr) {
    color: var(--color-success);
  }
  .md :global(.hljs-number),
  .md :global(.hljs-literal) {
    color: var(--color-warning);
  }
  .md :global(.hljs-comment) {
    color: var(--color-text-muted);
    font-style: italic;
  }
  .md :global(.hljs-title),
  .md :global(.hljs-type) {
    color: var(--color-ref-remote-text);
  }
</style>
