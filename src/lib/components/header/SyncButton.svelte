<script lang="ts">
  import type { RepoStore } from '$lib/stores/repo.svelte';
  import ArrowIcon from '$lib/components/icons/ArrowIcon.svelte';
  import RefreshIcon from '$lib/components/icons/RefreshIcon.svelte';
  import UploadIcon from '$lib/components/icons/UploadIcon.svelte';
  import SmallChevronIcon from '$lib/components/icons/SmallChevronIcon.svelte';
  import Spinner from '$lib/components/ui/Spinner.svelte';
  import ContextMenu from '$lib/components/ui/ContextMenu.svelte';
  import CtxItem from '$lib/components/ui/CtxItem.svelte';
  import { useKeybindings } from '$lib/stores/keybindings.svelte';
  import { displayChord } from '$lib/keybindings/keymap';
  import { usePreferences } from '$lib/stores/preferences.svelte';
  import { relativeTime, timeTip } from '$lib/util/time';

  let { repo }: { repo: RepoStore } = $props();

  let menu = $state<{ x: number; y: number } | null>(null);
  let groupEl = $state<HTMLElement>();

  /** The remote to sync with (see RepoStore.syncRemote). */
  const remote = $derived(repo.syncRemote);

  type Mode = 'link' | 'publish' | 'pull' | 'push' | 'fetch';

  // One button that does the most useful sync action for the current state,
  // GitHub Desktop-style. The chevron menu keeps every action reachable.
  const mode = $derived.by<Mode>(() => {
    const s = repo.status;
    if (repo.remotes.length === 0) return 'link';
    if (!s || s.detached || !s.branch) return 'fetch';
    // Merged, and the remote deleted it: nothing to publish.
    if (s.upstreamGone && s.mergedInto) return 'fetch';
    if (!s.upstream) return 'publish';
    if (s.behind > 0) return 'pull';
    if (s.ahead > 0) return 'push';
    return 'fetch';
  });

  const ahead = $derived(repo.status?.ahead ?? 0);
  const behind = $derived(repo.status?.behind ?? 0);

  const label = $derived(
    {
      link: 'Publish repository',
      publish: repo.status?.upstreamGone ? 'Push again' : 'Publish branch',
      pull: 'Pull',
      push: 'Push',
      fetch: 'Fetch',
    }[mode],
  );

  const kb = useKeybindings();
  const chordHint = (id: string) => {
    const chord = kb.chordFor(id);
    return chord ? ` (${displayChord(chord)})` : '';
  };

  const hint = $derived(
    {
      link: 'Link this repository to a remote on GitHub, GitLab, etc.',
      publish: repo.status?.upstreamGone
        ? `${remote} deleted ${repo.status?.branch}; push it there again and track it`
        : `Push ${repo.status?.branch ?? 'this branch'} to ${remote} and track it`,
      pull: `Pull ${behind} commit${behind === 1 ? '' : 's'} from ${repo.status?.upstream}`,
      push: `Push ${ahead} commit${ahead === 1 ? '' : 's'} to ${repo.status?.upstream}`,
      fetch: `Fetch ${remote}`,
    }[mode] +
      {
        link: '',
        publish: chordHint('push'),
        pull: chordHint('pull'),
        push: chordHint('push'),
        fetch: '',
      }[mode],
  );

  // When the remote was last checked, on the button itself: "Nothing new" is
  // only as fresh as the last fetch. Ticks every 30 s; turns to a warning
  // once it's well past the auto-fetch interval (an hour with it off).
  const prefs = usePreferences();
  let now = $state(Date.now());
  $effect(() => {
    const id = setInterval(() => (now = Date.now()), 30_000);
    return () => clearInterval(id);
  });
  const lastFetched = $derived(repo.remoteOverview?.lastFetched ?? null);
  const showChecked = $derived(mode !== 'link' && mode !== 'publish');
  const staleAfter = $derived(
    (prefs.current.autoFetchMinutes > 0 ? prefs.current.autoFetchMinutes * 3 : 60) * 60,
  );
  const stale = $derived(lastFetched === null || now / 1000 - lastFetched > staleAfter);
  const checked = $derived(lastFetched === null ? 'never checked' : relativeTime(lastFetched, now));
  const checkedTip = $derived(
    lastFetched === null
      ? `${remote} hasn't been fetched yet`
      : `Last checked ${remote} ${relativeTime(lastFetched, now)} (${timeTip(lastFetched)})`,
  );

  function run() {
    switch (mode) {
      case 'link':
        repo.addRemoteOpen = true;
        break;
      case 'publish':
      case 'push':
        repo.push(remote);
        break;
      case 'pull':
        repo.pull(remote);
        break;
      case 'fetch':
        repo.fetch(remote);
        break;
    }
  }

  const t = $derived(repo.transfer);
  const pct = $derived(t && t.total ? Math.floor((t.done / t.total) * 100) : null);
  const progressLabel = $derived.by(() => {
    if (!t) return '';
    if (t.cancelling) return 'Stopping…';
    const verb = { fetch: 'Fetching', pull: 'Pulling', push: 'Pushing' }[t.op];
    return pct === null ? `${verb}…` : `${verb}… ${pct}%`;
  });
  const progressTitle = $derived.by(() => {
    if (!t?.total) return progressLabel;
    const what = t.phase === 'sending' ? 'sent' : 'received';
    return `${t.done} of ${t.total} objects ${what} (${(t.bytes / 1024 / 1024).toFixed(1)} MB)`;
  });

  function openMenu() {
    if (!groupEl) return;
    const r = groupEl.getBoundingClientRect();
    menu = { x: r.right - 180, y: r.bottom + 6 };
  }
