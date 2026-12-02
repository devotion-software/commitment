<script lang="ts">
  /**
   * The Changes view (SPEC §3): a centred column of four cards with a down
   * arrow between each — Changed ↓ Staged ↓ Committed ↓ On <forge> — showing
   * where work is. Each file row unfolds an inline diff preview while the diff
   * panel is closed; with it open, choosing a file shows it there.
   */
  import type { RepoStore, ChangesSection } from '$lib/stores/repo.svelte';
  import { getCommitDraft, setCommitDraft } from '$lib/stores/commitDrafts';
  import type { StatusEntry } from '$lib/types';
  import WarningIcon from '$lib/components/icons/WarningIcon.svelte';
  import CloseIcon from '$lib/components/icons/CloseIcon.svelte';
  import ConfirmDialog from '$lib/components/ui/ConfirmDialog.svelte';
  import ContextMenu from '$lib/components/ui/ContextMenu.svelte';
  import CtxItem from '$lib/components/ui/CtxItem.svelte';
  import CtxSep from '$lib/components/ui/CtxSep.svelte';
  import Select from '$lib/components/ui/Select.svelte';
  import ActionButton from '$lib/components/ui/ActionButton.svelte';
  import Kbd from '$lib/components/ui/Kbd.svelte';
  import SectionCard from '$lib/components/changes/SectionCard.svelte';
  import InlinePreview from '$lib/components/changes/InlinePreview.svelte';
  import ScrollRows from '$lib/components/changes/ScrollRows.svelte';
  import { usePreferences } from '$lib/stores/preferences.svelte';
  import { usePanels } from '$lib/stores/panels.svelte';
  import { useAccounts } from '$lib/stores/accounts.svelte';
  import { useKeybindings } from '$lib/stores/keybindings.svelte';
  import type { CommitAuthor } from '$lib/commands/git';
  import { copyText } from '$lib/util/os';
  import { handleListKeydown, focusListItem, mayGrabFocus } from '$lib/util/listNav';
  import { fileParts, plural, remoteLabel, statusWord, thisComputer } from '$lib/util/wording';
  import { fullTime, shortTime } from '$lib/util/time';
  import { onMount, tick, untrack } from 'svelte';

  let {
    repo,
  }: {
    repo: RepoStore;
  } = $props();

  const prefs = usePreferences();
  const panels = usePanels();
  const accounts = useAccounts();
  const kb = useKeybindings();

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

  /** Discard a file, prompting for confirmation unless the user opted out. */
  function requestDiscard(path: string) {
    if (prefs.current.confirmBeforeDiscard) pendingDiscard = path;
    else repo.discard(path);
  }

  // ── The two file lists ─────────────────────────────────────────────────────

  type Side = 'changed' | 'staged';

  const changed = $derived(repo.status?.unstaged ?? []);
  const staged = $derived(repo.status?.staged ?? []);
  const changedByPath = $derived(new Map(changed.map((e) => [e.path, e])));
  const stagedByPath = $derived(new Map(staged.map((e) => [e.path, e])));
  const canCommit = $derived(staged.length > 0 && message.trim().length > 0 && !repo.busy);

  const entries = (side: Side) => (side === 'changed' ? changed : staged);
  const isStagedSide = (side: Side) => side === 'staged';

  /** Mirrors SectionCard's rule, for moving between the two lists. */
  const isOpen = (id: ChangesSection, hasAction: boolean) => repo.sectionOverrides[id] ?? hasAction;

  /** A partly staged file is in both lists; say how much is on this side. */
  function partialText(side: Side, e: StatusEntry): string | null {
    if (side === 'changed') {
      if (!stagedByPath.has(e.path)) return null;
      return `${plural(e.additions + e.deletions, 'line')} not staged`;
    }
    const rest = changedByPath.get(e.path);
    if (!rest) return null;
    const here = e.additions + e.deletions;
    return `${here} of ${here + rest.additions + rest.deletions} lines`;
  }

  function isSelected(side: Side, e: StatusEntry): boolean {
    return repo.selection?.file === e.path && repo.selection?.staged === isStagedSide(side);
  }

  function selectedIndex(side: Side): number {
    return entries(side).findIndex((e) => isSelected(side, e));
  }

  let rootEl = $state<HTMLDivElement>();
  const listEl = (side: Side) =>
    rootEl?.querySelector<HTMLElement>(`[data-file-list="${side}"]`) ?? null;

  async function selectAndFocus(side: Side, i: number) {
    const e = entries(side)[i];
    if (!e) return;
    focusListItem(listEl(side), i);
    await repo.select(e.path, isStagedSide(side));
  }

  // ── Inline preview (SPEC §3.3) ─────────────────────────────────────────────
  // With the diff panel closed, choosing a row unfolds the start of its diff
  // beneath it; with the panel open, the panel shows the chosen file instead.

  let previewKey = $state<string | null>(null);
  const keyOf = (side: Side, e: StatusEntry) => `${side}:${e.path}`;

  function choose(side: Side, e: StatusEntry) {
    void repo.select(e.path, isStagedSide(side));
    if (panels.details) return;
    const key = keyOf(side, e);
    previewKey = previewKey === key ? null : key;
  }

  /** ⇧⏎ / "Open full diff": the file in the diff panel. */
  function openFull(side: Side, e: StatusEntry) {
    void repo.select(e.path, isStagedSide(side));
    previewKey = null;
    panels.setDetails(true);
  }

  // Opening the panel puts the preview away.
  $effect(() => {
    if (panels.details) untrack(() => (previewKey = null));
  });

  /** The selected row's diff, once loaded (null while it loads). */
  function previewDiff(side: Side, e: StatusEntry) {
    const d = repo.diff;
    return d && d.path === e.path && isSelected(side, e) ? d : null;
  }

  // ── Staging, keeping the keyboard on the list ──────────────────────────────

  /** Stage (Changed) or unstage (Staged) row `i`, then select the row that
   *  took its place, or follow the file if its list emptied. */
  async function moveRow(side: Side, i: number) {
    const e = entries(side)[i];
    if (!e || repo.busy) return;
    if (side === 'changed') await repo.stage(e.path);
    else await repo.unstage(e.path);
    await tick();
    const list = entries(side);
    if (list.length) {
      await selectAndFocus(side, Math.min(i, list.length - 1));
      return;
    }
    const other: Side = side === 'changed' ? 'staged' : 'changed';
    const j = entries(other).findIndex((x) => x.path === e.path);
    if (j >= 0) await selectAndFocus(other, j);
  }

  function moveSelected(side: Side) {
    const i = selectedIndex(side);
    if (i >= 0) void moveRow(side, i);
  }

  /**
   * Row keys: Space stages / unstages, ⏎ toggles the preview, ⇧⏎ opens the
   * full diff, `u` unstages, ⌫ discards (asking first when that setting is
   * on). ↓ off the end of Changed carries on into Staged, and ↑ back.
   */
  const DISCARD_KEYS = ['Backspace', 'Delete'];
  function onListKeydown(e: KeyboardEvent, side: Side) {
    const list = entries(side);
    const i = selectedIndex(side);
    const cur = list[i];
    const plain = !e.metaKey && !e.ctrlKey && !e.altKey && !e.shiftKey;
    if (cur && e.key === 'Enter' && e.shiftKey) {
      e.preventDefault();
      openFull(side, cur);
      return;
    }
    if (cur && plain && !repo.busy) {
      if (e.key === 'u' && (side === 'staged' || stagedByPath.has(cur.path))) {
        e.preventDefault();
        void repo.unstage(cur.path);
        return;
      }
      if (DISCARD_KEYS.includes(e.key) && side === 'changed') {
        e.preventDefault();
        requestDiscard(cur.path);
        return;
      }
    }
    if (plain && e.key === 'ArrowDown' && side === 'changed' && i === list.length - 1) {
      if (staged.length && isOpen('staged', staged.length > 0)) {
        e.preventDefault();
        void selectAndFocus('staged', 0);
        return;
      }
    }
    if (plain && e.key === 'ArrowUp' && side === 'staged' && i <= 0) {
      if (changed.length && isOpen('changed', changed.length > 0)) {
        e.preventDefault();
        void selectAndFocus('changed', changed.length - 1);
        return;
      }
    }
    handleListKeydown(e, {
      count: list.length,
      index: i,
      select: (j) => void selectAndFocus(side, j),
      toggle: (j) => void moveRow(side, j),
      activate: (j) => choose(side, list[j]),
    });
  }

  function openFileMenu(e: MouseEvent, path: string) {
    e.preventDefault();
    fileMenu = {
      x: e.clientX,
      y: e.clientY,
      path,
      inStaged: stagedByPath.has(path),
      inUnstaged: changedByPath.has(path),
    };
  }

  // Keep a file selected so the diff panel and roving focus have a target:
  // the first changed file (else the first staged) whenever the selection
  // isn't in its list any more.
  $effect(() => {
    // Read both lists up front so this re-runs when the status arrives (a
    // short-circuit on an empty selection would otherwise never track them).
    const lists = { changed, staged };
    const sel = repo.selection;
    const valid =
      !!sel && (sel.staged ? lists.staged : lists.changed).some((e) => e.path === sel.file);
    if (valid) return;
    untrack(() => {
      if (changed[0]) void repo.select(changed[0].path, false);
      else if (staged[0]) void repo.select(staged[0].path, true);
      else if (sel) repo.clearSelection();
    });
  });

  // Grab focus once when the view first has rows (never mid-refresh, and
  // never while the user is typing a commit message).
  let grabFocus = $state(false);
  onMount(() => (grabFocus = true));
  $effect(() => {
    if (!grabFocus || (!changed.length && !staged.length) || !repo.selection) return;
    grabFocus = false;
    if (mayGrabFocus()) untrack(() => focusFileList());
  });

  /** Focus the selected file in its list (or the first file). */
  function focusFileList() {
    for (const side of ['changed', 'staged'] as Side[]) {
      const i = selectedIndex(side);
      if (i >= 0) return focusListItem(listEl(side), i);
    }
    if (changed.length) focusListItem(listEl('changed'), 0);
    else if (staged.length) focusListItem(listEl('staged'), 0);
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

  // ── Committed and On <forge> ───────────────────────────────────────────────
  // Their full contents (commit list, Push / Fetch / Pull) arrive in SPEC §14
  // step 5; for now each says where the branch stands.

  const status = $derived(repo.status);
  const remote = $derived(remoteLabel(repo.remotes, status?.upstream));
  const ahead = $derived(status?.ahead ?? 0);
  const behind = $derived(status?.behind ?? 0);
  /** A branch with somewhere to push it, but no upstream yet. */
  const unpublished = $derived(!!status?.branch && !status?.upstream && repo.remotes.length > 0);

  /** Commits to push: ahead of the upstream, or — unpublished — every commit
   *  not on any remote branch. None without a remote to push to. */
  const pushCount = $derived(
    repo.remotes.length === 0 ? 0 : unpublished ? repo.unpushed.length : ahead,
  );

  // Committed rows: ↑/↓ move, ⏎ or a click opens the commit in History.
  let commitCursor = $state(0);
  async function openCommit(i: number) {
    const c = repo.unpushed[i];
    if (!c) return;
    commitCursor = i;
    await repo.setView('history');
    await repo.selectCommit(c.oid);
  }
  function onCommitsKeydown(e: KeyboardEvent) {
    handleListKeydown(e, {
      count: repo.unpushed.length,
      index: Math.min(commitCursor, repo.unpushed.length - 1),
      select: (i) => {
        commitCursor = i;
        focusListItem(rootEl?.querySelector<HTMLElement>('[data-commit-list]'), i);
      },
      activate: (i) => void openCommit(i),
    });
  }

  const remoteStatus = $derived(
    repo.remotes.length === 0
      ? 'no remote yet'
      : unpublished
        ? 'branch not there yet'
        : behind > 0
          ? `↓ ${behind} to pull`
          : 'nothing new to pull',
  );

  /** ⇧⌘S stages everything when anything is unstaged, else unstages all;
   *  its keycap shows on whichever button it would press. */
  const stageAllChord = $derived(kb.chordFor('stage-all'));
</script>

<div class="changes" bind:this={rootEl}>
  <div class="column">
    <SectionCard
      {repo}
      id="changed"
      title="Changed"
      description="edited, not staged yet"
      count={changed.length}
      tone="warning"
      hasAction={changed.length > 0}
    >
      {#snippet actions()}
        <ActionButton
          chord="Space"
          disabled={selectedIndex('changed') < 0 || repo.busy}
          title="Stage the selected file"
          onclick={() => moveSelected('changed')}>Stage</ActionButton
        >
        <ActionButton
          chord={changed.length ? stageAllChord : null}
          disabled={!changed.length || repo.busy}
          onclick={() => repo.stageAll(changed.map((e) => e.path))}>Stage all</ActionButton
        >
        <ActionButton
          chord={kb.chordFor('stash')}
          disabled={(!changed.length && !staged.length) || repo.busy || repo.inConflict}
          title="Put all uncommitted changes aside for later"
          onclick={() => repo.stashSave(null, true)}>Stash</ActionButton
        >
      {/snippet}
      {#if changed.length}
        {@render fileList('changed', 'Changed files')}
      {:else}
        <p class="empty">
          {staged.length
            ? 'Nothing left to stage. Every change is in Staged.'
            : 'No changes. Edit a file and it shows up here.'}
        </p>
      {/if}
    </SectionCard>

    {@render arrow()}

    <SectionCard
      {repo}
      id="staged"
      title="Staged"
      description="going in the next commit"
      count={staged.length}
      tone="accent"
      hasAction={staged.length > 0}
    >
      {#snippet actions()}
        <ActionButton
          chord="Space"
          disabled={selectedIndex('staged') < 0 || repo.busy}
          title="Unstage the selected file"
          onclick={() => moveSelected('staged')}>Unstage</ActionButton
        >
        <ActionButton
          chord={!changed.length && staged.length ? stageAllChord : null}
          disabled={!staged.length || repo.busy}
          onclick={() => repo.unstageAll(staged.map((e) => e.path))}>Unstage all</ActionButton
        >
      {/snippet}
      {#if staged.length}
        {@render fileList('staged', 'Staged files')}
      {:else}
        <p class="empty">
          Nothing staged yet. Pick files in Changed and press Space, or Stage all.
        </p>
      {/if}
      <div class="commit-box">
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
      </div>
    </SectionCard>

    {@render arrow()}

    <SectionCard
      {repo}
      id="committed"
      title="Committed"
      description="not on {remote} yet"
      count={pushCount}
      hasAction={pushCount > 0}
    >
      {#snippet actions()}
        <ActionButton
          chord={kb.chordFor('push')}
          disabled={repo.busy}
          title={unpublished
            ? `Publish ${status?.branch} to ${remote} and push its commits`
            : `Push to ${status?.upstream}`}
          onclick={() => repo.push(repo.syncRemote)}>↑ Push {pushCount}</ActionButton
        >
      {/snippet}
      {#if repo.remotes.length === 0}
        <p class="empty">This repository has no remote yet.</p>
      {:else if repo.unpushed.length}
        {#if unpublished}
          <p class="note">
            This branch is only on {thisComputer()}. Pushing publishes it to {remote}.
          </p>
        {/if}
        <ScrollRows noun="commit">
          <ul
            class="rows"
            role="listbox"
            aria-label="Commits not on {remote} yet"
            data-commit-list
            onkeydown={onCommitsKeydown}
          >
            {#each repo.unpushed as c, i (c.oid)}
              <li class="row-item">
                <button
                  class="row commit-row"
                  role="option"
                  aria-selected={commitCursor === i}
                  data-nav-index={i}
                  tabindex={commitCursor === i ? 0 : -1}
                  title="{c.summary} — open in History"
                  onclick={() => openCommit(i)}
                >
                  <span class="summary">{c.summary}</span>
                  <span class="sha mono">{c.shortOid}</span>
                  <span class="when" title={fullTime(c.timestamp)}>{shortTime(c.timestamp)}</span>
                  <span class="stat wide">
                    {#if c.additions}<span class="add">+{c.additions}</span>{/if}
                    {#if c.deletions}<span class="del">−{c.deletions}</span>{/if}
                  </span>
                </button>
              </li>
            {/each}
          </ul>
        </ScrollRows>
        {#if pushCount > repo.unpushed.length}
          <p class="empty">and {plural(pushCount - repo.unpushed.length, 'more commit')}</p>
        {/if}
      {:else}
        <p class="empty">Every commit is on {remote}.</p>
      {/if}
    </SectionCard>

    {@render arrow()}

    <SectionCard
      {repo}
      id="remote"
      title="On {remote}"
      description={remoteStatus}
      tone="success"
      hasAction={behind > 0}
    >
      <dl class="facts">
        <div class="fact">
          <dt>Branch on {remote}</dt>
          <dd class="mono">{status?.upstream ?? 'Not published yet'}</dd>
        </div>
        {#if behind > 0}
          <div class="fact">
            <dt>To pull</dt>
            <dd>
              {plural(behind, 'commit')}
              <Kbd single chord={kb.chordFor('pull')} />
            </dd>
          </div>
        {/if}
      </dl>
    </SectionCard>
  </div>
</div>

{#snippet arrow()}
  <div class="arrow" aria-hidden="true">
    <svg width="14" height="20" viewBox="0 0 14 20">
      <path d="M7 1v16M2 12l5 5 5-5" stroke="currentColor" stroke-width="1.6" fill="none" />
    </svg>
  </div>
{/snippet}

{#snippet fileList(side: Side, label: string)}
  {@const list = entries(side)}
  {@const sel = selectedIndex(side)}
  <ScrollRows noun="file">
    <ul
      class="rows"
      role="listbox"
      aria-label={label}
      data-file-list={side}
      onkeydown={(e) => onListKeydown(e, side)}
    >
      {#each list as e, i (e.path)}
        {@const word = statusWord(e.status)}
        {@const parts = fileParts(e.path)}
        {@const partial = partialText(side, e)}
        <li class="row-item" oncontextmenu={(ev) => openFileMenu(ev, e.path)}>
          <button
            class="row"
            role="option"
            aria-selected={isSelected(side, e)}
            data-nav-index={i}
            tabindex={(sel < 0 ? i === 0 : sel === i) ? 0 : -1}
            title={e.origPath ? `${e.origPath} → ${e.path}` : e.path}
            onclick={() => choose(side, e)}
          >
            <span class="word {word.tone}">{word.label}</span>
            <span class="name">
              {parts.name}{#if parts.dir}<span class="dir">{parts.dir}</span>{/if}
            </span>
            {#if partial}
              <span class="pill" title="Partly staged: {partial}">
                <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true">
                  <circle
                    cx="5"
                    cy="5"
                    r="4"
                    stroke="currentColor"
                    stroke-width="1.3"
                    fill="none"
                  />
                  <path d="M5 1a4 4 0 0 1 0 8z" fill="currentColor" />
                </svg>
                <span class="pill-text">Partly staged · {partial}</span>
              </span>
            {/if}
            <span class="stat">
              {#if e.additions}<span class="add">+{e.additions}</span>{/if}
              {#if e.deletions}<span class="del">−{e.deletions}</span>{/if}
            </span>
          </button>
        </li>
        {#if !panels.details && previewKey === keyOf(side, e)}
          <li class="preview-item" role="presentation">
            <InlinePreview diff={previewDiff(side, e)} onOpenFull={() => openFull(side, e)} />
          </li>
        {/if}
      {/each}
    </ul>
  </ScrollRows>
{/snippet}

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
  /* The centre column scrolls; cards sit in a centred column up to 860px. */
  .changes {
    height: 100%;
    overflow-y: auto;
    padding: var(--spacing-6);
  }
  .column {
    display: flex;
    flex-direction: column;
    gap: var(--spacing-1);
    max-width: 860px;
    margin: 0 auto;
  }

  .arrow {
    display: flex;
    align-items: center;
    justify-content: center;
    height: var(--spacing-6);
    color: var(--color-line);
  }

  .rows {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .row-item {
    min-width: 0;
  }
  .row-item + .row-item .row,
  .preview-item + .row-item .row {
    border-top: 1px solid var(--color-divider);
  }
  .row {
    display: flex;
    align-items: center;
    gap: var(--spacing-3);
    width: 100%;
    min-height: var(--row-height);
    padding: 0 18px;
    text-align: left;
    font-size: var(--font-size-md);
    transition: background-color var(--duration-state) var(--ease-out);
  }
  .row:hover {
    background: var(--color-bg-row-hover);
  }
  /* Selected-row styling is centralised in base.css (role/aria-selected). */

  .word {
    width: 58px;
    flex-shrink: 0;
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
  }
  .word.warning {
    color: var(--color-warning);
  }
  .word.success {
    color: var(--color-success);
  }
  .word.danger {
    color: var(--color-danger);
  }
  .word.muted {
    color: var(--color-text-muted);
  }

  /* Narrow column: the pill and the directory give way before the name. */
  .name {
    flex: 1 1 auto;
    min-width: 6em;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .dir {
    margin-left: 0.5em;
    color: var(--color-text-faint);
  }

  .pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    flex: 0 1 auto;
    min-width: 0;
    padding: 1px var(--spacing-2);
    border: 1px solid var(--color-accent-border);
    border-radius: 9px;
    background: var(--color-accent-faint);
    color: var(--color-accent-text);
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
    white-space: nowrap;
  }

  .pill svg {
    flex-shrink: 0;
  }
  .pill-text {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .stat {
    display: inline-flex;
    gap: 4px;
    flex-shrink: 0;
    font-size: var(--font-size-sm);
  }
  .stat.wide {
    justify-content: flex-end;
    width: 72px;
  }
  .add {
    color: var(--color-success);
  }

  /* Committed rows (SPEC §3.6): message · short SHA · time · +/−. */
  .summary {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .sha {
    flex-shrink: 0;
    font-size: var(--font-size-sm);
    color: var(--color-text-muted);
  }
  .when {
    flex-shrink: 0;
    width: 48px;
    text-align: right;
    font-size: var(--font-size-sm);
    color: var(--color-text-muted);
    white-space: nowrap;
  }
  .del {
    color: var(--color-danger);
  }

  .empty,
  .note {
    margin: 0;
    padding: var(--spacing-3) 18px;
    font-size: var(--font-size-sm);
  }
  .empty {
    color: var(--color-text-faint);
  }
  .note {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    color: var(--color-text-secondary);
  }

  .facts {
    margin: 0;
  }
  .fact {
    display: flex;
    justify-content: space-between;
    gap: var(--spacing-3);
    padding: 9px 18px;
    font-size: var(--font-size-sm);
  }
  .fact + .fact {
    border-top: 1px solid var(--color-divider);
  }
  .fact dt {
    color: var(--color-text-muted);
  }
  .fact dd {
    display: inline-flex;
    align-items: center;
    gap: var(--spacing-2);
    margin: 0;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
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

  .mono {
    font-family: var(--font-family-mono);
  }

  /* The commit box moves into its full composer in SPEC §14 step 5. */
  .commit-box {
    display: flex;
    flex-direction: column;
    gap: var(--spacing-2);
    padding: var(--spacing-3) 18px;
    border-top: 1px solid var(--color-border);
    background: var(--color-bg-secondary);
    border-radius: 0 0 var(--radius-xl) var(--radius-xl);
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
