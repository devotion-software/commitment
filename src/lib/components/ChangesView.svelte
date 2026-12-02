<script lang="ts">
  import type { RepoStore } from '$lib/stores/repo.svelte';
  import { getCommitDraft, setCommitDraft } from '$lib/stores/commitDrafts';
  import type { StatusEntry, FileStatus } from '$lib/types';
  import TrashSmIcon from '$lib/components/icons/TrashSmIcon.svelte';
  import WarningIcon from '$lib/components/icons/WarningIcon.svelte';
  import CloseIcon from '$lib/components/icons/CloseIcon.svelte';
  import ConfirmDialog from '$lib/components/ui/ConfirmDialog.svelte';
  import ContextMenu from '$lib/components/ui/ContextMenu.svelte';
  import CtxItem from '$lib/components/ui/CtxItem.svelte';
  import CtxSep from '$lib/components/ui/CtxSep.svelte';
  import Checkbox from '$lib/components/ui/Checkbox.svelte';
  import Select from '$lib/components/ui/Select.svelte';
  import { usePreferences } from '$lib/stores/preferences.svelte';
  import { useAccounts } from '$lib/stores/accounts.svelte';
  import type { CommitAuthor } from '$lib/commands/git';
  import { copyText } from '$lib/util/os';
  import { handleListKeydown, focusListItem, mayGrabFocus } from '$lib/util/listNav';
  import { onMount, tick } from 'svelte';

  let {
    repo,
    onOpenFile,
  }: {
    repo: RepoStore;
    /** A file was chosen on purpose (click, or Enter on it), not just arrowed
     *  to. (Unused for now; the inline preview of SPEC §3.3 hooks in here.) */
    onOpenFile?: () => void;
  } = $props();

  const prefs = usePreferences();
  const accounts = useAccounts();

  // Load linked accounts once so the commit-author picker can populate. The
  // store is a shared singleton, so this is cheap and idempotent.
  onMount(() => accounts.load());

  // Accounts that carry an email can serve as a git commit identity.
  const authorAccounts = $derived(accounts.accounts.filter((a) => a.email));

  const authorLabel = (a: (typeof authorAccounts)[number]) =>
    `${a.displayName || a.username} <${a.email}>`;

  // The identity to commit as: the account matching the repo's chosen id, or
  // null to fall back to the repo's git-config user.name/user.email.
  const selectedAuthor = $derived.by<CommitAuthor | null>(() => {
    const a = authorAccounts.find((x) => x.id === repo.commitAuthorId);
    return a && a.email ? { name: a.displayName || a.username, email: a.email } : null;
  });

  // DOM refs + one-shot focus grab so arrow keys work as soon as the view shows.
  let unifiedEl = $state<HTMLUListElement>();
  let stagedEl = $state<HTMLUListElement>();
  let unstagedEl = $state<HTMLUListElement>();
  let grabFocus = $state(false);
  onMount(() => (grabFocus = true));

  // The draft message is saved per repository, so it survives switching to
  // History, to another branch or project, and app restarts.
  let message = $state('');
  let draftPath: string | null = null;
  let draftVersion = -1;
  $effect.pre(() => {
    const path = repo.path;
    const version = repo.draftVersion;
    if (path !== draftPath || version !== draftVersion) {
      draftPath = path;
      draftVersion = version;
      message = getCommitDraft(path);
    }
  });
  $effect(() => {
    const text = message;
    if (draftPath) setCommitDraft(draftPath, text);
  });
  let pendingDiscard = $state<string | null>(null);
  let fileMenu = $state<{
    x: number;
    y: number;
    path: string;
    inStaged: boolean;
    inUnstaged: boolean;
  } | null>(null);

  /** A file in the unified list, collapsing its staged/unstaged entries into one row. */
  interface UnifiedEntry {
    path: string;
    status: FileStatus;
    inStaged: boolean;
    inUnstaged: boolean;
  }

  function openFileMenu(e: MouseEvent, path: string, inStaged: boolean, inUnstaged: boolean) {
    e.preventDefault();
    fileMenu = { x: e.clientX, y: e.clientY, path, inStaged, inUnstaged };
  }

  /** Discard a file, prompting for confirmation unless the user opted out. */
  function requestDiscard(path: string) {
    if (prefs.current.confirmBeforeDiscard) pendingDiscard = path;
    else repo.discard(path);
  }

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

  const separateSections = $derived(prefs.current.separateStagingSections);

  function isSelected(entry: StatusEntry, stagedSide: boolean): boolean {
    return repo.selection?.file === entry.path && repo.selection?.staged === stagedSide;
  }

  // ── Unified (GitHub-Desktop-style) list ─────────────────────────────────────
  // A file can appear in both `staged` and `unstaged` (partial staging), so
  // collapse by path: fully staged → checked, partially staged → indeterminate,
  // not staged → unchecked. Working-tree status wins for the glyph.
  const unified = $derived.by<UnifiedEntry[]>(() => {
    const map = new Map<string, UnifiedEntry>();
    for (const e of unstaged) {
      map.set(e.path, { path: e.path, status: e.status, inStaged: false, inUnstaged: true });
    }
    for (const e of staged) {
      const existing = map.get(e.path);
      if (existing) existing.inStaged = true;
      else map.set(e.path, { path: e.path, status: e.status, inStaged: true, inUnstaged: false });
    }
    return [...map.values()].sort((a, b) => a.path.localeCompare(b.path));
  });

  const allStaged = $derived(
    unified.length > 0 && unified.every((u) => u.inStaged && !u.inUnstaged),
  );
  const anyStaged = $derived(unified.some((u) => u.inStaged));

  /** Toggle a single file's staged state (partial files stage the remainder). */
  function toggleFile(u: UnifiedEntry) {
    if (u.inStaged && !u.inUnstaged) repo.unstage(u.path);
    else repo.stage(u.path);
  }

  /** Master checkbox: stage everything with pending changes, else unstage all. */
  function toggleAll() {
    repo.toggleStageAll();
  }

  function isSelectedPath(path: string): boolean {
    return repo.selection?.file === path;
  }

  /** Select a unified row's diff — prefer the working-tree side when present. */
  function selectUnified(u: UnifiedEntry) {
    repo.select(u.path, !u.inUnstaged);
  }

  // ── Keyboard navigation (GitFox-style arrow movement) ───────────────────────
  const unifiedIndex = $derived(unified.findIndex((u) => u.path === repo.selection?.file));
  const stagedIndex = $derived(
    staged.findIndex((e) => repo.selection?.file === e.path && repo.selection?.staged === true),
  );
  const unstagedIndex = $derived(
    unstaged.findIndex((e) => repo.selection?.file === e.path && repo.selection?.staged === false),
  );

  function rovingTabindex(selIndex: number, i: number): 0 | -1 {
    return (selIndex < 0 ? i === 0 : selIndex === i) ? 0 : -1;
  }

  /**
   * Single-key file actions (no modifiers): `u` unstage, ⌫ discard (asks
   * first when that setting is on). Space stages / unstages via the list;
   * `s` / `d` are the panel-jump keys, so they aren't used here.
   */
  const DISCARD_KEYS = ['Backspace', 'Delete'];
  function fileKeys(e: KeyboardEvent, path: string, inStaged: boolean, inUnstaged: boolean) {
    if (e.metaKey || e.ctrlKey || e.altKey || e.shiftKey || repo.busy) return false;
    if (e.key === 'u' && inStaged) repo.unstage(path);
    else if (DISCARD_KEYS.includes(e.key) && inUnstaged) requestDiscard(path);
    else if (e.key !== 'u' && !DISCARD_KEYS.includes(e.key)) return false;
    e.preventDefault();
    return true;
  }

  function onUnifiedKeydown(e: KeyboardEvent) {
    const cur = unified[unifiedIndex];
    if (cur && fileKeys(e, cur.path, cur.inStaged, cur.inUnstaged)) return;
    handleListKeydown(e, {
      count: unified.length,
      index: unifiedIndex,
      select: (i) => {
        selectUnified(unified[i]);
        focusListItem(unifiedEl, i);
      },
      toggle: (i) => toggleFile(unified[i]),
    });
  }

  function onSideKeydown(e: KeyboardEvent, entries: StatusEntry[], stagedSide: boolean) {
    const el = stagedSide ? stagedEl : unstagedEl;
    const index = entries.findIndex(
      (en) => repo.selection?.file === en.path && repo.selection?.staged === stagedSide,
    );
    const cur = entries[index];
    if (cur && fileKeys(e, cur.path, stagedSide, !stagedSide)) return;
    handleListKeydown(e, {
      count: entries.length,
      index,
      select: (i) => {
        repo.select(entries[i].path, stagedSide);
        focusListItem(el, i);
      },
      toggle: (i) => (stagedSide ? repo.unstage(entries[i].path) : repo.stage(entries[i].path)),
    });
  }

  // Auto-select the first changed file so a diff shows and roving focus has a
  // target; grab focus once when the view first has rows (never mid-refresh,
  // and never while the user is typing a commit message).
  $effect(() => {
    if (!separateSections && !repo.selection && unified.length > 0) {
      selectUnified(unified[0]);
    }
  });
  $effect(() => {
    if (grabFocus && unified.length > 0 && !separateSections) {
      grabFocus = false;
      if (mayGrabFocus()) {
        focusListItem(unifiedEl, unifiedIndex >= 0 ? unifiedIndex : 0);
      }
    }
  });

  /** Focus the selected file in whichever list is showing (or the first). */
  function focusFileList() {
    if (separateSections) {
      const el = unstaged.length ? unstagedEl : stagedEl;
      const idx = unstaged.length ? unstagedIndex : stagedIndex;
      focusListItem(el, idx >= 0 ? idx : 0);
    } else {
      focusListItem(unifiedEl, unifiedIndex >= 0 ? unifiedIndex : 0);
    }
  }

  async function doCommit(force = false) {
    if (!canCommit && !force) return;
    const committed = await repo.commit(message.trim(), force, selectedAuthor);
    if (committed) {
      message = '';
      // Back to the files (if any are left) so the keyboard carries on.
      await tick();
      focusFileList();
    }
  }

  const confidenceOrder: Record<string, number> = { high: 0, medium: 1, low: 2 };
  const sortedFindings = $derived(
    [...repo.secretFindings].sort(
      (a, b) => confidenceOrder[a.confidence] - confidenceOrder[b.confidence],
    ),
  );
