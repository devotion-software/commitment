<!--
  Clone a repository: pick one your linked accounts can reach (grouped by
  owner — you, then your organisations / groups / workspaces) or paste its
  URL. The location starts at Settings › Git › Cloning's default, and a
  picked repository is cloned over HTTPS or SSH as set there.
-->
<script module lang="ts">
  import type { RemoteRepo } from '$lib/commands/forge';

  /** Each account's repositories, kept for the session so reopening is instant. */
  const repoCache = new Map<string, RemoteRepo[]>();

  /** Test-only. */
  export function __clearCloneRepoCache(): void {
    repoCache.clear();
  }
</script>

<script lang="ts">
  import { tick } from 'svelte';
  import { open as openDirDialog } from '@tauri-apps/plugin-dialog';
  import Modal from '$lib/components/Modal.svelte';
  import Spinner from '$lib/components/ui/Spinner.svelte';
  import ActionButton from '$lib/components/ui/ActionButton.svelte';
  import CloseIcon from '$lib/components/icons/CloseIcon.svelte';
  import LockIcon from '$lib/components/icons/LockIcon.svelte';
  import { cloneRepo } from '$lib/commands/repo';
  import { listen } from '@tauri-apps/api/event';
  import { listAccountRepos } from '$lib/commands/forge';
  import { useAccounts } from '$lib/stores/accounts.svelte';
  import { usePreferences } from '$lib/stores/preferences.svelte';
  import { fuzzyFilter } from '$lib/util/fuzzy';
  import type { Account, AppError } from '$lib/types';

  let { open = $bindable(), onCloned }: { open: boolean; onCloned: (_path: string) => void } =
    $props();

  const accounts = useAccounts();
  const prefs = usePreferences();

  let url = $state('');
  let location = $state('');
  let folder = $state('');
  let folderEdited = $state(false);
  let cloning = $state(false);
  let error = $state<string | null>(null);

  // ── Your repositories ──────────────────────────────────────────────────────
  type AccountRepos = { loading: boolean; error: string | null; repos: RemoteRepo[] };
  let byAccount = $state<Record<string, AccountRepos>>({});
  let query = $state('');
  /** Highlighted row in the list (keyboard), as an index into `pickable`. */
  let highlight = $state(0);
  /** The repository whose URL is in the URL field, if one was picked. */
  let pickedKey = $state<string | null>(null);
  let listEl = $state<HTMLElement>();

  const forgeAccounts = $derived(accounts.accounts.filter((a) => a.provider !== 'generic'));

  async function loadRepos(a: Account) {
    const cached = repoCache.get(a.id);
    if (cached) {
      byAccount[a.id] = { loading: false, error: null, repos: cached };
      return;
    }
    byAccount[a.id] = { loading: true, error: null, repos: [] };
    try {
      const repos = await listAccountRepos(a.id);
      repoCache.set(a.id, repos);
      byAccount[a.id] = { loading: false, error: null, repos };
    } catch (e) {
      byAccount[a.id] = {
        loading: false,
        error: (e as AppError)?.message ?? String(e),
        repos: [],
      };
    }
  }

  let wasOpen = false;
  $effect(() => {
    if (open && !wasOpen) {
      if (!location) location = prefs.current.cloneLocation;
      if (!accounts.accounts.length) void accounts.load();
    }
    wasOpen = open;
  });
  $effect(() => {
    if (!open) return;
    for (const a of forgeAccounts) if (!byAccount[a.id]) void loadRepos(a);
  });

  type Item = { key: string; repo: RemoteRepo; account: Account };
  type Row = { kind: 'header'; label: string; key: string } | ({ kind: 'repo' } & Item);

  const showAccount = $derived(forgeAccounts.length > 1);
  const loadingAny = $derived(forgeAccounts.some((a) => byAccount[a.id]?.loading));
  const problems = $derived(
    forgeAccounts
      .filter((a) => byAccount[a.id]?.error)
      .map((a) => `${a.username} on ${a.host}: ${byAccount[a.id].error}`),
  );

  const rows = $derived.by<Row[]>(() => {
    const all: Item[] = [];
    for (const a of forgeAccounts) {
      const repos = byAccount[a.id]?.repos ?? [];
      // Yours first, then each owner by name; the forge's order (most
      // recently active first) within each.
      const mine = (r: RemoteRepo) => r.owner.toLowerCase() === a.username.toLowerCase();
      const ordered = [...repos].sort(
        (x, y) => Number(mine(y)) - Number(mine(x)) || x.owner.localeCompare(y.owner),
      );
      for (const repo of ordered) all.push({ key: `${a.id}:${repo.fullName}`, repo, account: a });
    }
    const matched = fuzzyFilter(all, query.trim(), (i) => i.repo.fullName);
    // Group by account + owner, in the order each group first appears.
    const groups = new Map<string, { label: string; items: Item[] }>();
    for (const i of matched) {
      const g = `${i.account.id}:${i.repo.owner}`;
      if (!groups.has(g)) {
        const who = showAccount ? ` · ${i.account.username} on ${i.account.host}` : '';
        groups.set(g, { label: `${i.repo.owner}${who}`, items: [] });
      }
      groups.get(g)!.items.push(i);
    }
    const out: Row[] = [];
    for (const [key, g] of groups) {
      out.push({ kind: 'header', label: g.label, key: `h:${key}` });
      for (const i of g.items) out.push({ kind: 'repo', ...i });
    }
    return out;
  });
  const pickable = $derived(rows.filter((r): r is { kind: 'repo' } & Item => r.kind === 'repo'));

  $effect(() => {
    // Keep the highlight on a row while the list changes.
    if (highlight >= pickable.length) highlight = Math.max(0, pickable.length - 1);
  });

  function urlFor(repo: RemoteRepo): string {
    return prefs.current.cloneProtocol === 'ssh' && repo.sshUrl ? repo.sshUrl : repo.httpsUrl;
  }

  function pick(item: Item) {
    pickedKey = item.key;
    url = urlFor(item.repo);
    folderEdited = false;
    folder = item.repo.name;
    highlight = pickable.findIndex((p) => p.key === item.key);
  }

  async function moveHighlight(dir: 1 | -1) {
    if (!pickable.length) return;
    highlight = Math.min(pickable.length - 1, Math.max(0, highlight + dir));
    await tick();
    listEl?.querySelector(`[data-repo-index="${highlight}"]`)?.scrollIntoView({ block: 'nearest' });
  }

  function onFilterKeydown(e: KeyboardEvent) {
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      void moveHighlight(e.key === 'ArrowDown' ? 1 : -1);
    } else if (e.key === 'Enter' && !(e.metaKey || e.ctrlKey)) {
      e.preventDefault();
      const item = pickable[highlight];
      if (item) pick(item);
    }
  }

  // ── URL, location, folder ──────────────────────────────────────────────────

  /** Derive a repository folder name from a clone URL. */
  function nameFromUrl(u: string): string {
    const trimmed = u.trim().replace(/\/+$/, '');
    // Handle scp-style git@host:owner/repo.git and https URLs alike.
    const seg = trimmed.split(/[/:]/).pop() ?? '';
    return seg.replace(/\.git$/i, '');
  }

  // Keep the folder name in sync with the URL until the user edits it manually.
  $effect(() => {
    const derived = nameFromUrl(url);
    if (!folderEdited) folder = derived;
  });

  const dest = $derived(location && folder ? `${location.replace(/\/+$/, '')}/${folder}` : '');
  const canClone = $derived(
    !cloning && url.trim().length > 0 && location.length > 0 && folder.length > 0,
  );

  async function pickLocation() {
    const picked = await openDirDialog({
      directory: true,
      multiple: false,
      title: 'Choose Location',
    });
    if (typeof picked === 'string') location = picked;
  }

  function reset() {
    url = '';
    location = '';
    folder = '';
    folderEdited = false;
    error = null;
    query = '';
    highlight = 0;
    pickedKey = null;
  }

  function cancel() {
    if (cloning) return;
    reset();
    open = false;
  }

  /** Objects received of the total, while a clone runs. */
  let progress = $state<{ received: number; total: number } | null>(null);
  const percent = $derived(
    progress && progress.total ? Math.floor((progress.received / progress.total) * 100) : null,
  );

  async function submit() {
    if (!canClone) return;
    cloning = true;
    error = null;
    progress = null;
    const unlisten = await listen<{ received: number; total: number }>(
      'clone-progress',
      (e) => (progress = e.payload),
    ).catch(() => () => {});
    try {
      const canonical = await cloneRepo(url.trim(), dest);
      onCloned(canonical);
      reset();
      open = false;
    } catch (e) {
      error = (e as AppError)?.message ?? String(e);
    } finally {
      unlisten();
      cloning = false;
      progress = null;
    }
  }
