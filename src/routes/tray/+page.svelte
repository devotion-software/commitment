<!--
  The menu bar popover (src-tauri/src/tray.rs): opened by a click on the menu
  bar icon, in its own small borderless window. The repository open in the
  window first, with where its branch stands; then every other saved
  repository, each a click (or ↑ ↓ ⏎) away from opening; then Show, Check for
  Activity and Quit. Esc, or clicking anywhere else, closes it.
-->
<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { listen } from '@tauri-apps/api/event';
  import { trayRepos, trayAction, trayFit, type TrayRepoSummary } from '$lib/commands/tray';
  import { usePreferences } from '$lib/stores/preferences.svelte';
  import { useTheme, loadTheme } from '$lib/stores/theme.svelte';
  import RefreshIcon from '$lib/components/icons/RefreshIcon.svelte';

  const prefs = usePreferences();
  const theme = useTheme();

  let repos = $state<TrayRepoSummary[] | null>(null);
  let popEl = $state<HTMLElement>();
  let checking = $state(false);

  const current = $derived(repos?.find((r) => r.open) ?? null);
  const others = $derived(repos?.filter((r) => !r.open) ?? []);
  const mac = typeof navigator !== 'undefined' && /Mac/.test(navigator.userAgent);

  async function refresh() {
    try {
      repos = await trayRepos();
    } catch {
      repos = [];
    }
    await tick();
    fit();
  }

  /** The window follows the content's height. */
  function fit() {
    if (popEl) void trayFit(Math.ceil(popEl.scrollHeight)).catch(() => {});
  }

  // The look follows the main window: it saves the theme and appearance to
  // storage, which this window hears about.
  function onStorage(e: StorageEvent) {
    if (e.key === 'commitment_theme') theme.current = loadTheme();
    if (e.key === 'commitment_appearance' || e.key === 'commitment_theme') void prefs.load();
  }

  onMount(() => {
    document.documentElement.classList.add('tray-window');
    void prefs.load().catch(() => {});
    void theme.loadCustomThemes();
    void refresh();
    // Listening starts after the page may already be gone: then stop at once.
    const listening = listen('tray-popover-shown', () => {
      void refresh().then(() => rows()[0]?.focus());
    }).catch(() => null);
    window.addEventListener('storage', onStorage);
    return () => {
      void listening.then((unlisten) => unlisten?.());
      window.removeEventListener('storage', onStorage);
    };
  });

  const rows = () => Array.from(popEl?.querySelectorAll<HTMLElement>('[data-row]') ?? []);

  function onKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      void trayAction('close');
      return;
    }
    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
    const all = rows();
    if (!all.length) return;
    e.preventDefault();
    const i = all.indexOf(document.activeElement as HTMLElement);
    const next =
      e.key === 'ArrowDown'
        ? all[Math.min(all.length - 1, i + 1)]
        : all[Math.max(0, i < 0 ? 0 : i - 1)];
    next.focus();
  }

  const open = (r: TrayRepoSummary) => r.readable && void trayAction('open', r.path);

  async function check() {
    checking = true;
    try {
      await trayAction('check');
    } finally {
      checking = false;
    }
  }

  /** A steady colour for a repository's initial, from its name. */
  function hue(name: string): number {
    let h = 0;
    for (const c of name) h = (h * 31 + c.charCodeAt(0)) % 360;
    return h;
  }

  function branchOf(r: TrayRepoSummary): string {
    if (r.branch) return r.branch;
    return r.detached ? 'detached' : 'no commits yet';
  }

  /** The current repository's state in words. */
  function syncSentence(r: TrayRepoSummary): string {
    if (!r.branch) return r.detached ? 'Not on a branch' : 'No commits yet';
    if (r.merged) return 'Merged · deleted on the remote';
    if (r.upstreamGone) return 'Deleted on the remote';
    if (!r.hasUpstream) return 'Not published yet';
    const parts: string[] = [];
    if (r.ahead) parts.push(`${r.ahead} to push`);
    if (r.behind) parts.push(`${r.behind} to pull`);
    return parts.length ? parts.join(' · ') : 'Up to date';
  }
</script>

<svelte:window onkeydown={onKeydown} />