</script>

<div class="changes">
  {#if separateSections}
    <section class="pane">
      <header class="pane-header">
        <span>Staged</span>
        <span class="count">{staged.length}</span>
      </header>
      <ul
        class="file-list"
        role="listbox"
        aria-label="Staged files"
        bind:this={stagedEl}
        onkeydown={(e) => onSideKeydown(e, staged, true)}
      >
        {#each staged as entry, i (entry.path)}
          <li
            class="file-row"
            class:selected={isSelected(entry, true)}
            oncontextmenu={(e) => openFileMenu(e, entry.path, true, false)}
          >
            <button
              class="file-main"
              role="option"
              aria-selected={isSelected(entry, true)}
              data-nav-index={i}
              tabindex={rovingTabindex(stagedIndex, i)}
              onclick={() => (repo.select(entry.path, true), onOpenFile?.())}
            >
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
      <ul
        class="file-list"
        role="listbox"
        aria-label="Unstaged changes"
        bind:this={unstagedEl}
        onkeydown={(e) => onSideKeydown(e, unstaged, false)}
      >
        {#each unstaged as entry, i (entry.path)}
          <li
            class="file-row"
            class:selected={isSelected(entry, false)}
            oncontextmenu={(e) => openFileMenu(e, entry.path, false, true)}
          >
            <button
              class="file-main"
              role="option"
              aria-selected={isSelected(entry, false)}
              data-nav-index={i}
              tabindex={rovingTabindex(unstagedIndex, i)}
              onclick={() => (repo.select(entry.path, false), onOpenFile?.())}
            >
              <span class="glyph {entry.status}">{statusGlyph[entry.status] ?? '?'}</span>
              <span class="file-name">{entry.path}</span>
            </button>
            <button
              class="row-action"
              title="Discard changes"
              aria-label={`Discard ${entry.path}`}
              onclick={() => requestDiscard(entry.path)}
              ><TrashSmIcon width={13} height={13} /></button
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
  {:else}
    <section class="pane">
      <header class="pane-header">
        <span class="select-all">
          <Checkbox
            size="sm"
            checked={allStaged}
            indeterminate={anyStaged && !allStaged}
            disabled={unified.length === 0 || repo.busy}
            aria-label={allStaged ? 'Unstage all files' : 'Stage all files'}
            onchange={toggleAll}
          />
          <span>Changes</span>
        </span>
        <span class="count">{staged.length}/{unified.length}</span>
      </header>
      <ul
        class="file-list"
        role="listbox"
        aria-label="Changed files"
        bind:this={unifiedEl}
        onkeydown={onUnifiedKeydown}
      >
        {#each unified as u, i (u.path)}
          <li
            class="file-row"
            class:selected={isSelectedPath(u.path)}
            oncontextmenu={(e) => openFileMenu(e, u.path, u.inStaged, u.inUnstaged)}
          >
            <span class="row-check">
              <Checkbox
                size="sm"
                checked={u.inStaged}
                indeterminate={u.inStaged && u.inUnstaged}
                disabled={repo.busy}
                aria-label={`${u.inStaged && !u.inUnstaged ? 'Unstage' : 'Stage'} ${u.path}`}
                onchange={() => toggleFile(u)}
              />
            </span>
            <button
              class="file-main"
              role="option"
              aria-selected={isSelectedPath(u.path)}
              data-nav-index={i}
              tabindex={(unifiedIndex < 0 ? i === 0 : unifiedIndex === i) ? 0 : -1}
              onclick={() => (selectUnified(u), onOpenFile?.())}
            >
              <span class="glyph {u.status}">{statusGlyph[u.status] ?? '?'}</span>
              <span class="file-name">{u.path}</span>
            </button>
            {#if u.inUnstaged}
              <button
                class="row-action"
                title="Discard changes"
                aria-label={`Discard ${u.path}`}
                onclick={() => requestDiscard(u.path)}
                ><TrashSmIcon width={13} height={13} /></button
              >
            {/if}
          </li>
        {:else}
          <li class="empty">No changes</li>
        {/each}
      </ul>
    </section>
  {/if}

  <section class="commit-box">
    {#if repo.secretFindings.length > 0}
      <div class="secret-warning" role="alert">
        <div class="secret-head">
          <span class="secret-title">
            <WarningIcon width={13} height={13} />
            {repo.secretFindings.length} potential secret{repo.secretFindings.length === 1
              ? ''
              : 's'} detected
          </span>
          <button
            class="secret-dismiss"
            aria-label="Dismiss"
            onclick={() => repo.dismissSecretFindings()}
            ><CloseIcon width={14} height={14} /></button
          >
        </div>
        <ul class="secret-list">
          {#each sortedFindings as f (f.file + f.line + f.ruleId + f.snippet)}
            <li class="secret-item">
              <span class="secret-conf {f.confidence}">{f.confidence}</span>
              <span class="secret-loc mono">{f.file}:{f.line}</span>
              <span class="secret-rule">{f.ruleName}</span>
              <span class="secret-snippet mono">{f.snippet}</span>
            </li>
          {/each}
        </ul>
        <div class="secret-actions">
          <button class="ghost" onclick={() => repo.dismissSecretFindings()}>Review</button>
          <button class="danger" disabled={repo.busy} onclick={() => doCommit(true)}>
            Commit anyway
          </button>
        </div>
      </div>
    {/if}

    <textarea
      bind:value={message}
      placeholder="Commit message (c)"
      rows="3"
      data-commit-message
      title="Commit with ⌘↵ · Esc to go back to the files"
      onkeydown={(e) => {
        if ((e.metaKey || e.ctrlKey) && e.key === 'Enter') {
          e.preventDefault();
          doCommit();
        } else if (e.key === 'Escape') {
          // Step back out of the message to the file list (the draft is kept).
          e.preventDefault();
          focusFileList();
        }
      }}
    ></textarea>
    {#if authorAccounts.length > 0}
      <label class="author-row">
        <span class="author-label">Author</span>
        <Select
          size="sm"
          aria-label="Commit author"
          value={repo.commitAuthorId ?? ''}
          onchange={(v) => (repo.commitAuthorId = v || null)}
          options={[
            { value: '', label: 'Default (git config)' },
            ...authorAccounts.map((a) => ({ value: a.id, label: authorLabel(a) })),
          ]}
          style="flex:1;min-width:0"
        />
      </label>
    {/if}
    <button class="commit-btn" disabled={!canCommit} onclick={() => doCommit()}>
      Commit {staged.length} file{staged.length === 1 ? '' : 's'}
    </button>
  </section>
</div>

{#if fileMenu}
  {@const m = fileMenu}
  <ContextMenu x={m.x} y={m.y} open onclose={() => (fileMenu = null)}>
    {#if m.inUnstaged}
      <CtxItem
        disabled={repo.busy}
        onclick={() => {
          repo.stage(m.path);
          fileMenu = null;
        }}
        shortcut="Space">Stage</CtxItem
      >
    {/if}
    {#if m.inStaged}
      <CtxItem
        disabled={repo.busy}
        onclick={() => {
          repo.unstage(m.path);
          fileMenu = null;
        }}
        shortcut="u">Unstage</CtxItem
      >
    {/if}
    {#if m.inUnstaged}
      <CtxItem
        danger
        disabled={repo.busy}
        onclick={() => {
          requestDiscard(m.path);
          fileMenu = null;
        }}
        shortcut="Backspace">Discard changes…</CtxItem
      >
    {/if}
    <CtxSep />
    <CtxItem
      onclick={() => {
        repo.openInExternalEditor(m.path);
        fileMenu = null;
      }}>Open in editor</CtxItem
    >
    <CtxItem
      onclick={() => {
        copyText(m.path, 'Path copied');
        fileMenu = null;
      }}>Copy path</CtxItem
    >
  </ContextMenu>
{/if}

{#if pendingDiscard}
  <ConfirmDialog
    title="Discard changes"
    message={`Discard all changes to “${pendingDiscard}”? This reverts the file to its last committed state and cannot be undone.`}
    confirmText="Discard"
    danger
    onconfirm={async () => {
      const p = pendingDiscard;
      pendingDiscard = null;
      if (p) await repo.discard(p);
    }}
    oncancel={() => (pendingDiscard = null)}
  />
{/if}

<style>
  /* No background of its own: the center panel's themed glass shows through
     (stacking another translucent layer here made the list look white). */
  .changes {
    display: flex;
    flex-direction: column;
    height: 100%;
  }

  .secret-warning {
    border: 1px solid var(--color-warning);
    border-radius: var(--radius-md);
    background: var(--color-warning-subtle);
    margin-bottom: var(--spacing-2);
    overflow: hidden;
  }
  .secret-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: var(--spacing-1) var(--spacing-2);
  }
  .secret-title {
    display: inline-flex;
    align-items: center;
    gap: var(--spacing-1);
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-semibold);
    color: var(--color-warning);
  }
  .secret-dismiss {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--color-text-muted);
  }
  .secret-dismiss:hover {
    color: var(--color-text-primary);
  }
  .secret-list {
    list-style: none;
    max-height: 120px;
    overflow-y: auto;
    padding: 0 var(--spacing-2);
  }
  .secret-item {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    padding: 2px 0;
    font-size: var(--font-size-xs);
  }
  .secret-conf {
    padding: 0 4px;
    border-radius: var(--radius-xs);
    text-transform: uppercase;
    font-size: 9px;
    font-weight: var(--font-weight-semibold);
  }
  .secret-conf.high {
    background: var(--color-danger-subtle);
    color: var(--color-danger);
  }
  .secret-conf.medium {
    background: var(--color-warning-subtle);
    color: var(--color-warning);
  }
  .secret-conf.low {
    background: var(--color-bg-active);
    color: var(--color-text-muted);
  }
  .secret-loc {
    color: var(--color-text-secondary);
    flex-shrink: 0;
  }
  .secret-rule {
    color: var(--color-text-muted);
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .secret-snippet {
    color: var(--color-text-muted);
  }
  .secret-actions {
    display: flex;
    justify-content: flex-end;
    gap: var(--spacing-2);
    padding: var(--spacing-2);
  }
  .secret-actions .ghost {
    padding: 2px var(--spacing-3);
    border-radius: var(--radius-sm);
    color: var(--color-text-secondary);
  }
  .secret-actions .ghost:hover {
    background: var(--color-bg-hover);
  }
  .secret-actions .danger {
    padding: 2px var(--spacing-3);
    border-radius: var(--radius-sm);
    background: var(--color-danger);
    color: var(--color-text-on-accent);
  }
  .secret-actions .danger:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }
  .mono {
    font-family: var(--font-family-mono);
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
    align-items: center;
    justify-content: space-between;
    padding: var(--spacing-2) var(--spacing-3);
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--color-text-muted);
  }

  .select-all {
    display: inline-flex;
    align-items: center;
    gap: var(--spacing-2);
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
  /* Selected-row styling is centralised in base.css (role/aria-selected). */

  .row-check {
    display: inline-flex;
    align-items: center;
    padding-left: var(--spacing-3);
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
  /* When a checkbox precedes the filename, the checkbox owns the left inset. */
  .row-check + .file-main {
    padding-left: var(--spacing-2);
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
    font-size: var(--font-size-md);
  }

  .row-action {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 22px;
    height: 22px;
    border-radius: var(--radius-sm);
    color: var(--color-text-muted);
    opacity: 0;
  }
  .file-row:hover .row-action,
  .file-row:focus-within .row-action,
  .file-row.selected .row-action {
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

  .author-row {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    min-width: 0;
  }
  .author-label {
    font-size: var(--font-size-xs);
    color: var(--color-text-muted);
    flex-shrink: 0;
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