</script>

<div class="sync" bind:this={groupEl}>
  <button
    class="main"
    title={t ? progressTitle : showChecked ? `${hint}\n${checkedTip}` : hint}
    disabled={repo.busy}
    onclick={run}
  >
    <span class="icon">
      {#if repo.busy}
        <Spinner size={11} label="Working" />
      {:else if mode === 'pull'}
        <ArrowIcon direction="down" width={12} height={12} />
      {:else if mode === 'push'}
        <ArrowIcon direction="up" width={12} height={12} />
      {:else if mode === 'link' || mode === 'publish'}
        <UploadIcon width={12} height={12} />
      {:else}
        <RefreshIcon width={12} height={12} />
      {/if}
    </span>
    <span>{t ? progressLabel : label}</span>
    {#if !t && (mode === 'pull' || mode === 'push')}
      <span class="counts">
        {#if behind > 0}<span>↓{behind}</span>{/if}
        {#if ahead > 0}<span>↑{ahead}</span>{/if}
      </span>
    {/if}
    {#if !t && showChecked}
      <span class="checked" class:stale data-testid="last-checked">{checked}</span>
    {/if}
  </button>
  {#if t}
    <button
      class="more cancel"
      title={t.op === 'push' ? 'Stop the push (only before it starts sending)' : `Stop the ${t.op}`}
      aria-label="Cancel {t.op}"
      disabled={t.cancelling}
      onclick={() => void repo.cancelTransfer()}>✕</button
    >
  {:else if repo.remotes.length > 0}
    <button
      class="more"
      title="More sync actions"
      aria-label="More sync actions"
      aria-haspopup="menu"
      disabled={repo.busy}
      onclick={openMenu}><SmallChevronIcon /></button
    >
  {/if}
</div>

{#if menu}
  <ContextMenu x={menu.x} y={menu.y} open minWidth={180} onclose={() => (menu = null)}>
    <CtxItem
      onclick={() => {
        repo.fetch(remote);
        menu = null;
      }}>Fetch {remote}</CtxItem
    >
    <CtxItem
      disabled={!repo.status?.branch}
      onclick={() => {
        repo.pull(remote);
        menu = null;
      }}
      shortcut={kb.chordFor('pull')}>Pull{behind > 0 ? ` (${behind})` : ''}</CtxItem
    >
    <CtxItem
      disabled={!repo.status?.branch}
      onclick={() => {
        repo.push(remote);
        menu = null;
      }}
      shortcut={kb.chordFor('push')}>Push{ahead > 0 ? ` (${ahead})` : ''}</CtxItem
    >
  </ContextMenu>
{/if}

<style>
  .sync {
    display: inline-flex;
    align-items: stretch;
    height: 26px;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-md);
    background: var(--color-bg-primary);
    overflow: hidden;
  }

  .main,
  .more {
    display: inline-flex;
    align-items: center;
    color: var(--color-text-primary);
    font-size: var(--font-size-sm);
  }
  .main {
    gap: var(--spacing-1);
    padding: 0 var(--spacing-2);
  }
  .more {
    justify-content: center;
    width: 22px;
    border-left: 1px solid var(--color-border);
    color: var(--color-text-muted);
  }
  .main:hover:not(:disabled),
  .more:hover:not(:disabled) {
    background: var(--color-bg-hover);
  }
  .main:disabled,
  .more:disabled {
    cursor: default;
  }

  .cancel {
    font-size: var(--font-size-xs);
  }
  .cancel:hover:not(:disabled) {
    color: var(--color-danger);
  }

  .icon {
    display: inline-flex;
    color: var(--color-text-muted);
  }

  .checked {
    color: var(--color-text-faint);
    font-size: var(--font-size-xs);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  .checked.stale {
    color: var(--color-warning);
  }

  .counts {
    display: inline-flex;
    gap: 4px;
    color: var(--color-accent);
    font-weight: var(--font-weight-semibold);
    font-variant-numeric: tabular-nums;
  }
</style>