</script>

{#if open}
  <Modal label="Clone repository" onbackdropclick={cancel}>
    <div
      class="dialog"
      role="dialog"
      tabindex="-1"
      aria-label="Clone repository"
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => {
        e.stopPropagation();
        if (e.key === 'Escape') cancel();
        else if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) {
          e.preventDefault();
          void submit();
        }
      }}
    >
      <header class="dialog-header">
        <h2>Clone repository</h2>
        <button class="close" aria-label="Close" onclick={cancel} disabled={cloning}>
          <CloseIcon width={16} height={16} />
        </button>
      </header>

      <div class="body">
        {#if forgeAccounts.length}
          <div class="field">
            <span class="field-label">Your repositories</span>
            <!-- svelte-ignore a11y_autofocus -->
            <input
              autofocus
              class="input"
              placeholder="Filter by name or owner"
              aria-label="Filter your repositories"
              bind:value={query}
              disabled={cloning}
              oninput={() => (highlight = 0)}
              onkeydown={onFilterKeydown}
            />
            <div class="repo-list" role="listbox" aria-label="Your repositories" bind:this={listEl}>
              {#each rows as row (row.key)}
                {#if row.kind === 'header'}
                  <div class="group" role="presentation">{row.label}</div>
                {:else}
                  {@const index = pickable.indexOf(row)}
                  <button
                    class="repo"
                    role="option"
                    tabindex="-1"
                    data-repo-index={index}
                    aria-selected={pickedKey === row.key}
                    class:picked={pickedKey === row.key}
                    class:highlight={index === highlight}
                    title={row.repo.description ?? row.repo.fullName}
                    onclick={() => pick(row)}
                  >
                    <span class="repo-name">{row.repo.name}</span>
                    {#if row.repo.private}<span class="lock" title="Private"
                        ><LockIcon width={11} height={11} /></span
                      >{/if}
                    {#if row.repo.description}<span class="repo-desc">{row.repo.description}</span
                      >{/if}
                  </button>
                {/if}
              {:else}
                <p class="list-note">
                  {#if loadingAny}
                    <Spinner size={12} /> Finding your repositories…
                  {:else if query.trim()}
                    No repositories match “{query.trim()}”.
                  {:else}
                    No repositories found.
                  {/if}
                </p>
              {/each}
              {#if loadingAny && rows.length}
                <p class="list-note"><Spinner size={12} /> Finding more…</p>
              {/if}
            </div>
            {#each problems as p (p)}
              <p class="list-problem">Couldn't list {p}</p>
            {/each}
          </div>
        {/if}

        <label class="field">
          <span class="field-label">Repository URL</span>
          <!-- svelte-ignore a11y_autofocus -->
          <input
            autofocus={!forgeAccounts.length}
            class="input"
            placeholder="https://github.com/owner/repo.git"
            bind:value={url}
            disabled={cloning}
            oninput={() => (pickedKey = null)}
            onkeydown={(e) => {
              if (e.key === 'Enter' && canClone) submit();
            }}
          />
        </label>

        <label class="field">
          <span class="field-label">Location</span>
          <div class="location-row">
            <input
              class="input"
              placeholder="Parent folder for the clone"
              bind:value={location}
              disabled={cloning}
            />
            <ActionButton size="md" onclick={pickLocation} disabled={cloning}>Browse…</ActionButton>
          </div>
        </label>

        <label class="field">
          <span class="field-label">Folder name</span>
          <input
            class="input"
            placeholder="repo"
            bind:value={folder}
            disabled={cloning}
            oninput={() => (folderEdited = true)}
            onkeydown={(e) => {
              if (e.key === 'Enter' && canClone) submit();
            }}
          />
        </label>

        {#if dest}
          <p class="dest-preview" title={dest}>Clones into <span class="mono">{dest}</span></p>
        {/if}

        {#if error}
          <p class="error" role="alert">{error}</p>
        {/if}
      </div>

      <footer class="dialog-footer">
        <ActionButton size="md" onclick={cancel} disabled={cloning} chord="Escape"
          >Cancel</ActionButton
        >
        <ActionButton
          size="md"
          variant="primary"
          onclick={submit}
          disabled={!canClone}
          chord="Mod+Enter"
        >
          {#if cloning}<Spinner size={12} />
            {percent === null ? 'Cloning…' : `Cloning… ${percent}%`}{:else}Clone{/if}
        </ActionButton>
      </footer>
    </div>
  </Modal>
{/if}

<style>
  .dialog {
    width: min(560px, 92vw);
    max-height: 90vh;
    display: flex;
    flex-direction: column;
    /* The same solid surface as every other dialog: the page behind is
       blurred, not shown through. */
    background: var(--color-bg-overlay);
    -webkit-backdrop-filter: blur(24px);
    backdrop-filter: blur(24px);
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-overlay);
    overflow: hidden;
  }

  .dialog-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: var(--spacing-3) var(--spacing-4);
    border-bottom: 1px solid var(--color-border);
  }
  .dialog-header h2 {
    font-size: var(--font-size-md);
    font-weight: var(--font-weight-semibold);
  }
  .close {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 26px;
    height: 26px;
    border-radius: var(--radius-sm);
    color: var(--color-text-muted);
  }
  .close:hover:not(:disabled) {
    background: var(--color-bg-hover);
    color: var(--color-text-primary);
  }

  .body {
    display: flex;
    flex-direction: column;
    gap: var(--spacing-3);
    padding: var(--spacing-4);
    overflow-y: auto;
    min-height: 0;
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: var(--spacing-1);
  }
  .field-label {
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
    color: var(--color-text-secondary);
  }

  .input {
    width: 100%;
    height: var(--control-height);
    padding: 0 var(--spacing-3);
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-md);
    background: var(--color-bg-input);
    color: var(--color-text-primary);
    font-size: var(--font-size-sm);
  }
  .input:focus {
    outline: none;
    border-color: var(--color-accent);
  }

  .repo-list {
    height: 220px;
    overflow-y: auto;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-md);
    background: var(--color-bg-input);
    padding: 2px 0;
  }
  .group {
    position: sticky;
    top: 0;
    padding: 6px var(--spacing-3) 2px;
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
    color: var(--color-text-muted);
    background: var(--color-bg-overlay);
  }
  .repo {
    display: flex;
    align-items: baseline;
    gap: var(--spacing-2);
    width: 100%;
    padding: 4px var(--spacing-3) 4px var(--spacing-4);
    text-align: left;
    font-size: var(--font-size-sm);
    color: var(--color-text-primary);
    min-width: 0;
  }
  .repo:hover {
    background: var(--color-bg-hover);
  }
  .repo.highlight {
    background: var(--color-bg-hover);
  }
  .repo.picked {
    background: var(--color-accent-subtle);
  }
  .repo-name {
    flex-shrink: 0;
    font-weight: var(--font-weight-medium);
  }
  .lock {
    flex-shrink: 0;
    color: var(--color-text-muted);
    align-self: center;
    display: inline-flex;
  }
  .repo-desc {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--color-text-muted);
    font-size: var(--font-size-xs);
  }
  .list-note {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    padding: var(--spacing-2) var(--spacing-3);
    font-size: var(--font-size-sm);
    color: var(--color-text-muted);
  }
  .list-problem {
    font-size: var(--font-size-xs);
    color: var(--color-warning, var(--color-text-muted));
  }

  .location-row {
    display: flex;
    gap: var(--spacing-2);
  }

  .dest-preview {
    font-size: var(--font-size-xs);
    color: var(--color-text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .mono {
    font-family: var(--font-mono);
  }
  .error {
    font-size: var(--font-size-sm);
    color: var(--color-danger, #e5534b);
  }

  .dialog-footer {
    display: flex;
    justify-content: flex-end;
    gap: var(--spacing-2);
    padding: var(--spacing-3) var(--spacing-4);
    border-top: 1px solid var(--color-border);
  }
  .close:disabled {
    opacity: 0.55;
    cursor: not-allowed;
  }
</style>