<div class="pop" class:mac bind:this={popEl} role="dialog" aria-label="Commitment">
  <header class="head">
    <img class="logo logo-light" src="/logo.svg" alt="" width="18" height="18" />
    <img class="logo logo-dark" src="/logo-dark.svg" alt="" width="18" height="18" />
    <span class="title">Commitment</span>
    <button
      class="icon-btn"
      class:spinning={checking}
      title="Check for activity"
      aria-label="Check for activity"
      onclick={check}
    >
      <RefreshIcon width={14} height={14} />
    </button>
  </header>

  {#if repos === null}
    <p class="empty">Loading…</p>
  {:else if !repos.length}
    <p class="empty">No repositories yet. Open one in Commitment and it'll show here.</p>
  {:else}
    {#if current}
      {@const r = current}
      <button class="hero" data-row onclick={() => void trayAction('show')}>
        <span class="hero-top">
          <span class="avatar big" style:--h={hue(r.name)}>{r.name.slice(0, 1).toUpperCase()}</span>
          <span class="hero-name">
            <span class="name">{r.name}</span>
            <span class="branch mono" title={branchOf(r)}>{branchOf(r)}</span>
          </span>
          <span class="open-tag">Open</span>
        </span>
        <span class="hero-stats">
          {#if r.ahead}<span class="stat push"><b>↑ {r.ahead}</b> to push</span>{/if}
          {#if r.behind}<span class="stat pull"><b>↓ {r.behind}</b> to pull</span>{/if}
          {#if !r.ahead && !r.behind}
            <span class="stat" class:ok={syncSentence(r) === 'Up to date'}
              >{syncSentence(r) === 'Up to date' ? '✓ ' : ''}{syncSentence(r)}</span
            >
          {/if}
          {#if r.changes}
            <span class="stat changed"
              ><b>{r.changes}</b> {r.changes === 1 ? 'file' : 'files'} changed</span
            >
          {/if}
        </span>
      </button>
    {/if}

    {#if others.length}
      <h2 class="section">{current ? 'Other repositories' : 'Repositories'}</h2>
      <ul class="list">
        {#each others as r (r.path)}
          <li>
            <button
              class="row"
              class:unreadable={!r.readable}
              data-row
              disabled={!r.readable}
              title={r.readable ? `Open ${r.name}` : `${r.path} can't be read — moved?`}
              onclick={() => open(r)}
            >
              <span class="avatar" style:--h={hue(r.name)}>{r.name.slice(0, 1).toUpperCase()}</span>
              <span class="row-text">
                <span class="name">{r.name}</span>
                <span class="branch mono">{r.readable ? branchOf(r) : "can't be read"}</span>
              </span>
              {#if r.readable}
                <span class="pills">
                  {#if r.ahead}<span class="pill push">↑{r.ahead}</span>{/if}
                  {#if r.behind}<span class="pill pull">↓{r.behind}</span>{/if}
                  {#if r.changes}<span class="pill changed" title="{r.changes} changed"
                      >● {r.changes}</span
                    >{/if}
                  {#if !r.ahead && !r.behind && !r.changes}
                    {#if r.hasUpstream}
                      <span class="pill ok" title="Up to date">✓</span>
                    {:else if r.merged}
                      <span class="pill ok" title="Merged; its remote branch was deleted"
                        >merged</span
                      >
                    {:else if r.upstreamGone}
                      <span class="pill muted" title="Its remote branch was deleted">gone</span>
                    {:else if r.branch}
                      <span class="pill muted">local</span>
                    {/if}
                  {/if}
                </span>
              {/if}
            </button>
          </li>
        {/each}
      </ul>
    {/if}
  {/if}

  <footer class="foot">
    <button class="foot-btn primary" onclick={() => void trayAction('show')}>Show Commitment</button
    >
    <span class="spacer"></span>
    <button class="foot-btn" onclick={() => void trayAction('quit')}>Quit</button>
  </footer>
</div>

<style>
  /* The window itself is transparent: the rounded card below is the popover. */
  :global(html.tray-window),
  :global(html.tray-window body) {
    background: transparent;
  }

  .pop {
    display: flex;
    flex-direction: column;
    max-height: 560px;
    overflow: hidden;
    border-radius: 12px;
    border: 1px solid var(--color-border-strong);
    background: var(--color-bg-opaque);
    color: var(--color-text-primary);
    font-family: var(--font-family-ui);
    font-size: var(--font-size-sm);
  }
  /* On macOS the system's popover material is behind the page: let a little
     of it through. */
  .pop.mac {
    background: color-mix(in srgb, var(--color-bg-opaque) 78%, transparent);
  }

  .head {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 12px 12px 8px 14px;
    -webkit-user-select: none;
    user-select: none;
  }
  /* The light or dark mark, by the applied theme (custom themes resolve to
     their built-in base in data-theme). */
  .logo-dark {
    display: none;
  }
  :global(:root[data-theme='graphite']) .logo-light,
  :global(:root[data-theme='espresso']) .logo-light,
  :global(:root[data-theme='dark']) .logo-light,
  :global(:root[data-theme='high-contrast']) .logo-light {
    display: none;
  }
  :global(:root[data-theme='graphite']) .logo-dark,
  :global(:root[data-theme='espresso']) .logo-dark,
  :global(:root[data-theme='dark']) .logo-dark,
  :global(:root[data-theme='high-contrast']) .logo-dark {
    display: inline;
  }
  @media (prefers-color-scheme: dark) {
    :global(:root[data-theme='system']) .logo-light {
      display: none;
    }
    :global(:root[data-theme='system']) .logo-dark {
      display: inline;
    }
  }
  .title {
    flex: 1;
    font-weight: var(--font-weight-semibold);
    font-size: var(--font-size-md);
  }
  .icon-btn {
    display: grid;
    place-items: center;
    width: 26px;
    height: 26px;
    border-radius: var(--radius-md);
    color: var(--color-text-secondary);
  }
  .icon-btn:hover {
    background: var(--color-bg-hover);
    color: var(--color-text-primary);
  }
  .icon-btn.spinning :global(svg) {
    animation: spin 0.8s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }

  .empty {
    padding: 16px 16px 20px;
    color: var(--color-text-muted);
    line-height: 1.5;
  }

  /* ── The open repository ── */
  .hero {
    display: flex;
    flex-direction: column;
    gap: 10px;
    /* A button won't shrink below its content on its own: without this a long
       branch name pushes the card (and its Open tag) past the window's edge. */
    min-width: 0;
    margin: 0 10px 4px;
    padding: 12px;
    text-align: left;
    border-radius: 10px;
    border: 1px solid var(--color-border);
    background: var(--color-bg-card);
  }
  .hero:hover,
  .hero:focus-visible {
    border-color: var(--color-accent);
    outline: none;
  }
  .hero-top {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    min-width: 0;
  }
  .hero-name {
    display: flex;
    flex-direction: column;
    min-width: 0;
    flex: 1;
  }
  .hero-name .name {
    font-size: var(--font-size-md);
    font-weight: var(--font-weight-semibold);
  }
  .open-tag {
    flex-shrink: 0;
    padding: 2px 8px;
    border-radius: 999px;
    background: var(--color-accent-subtle);
    color: var(--color-accent-text);
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-medium);
  }
  .hero-stats {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .stat {
    padding: 3px 8px;
    border-radius: var(--radius-md);
    background: var(--color-bg-hover);
    color: var(--color-text-secondary);
  }
  .stat b {
    font-weight: var(--font-weight-semibold);
    color: var(--color-text-primary);
  }
  .stat.push b,
  .stat.pull b {
    color: var(--color-accent-text);
  }
  .stat.changed b {
    color: var(--color-warning);
  }
  .stat.ok {
    color: var(--color-success);
  }

  /* ── Every other repository ── */
  .section {
    padding: 12px 16px 4px;
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--color-text-muted);
  }
  .list {
    list-style: none;
    overflow-y: auto;
    min-height: 0;
    padding: 0 6px 6px;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    padding: 7px 8px;
    text-align: left;
    border-radius: 8px;
  }
  .row:hover,
  .row:focus-visible {
    background: var(--color-bg-hover);
    outline: none;
  }
  .row:focus-visible {
    box-shadow: inset 2px 0 0 var(--color-accent);
  }
  .row.unreadable {
    opacity: 0.55;
  }
  .row-text {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-width: 0;
  }
  .name,
  .branch {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .name {
    font-weight: var(--font-weight-medium);
  }
  .branch {
    font-family: var(--font-family-mono);
    font-size: var(--font-size-xs);
    color: var(--color-text-muted);
  }

  .avatar {
    flex-shrink: 0;
    display: grid;
    place-items: center;
    width: 26px;
    height: 26px;
    border-radius: 7px;
    background: hsl(var(--h) 55% 50% / 0.18);
    color: hsl(var(--h) 60% 45%);
    font-weight: var(--font-weight-semibold);
    font-size: var(--font-size-sm);
  }
  :global(:root[data-theme='graphite']) .avatar,
  :global(:root[data-theme='espresso']) .avatar,
  :global(:root[data-theme='dark']) .avatar,
  :global(:root[data-theme='high-contrast']) .avatar {
    color: hsl(var(--h) 70% 72%);
  }
  .avatar.big {
    width: 34px;
    height: 34px;
    border-radius: 9px;
    font-size: var(--font-size-md);
  }

  .pills {
    display: flex;
    gap: 4px;
    flex-shrink: 0;
  }
  .pill {
    padding: 1px 6px;
    border-radius: 999px;
    font-size: var(--font-size-xs);
    font-variant-numeric: tabular-nums;
    background: var(--color-bg-hover);
    color: var(--color-text-secondary);
  }
  .pill.push,
  .pill.pull {
    background: var(--color-accent-subtle);
    color: var(--color-accent-text);
  }
  .pill.changed {
    color: var(--color-warning);
  }
  .pill.ok {
    color: var(--color-success);
  }
  .pill.muted {
    color: var(--color-text-muted);
  }

  /* ── Actions ── */
  .foot {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-top: auto;
    padding: 8px 10px 10px;
    border-top: 1px solid var(--color-border);
  }
  .spacer {
    flex: 1;
  }
  .foot-btn {
    height: 28px;
    padding: 0 12px;
    border-radius: var(--radius-md);
    border: 1px solid var(--color-border-strong);
    background: var(--color-bg-control);
    color: var(--color-text-primary);
    font-weight: var(--font-weight-medium);
  }
  .foot-btn:hover {
    background: var(--color-bg-hover);
  }
  .foot-btn.primary {
    border-color: transparent;
    background: var(--color-accent);
    color: var(--color-text-on-accent, #fff);
  }
  .foot-btn.primary:hover {
    filter: brightness(1.08);
  }
</style>
