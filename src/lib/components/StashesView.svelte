<!--
  StashesView — the Stashes screen (SPEC §6): chips over a card of stashes,
  each row saying where it was made, what it holds and whether it restores
  cleanly (a dry run that never touches the working tree); the selected
  stash's details panel (⌘I) says the same in a sentence, lists its files,
  previews the change and offers the actions in plain words.
-->
<script lang="ts">
  import ObjectActionsMenu from '$lib/components/ui/ObjectActionsMenu.svelte';
  import { actionList, type ObjectAction } from '$lib/util/objectActions';
  import { undoAction, UNDO_MS } from '$lib/util/undoNotice';
  import { radioGroups } from '$lib/actions/radioGroups';
  import { panelSlide } from '$lib/util/motion';
  import type { RepoStore } from '$lib/stores/repo.svelte';
  import type { FileDiff, StashInfo } from '$lib/types';
  import { usePanels } from '$lib/stores/panels.svelte';
  import PanelResizer from '$lib/components/ui/PanelResizer.svelte';
  import { useKeybindings } from '$lib/stores/keybindings.svelte';
  import { useToast } from '$lib/stores/toast.svelte';
  import { stashFileDiff } from '$lib/commands/advanced';
  import ActionButton from '$lib/components/ui/ActionButton.svelte';
  import ConfirmDialog from '$lib/components/ui/ConfirmDialog.svelte';
  import { copyText } from '$lib/util/os';
  import InlinePreview from '$lib/components/changes/InlinePreview.svelte';
  import Kbd from '$lib/components/ui/Kbd.svelte';
  import { handleListKeydown, mayGrabFocus } from '$lib/util/listNav';
  import { fileParts, plural, statusWord } from '$lib/util/wording';
  import { fullTime, relTime, timeTip, relativeTime } from '$lib/util/time';
  import { onMount, tick, untrack } from 'svelte';

  let { repo }: { repo: RepoStore } = $props();

  const panels = usePanels();
  const kb = useKeybindings();
  const toast = useToast();

  onMount(() => {
    if (repo.stashInfo === null) void repo.loadStashInfo();
  });

  const OLD_DAYS = 30;
  const isOld = (s: StashInfo) => Date.now() / 1000 - s.timestamp > OLD_DAYS * 86_400;
  const current = $derived(repo.status?.branch ?? null);
  const stashes = $derived(repo.stashInfo ?? []);

  // ── Filters ────────────────────────────────────────────────────────────────
  type Chip = 'all' | 'branch' | 'old';
  let chip = $state<Chip>('all');
  const counts = $derived({
    all: stashes.length,
    branch: stashes.filter((s) => s.branch === current).length,
    old: stashes.filter(isOld).length,
  });
  const shown = $derived(
    chip === 'branch'
      ? stashes.filter((s) => s.branch === current)
      : chip === 'old'
        ? stashes.filter(isOld)
        : stashes,
  );

  const changedCount = $derived.by(() => {
    const st = repo.status;
    if (!st) return 0;
    return new Set([...st.staged, ...st.unstaged].map((e) => e.path)).size;
  });

  // ── Selection ──────────────────────────────────────────────────────────────
  let selectedOid = $state<string | null>(null);
  const selected = $derived(shown.find((s) => s.oid === selectedOid) ?? null);
  const selectedIndex = $derived(shown.findIndex((s) => s.oid === selectedOid));
  $effect(() => {
    const list = shown;
    if (!list.length || list.some((s) => s.oid === selectedOid)) return;
    untrack(() => (selectedOid = list[0].oid));
  });

  let listEl = $state<HTMLElement>();
  function selectAt(i: number) {
    const s = shown[i];
    if (!s) return;
    selectedOid = s.oid;
    listEl?.querySelector<HTMLElement>(`[data-nav-index="${i}"]`)?.focus();
  }
  let grabbed = false;
  $effect(() => {
    if (grabbed || !shown.length) return;
    grabbed = true;
    if (mayGrabFocus()) void tick().then(() => selectAt(Math.max(0, selectedIndex)));
  });

  function onListKeydown(e: KeyboardEvent) {
    const s = selected;
    if (s && e.key === 'Enter' && (e.metaKey || e.ctrlKey)) {
      e.preventDefault();
      void restore(s, true);
      return;
    }
    if (s && e.key === 'Backspace' && (e.metaKey || e.ctrlKey)) {
      e.preventDefault();
      confirmDrop = s;
      return;
    }
    if (s && kb.is(e, 'rename-item')) {
      e.preventDefault();
      void startRename(s);
      return;
    }
    handleListKeydown(e, {
      count: shown.length,
      index: selectedIndex,
      select: selectAt,
      activate: (i) => {
        const t = shown[i];
        if (canSwitch(t)) void switchAndRestore(t);
        else if (branchGone(t)) void recreate(t);
        else void restore(t, false);
      },
    });
  }

  /** Its branch isn't the one checked out, and still exists — here, or on a
   *  remote to make it again from. */
  const canSwitch = (s: StashInfo) =>
    !!s.branch && s.branch !== current && (s.branchCommitsSince !== null || !!s.remoteBranch);
  /** Made on another branch that has since been deleted, here and on the
   *  remote: it can be made again where the stash was made. */
  const branchGone = (s: StashInfo) => !!s.branch && s.branch !== current && !canSwitch(s);

  // ── Words ──────────────────────────────────────────────────────────────────
  type Tag = { label: string; tone: 'success' | 'danger' | 'muted' | 'warning' };
  function tags(s: StashInfo): Tag[] {
    const out: Tag[] = [];
    if (s.conflicts.length)
      out.push({ label: `May conflict in ${plural(s.conflicts.length, 'file')}`, tone: 'danger' });
    else out.push({ label: 'Restores cleanly', tone: 'success' });
    if (s.newFiles)
      out.push({
        label: s.newFiles === 1 ? 'Includes a new file' : `Includes ${s.newFiles} new files`,
        tone: 'muted',
      });
    if (isOld(s)) out.push({ label: `Older than ${OLD_DAYS} days`, tone: 'warning' });
    return out;
  }

  const totals = (s: StashInfo) =>
    s.files.reduce((t, f) => ({ add: t.add + f.additions, del: t.del + f.deletions }), {
      add: 0,
      del: 0,
    });

  /** One sentence: will it restore cleanly here? */
  function fit(s: StashInfo): { text: string; ok: boolean } {
    const elsewhere = !!s.branch && s.branch !== current;
    if (!s.conflicts.length)
      return {
        ok: true,
        text: elsewhere
          ? `✓ Restores cleanly onto your current branch, though it was made on ${s.branch}.`
          : '✓ Restores cleanly onto your current branch.',
      };
    const where = s.conflicts.map((p) => fileParts(p).name).join(', ');
    return {
      ok: false,
      text: elsewhere
        ? `⚠ Made on another branch. Restoring it here would conflict in ${where}. Switch to ${s.branch} first, or make a new branch from it.`
        : `⚠ ${s.branch ?? 'The branch'} has moved on since. Restoring it would conflict in ${where}.`,
    };
  }

  function contains(s: StashInfo): string {
    const kinds =
      s.hasStaged && s.hasUnstaged
        ? 'Staged + unstaged edits'
        : s.hasStaged
          ? 'Staged edits'
          : 'Unstaged edits';
    return s.newFiles ? `${kinds}, ${plural(s.newFiles, 'new file')}` : kinds;
  }

  function since(s: StashInfo): string {
    if (s.branchCommitsSince === null) {
      if (s.remoteBranch) return `Only on ${s.remoteBranch} now`;
      return s.branch ? `${s.branch} no longer exists` : '—';
    }
    return s.branchCommitsSince
      ? `Branch has ${plural(s.branchCommitsSince, 'new commit')}`
      : 'No new commits on the branch';
  }

  // ── Preview of the first (or chosen) file ──────────────────────────────────
  let previewPath = $state<string | null>(null);
  let preview = $state<FileDiff | null>(null);
  /** Which stash file to preview, as plain values: a refresh hands back new
   *  stash objects with the same contents, which mustn't refetch the diff. */
  const previewTarget = $derived.by(() => {
    const s = selected;
    if (!s) return null;
    const path =
      previewPath && s.files.some((f) => f.path === previewPath) ? previewPath : s.files[0]?.path;
    return { oid: s.oid, path: path ?? null };
  });
  const previewOid = $derived(previewTarget?.oid ?? null);
  const previewFile = $derived(previewTarget?.path ?? null);
  $effect(() => {
    const oid = previewOid;
    const path = previewFile;
    if (!oid) return;
    preview = null;
    if (!path) return;
    let stale = false;
    void stashFileDiff(repo.path, oid, path)
      .then((d) => {
        if (!stale) preview = d;
      })
      .catch(() => {});
    return () => {
      stale = true;
    };
  });

  // ── Actions ────────────────────────────────────────────────────────────────
  async function restore(s: StashInfo, andDelete: boolean) {
    try {
      if (andDelete) await repo.stashPop(s.oid);
      else await repo.stashApply(s.oid);
      toast.addToast(
        andDelete ? 'Restored and deleted the stash.' : 'Restored; the stash is kept.',
        'success',
        2500,
      );
    } catch {
      // Conflicts and refusals show from the store (repo.error).
    }
  }

  async function switchAndRestore(s: StashInfo) {
    if (!s.branch) return;
    try {
      await repo.stashSwitchAndRestore(s.oid, s.branch);
      toast.addToast(
        changedCount
          ? `Your changes were stashed, then switched to ${s.branch} and restored.`
          : `Switched to ${s.branch} and restored.`,
        'success',
        3500,
      );
    } catch {
      // Shown by the store.
    }
  }

  /** Make the stash's deleted branch again, where the stash was made, and
   *  restore the stash there. */
  async function recreate(s: StashInfo) {
    if (!s.branch) return;
    try {
      await repo.stashToBranch(s.oid, s.branch);
      toast.addToast(`Made ${s.branch} again and restored the stash there.`, 'success', 3500);
    } catch {
      // Shown by the store.
    }
  }

  let branching = $state(false);
  let branchName = $state('');
  let branchEl = $state<HTMLInputElement>();
  // ⌘⌥N (from the keymap): make a branch from the selected stash.
  $effect(() =>
    repo.requests.on('stash-branch', () => {
      if (selected) void startBranch(selected);
    }),
  );

  async function startBranch(s: StashInfo) {
    branchName = s.branch ? `${s.branch}-stash` : 'from-stash';
    branching = true;
    await tick();
    branchEl?.select();
  }
  async function finishBranch(s: StashInfo) {
    const name = branchName.trim();
    branching = false;
    if (!name) return;
    try {
      await repo.stashToBranch(s.oid, name);
      toast.addToast(`Made ${name} from the stash and restored it there.`, 'success', 3000);
    } catch {
      // Shown by the store.
    }
  }

  let renaming = $state(false);
  let renameValue = $state('');
  let renameEl = $state<HTMLInputElement>();
  async function startRename(s: StashInfo) {
    renameValue = s.summary;
    renaming = true;
    await tick();
    renameEl?.select();
  }
  async function finishRename(s: StashInfo) {
    const to = renameValue.trim();
    renaming = false;
    if (!to || to === s.summary) return;
    try {
      await repo.stashRename(s.oid, to);
    } catch {
      // Shown by the store.
    }
  }

  let confirmDrop = $state<StashInfo | null>(null);

  // The right-click menu: the details panel's actions for that stash.
  let menu = $state<{ x: number; y: number; stash: StashInfo } | null>(null);

  /** What can be done with a stash: its context menu, and the palette's
   *  items for the selected one. */
  function stashActions(s: StashInfo): ObjectAction[] {
    const elsewhere = canSwitch(s) || branchGone(s);
    return actionList([
      canSwitch(s) && {
        id: 'switch-restore',
        label: `Switch to ${s.branch} and restore`,
        disabled: repo.busy,
        shortcut: 'Enter',
        run: () => switchAndRestore(s),
      },
      !canSwitch(s) &&
        branchGone(s) && {
          id: 'recreate-restore',
          label: `Make ${s.branch} again and restore`,
          disabled: repo.busy,
          shortcut: 'Enter',
          run: () => recreate(s),
        },
      {
        id: 'restore-keep',
        label: 'Restore, keep stash',
        disabled: repo.busy,
        shortcut: elsewhere ? null : 'Enter',
        run: () => restore(s, false),
      },
      {
        id: 'restore-delete',
        label: 'Restore and delete stash',
        disabled: repo.busy,
        shortcut: 'Mod+Enter',
        run: () => restore(s, true),
      },
      {
        id: 'new-branch',
        label: 'Make a new branch from it…',
        disabled: repo.busy,
        shortcut: kb.chordFor('stash-to-branch'),
        sep: true,
        run: () => inPanel(s, startBranch),
      },
      { id: 'rename', label: 'Rename…', shortcut: 'F2', run: () => inPanel(s, startRename) },
      {
        id: 'copy-message',
        label: 'Copy message',
        run: () => copyText(s.summary, 'Stash message copied'),
      },
      {
        id: 'delete',
        label: 'Delete stash…',
        danger: true,
        disabled: repo.busy,
        shortcut: 'Mod+Backspace',
        sep: true,
        run: () => (confirmDrop = s),
      },
    ]);
  }

  // The selected stash's actions, for the palette.
  $effect(() => {
    const s = selected;
    const sel = s ? { kind: 'Stash', name: s.summary, actions: stashActions(s) } : null;
    repo.selectedActions = sel;
    return () => {
      if (repo.selectedActions === sel) repo.selectedActions = null;
    };
  });
  /** Select `s` with its panel open, for the actions that edit in it. */
  async function inPanel(s: StashInfo, start: (_s: StashInfo) => Promise<void>) {
    menu = null;
    selectedOid = s.oid;
    if (!panels.details) panels.setDetails(true);
    await tick();
    await start(s);
  }
  async function drop(s: StashInfo) {
    confirmDrop = null;
    try {
      await repo.stashDrop(s.oid);
      toast.addToast(
        'Deleted the stash.',
        'success',
        UNDO_MS,
        undoAction(toast, () => repo.stashRestore(s), 'The stash is back.'),
      );
    } catch {
      // Shown by the store.
    }
  }
</script>

<div class="stashes">
  <div class="main-col" data-focus-region="sidebar">
    <div class="column">
      <div class="toolbar">
        <div class="chips" role="radiogroup" aria-label="Show" data-scope-chips use:radioGroups>
          {#each [{ id: 'all', label: 'All' }, { id: 'branch', label: 'This branch' }, { id: 'old', label: `Older than ${OLD_DAYS} days` }] as c (c.id)}
            <button
              class="chip"
              class:on={chip === c.id}
              role="radio"
              aria-checked={chip === c.id}
              onclick={() => (chip = c.id as Chip)}>{c.label} · {counts[c.id as Chip]}</button
            >
          {/each}
        </div>
        <span class="grow"></span>
        <ActionButton
          size="md"
          chord={kb.chordFor('stash')}
          disabled={!changedCount || repo.busy || repo.inConflict}
          title="Put all uncommitted changes aside for later"
          onclick={() => repo.stashSave(null, true)}
          >Stash my {plural(changedCount, 'changed file')}</ActionButton
        >
      </div>

      {#if repo.stashInfo === null}
        <p class="empty">Loading stashes…</p>
      {:else if !shown.length}
        <p class="empty">
          {stashes.length
            ? 'No stashes match.'
            : 'No stashes. Stash your changes to put them aside for later.'}
        </p>
      {:else}
        <section class="card">
          <ul
            class="rows"
            role="listbox"
            aria-label="Stashes"
            bind:this={listEl}
            onkeydown={onListKeydown}
          >
            {#each shown as s, i (s.oid)}
              {@const t = totals(s)}
              <li>
                <button
                  class="row"
                  role="option"
                  aria-selected={selectedOid === s.oid}
                  data-nav-index={i}
                  tabindex={selectedOid === s.oid || (selectedIndex < 0 && i === 0) ? 0 : -1}
                  onclick={() => (selectedOid = s.oid)}
                  ondblclick={() => restore(s, false)}
                  oncontextmenu={(e) => {
                    e.preventDefault();
                    selectedOid = s.oid;
                    menu = { x: e.clientX, y: e.clientY, stash: s };
                  }}
                >
                  <span class="line1">
                    <span class="index" title="stash@{'{'}{s.index}{'}'}">{s.index}</span>
                    <span class="msg">{s.summary}</span>
                    <span class="when" title={timeTip(s.timestamp)}>{relTime(s.timestamp)}</span>
                  </span>
                  <span class="line2">
                    {#if s.branch}<span class="branch mono">{s.branch}</span>{/if}
                    <span class="meta">{plural(s.files.length, 'file')}</span>
                    <span class="meta">
                      {#if t.add}<span class="add">+{t.add}</span>{/if}
                      {#if t.del}<span class="del">−{t.del}</span>{/if}
                    </span>
                    {#each tags(s) as tag (tag.label)}
                      <span class="tag {tag.tone}">{tag.label}</span>
                    {/each}
                  </span>
                </button>
              </li>
            {/each}
          </ul>
        </section>
        <div class="hints">
          <span><Kbd single chord="ArrowUp" /> <Kbd single chord="ArrowDown" /> Pick a stash</span>
          <span><Kbd single chord="Enter" /> Restore</span>
          <span><Kbd single chord="Mod+Enter" /> Restore and delete</span>
          <span><Kbd single chord="Mod+Backspace" /> Delete</span>
        </div>
      {/if}
    </div>
  </div>

  {#if panels.details && selected}
    {@const s = selected}
    {@const f = fit(s)}
    <aside
      class="detail"
      transition:panelSlide
      class:no-anim={panels.dragging}
      style:width="{panels.widths.stashes}px"
      aria-label="Stash details"
      data-focus-region="detail"
    >
      <PanelResizer panel="stashes" edge="left" label="Resize stash details" />
      <div class="detail-scroll">
        <div class="detail-head">
          {#if renaming}
            <input
              bind:this={renameEl}
              bind:value={renameValue}
              class="text-input"
              aria-label="Stash message"
              onkeydown={(e) => {
                if (e.key === 'Enter') void finishRename(s);
                if (e.key === 'Escape') {
                  e.stopPropagation();
                  renaming = false;
                }
              }}
              onblur={() => void finishRename(s)}
            />
          {:else}
            <div class="detail-title">{s.summary}</div>
          {/if}
          <p class="fit" class:ok={f.ok}>{f.text}</p>
        </div>

        <dl class="facts">
          <div class="kv">
            <dt>Made</dt>
            <dd>{fullTime(s.timestamp)} · {relativeTime(s.timestamp)}</dd>
          </div>
          <div class="kv">
            <dt>On branch</dt>
            <dd class="mono">{s.branch ?? '—'}</dd>
          </div>
          <div class="kv">
            <dt>Based on commit</dt>
            <dd title={s.baseOid}>
              {s.baseSummary} · <span class="mono">{s.baseOid.slice(0, 7)}</span>
            </dd>
          </div>
          <div class="kv">
            <dt>Since then</dt>
            <dd>{since(s)}</dd>
          </div>
          <div class="kv">
            <dt>Contains</dt>
            <dd>{contains(s)}</dd>
          </div>
        </dl>

        <div class="label">Files</div>
        <div class="files">
          {#each s.files as file (file.path)}
            {@const word = statusWord(file.status)}
            <button
              class="file"
              class:chosen={(previewPath ?? s.files[0]?.path) === file.path}
              onclick={() => (previewPath = file.path)}
            >
              <span class="word {word.tone}">{word.label}</span>
              <span class="file-name" title={file.path}>{fileParts(file.path).name}</span>
              {#if file.conflicts}<span class="conflicts">conflicts</span>{/if}
              <span class="meta">
                {#if file.additions}<span class="add">+{file.additions}</span>{/if}
                {#if file.deletions}<span class="del">−{file.deletions}</span>{/if}
              </span>
            </button>
          {/each}
        </div>
        {#if s.files.length}
          <div class="preview">
            <InlinePreview diff={preview} />
          </div>
        {/if}

        <div class="actions">
          {#if branching}
            <input
              bind:this={branchEl}
              bind:value={branchName}
              class="text-input mono"
              aria-label="New branch name"
              onkeydown={(e) => {
                if (e.key === 'Enter') void finishBranch(s);
                if (e.key === 'Escape') {
                  e.stopPropagation();
                  branching = false;
                }
              }}
            />
          {/if}
          {#if canSwitch(s)}
            <!-- Made on another branch: putting it back there comes first. -->
            {@render action(
              `Switch to ${s.branch} and restore`,
              changedCount
                ? `Your ${plural(changedCount, 'changed file')} are stashed first`
                : 'Puts the changes back on the branch they were made on',
              'Enter',
              true,
              () => switchAndRestore(s),
            )}
          {:else if branchGone(s)}
            {@render action(
              `Make ${s.branch} again and restore`,
              `${s.branch} has been deleted; this makes it again where the stash was made`,
              'Enter',
              true,
              () => recreate(s),
            )}
          {/if}
          <!-- Restoring here too, unless it would conflict when there's a clean way. -->
          {#if !(s.conflicts.length && (canSwitch(s) || branchGone(s)))}
            {@render action(
              canSwitch(s) || branchGone(s)
                ? 'Restore here and delete stash'
                : 'Restore and delete stash',
              s.conflicts.length
                ? 'Conflicts are left for you to resolve; the stash is kept until then'
                : 'Put the changes back in your folder, then remove the stash',
              'Mod+Enter',
              !s.conflicts.length && !canSwitch(s) && !branchGone(s),
              () => restore(s, true),
            )}
            {@render action(
              canSwitch(s) || branchGone(s) ? 'Restore here, keep stash' : 'Restore, keep stash',
              'Put the changes back and keep the stash for later',
              canSwitch(s) || branchGone(s) ? null : 'Enter',
              false,
              () => restore(s, false),
            )}
          {/if}
          {@render action(
            'Make a new branch from it…',
            'Starts where the stash was made, so no conflicts',
            kb.chordFor('stash-to-branch'),
            false,
            () => startBranch(s),
          )}
          {@render action('Rename…', '', kb.chordFor('rename-item') ?? '', false, () =>
            startRename(s),
          )}
          {@render action(
            'Delete stash…',
            "You'll be asked to confirm",
            'Mod+Backspace',
            false,
            () => (confirmDrop = s),
          )}
        </div>
      </div>
    </aside>
  {/if}
</div>

{#if menu}
  <ObjectActionsMenu
    x={menu.x}
    y={menu.y}
    actions={stashActions(menu.stash)}
    onclose={() => (menu = null)}
  />
{/if}

{#if confirmDrop}
  {@const s = confirmDrop}
  <ConfirmDialog
    title="Delete this stash?"
    message="“{s.summary}” — {plural(
      s.files.length,
      'file',
    )}. The notice after has Undo, for a few seconds."
    confirmText="Delete"
    danger
    onconfirm={() => drop(s)}
    oncancel={() => (confirmDrop = null)}
  />
{/if}

{#snippet action(
  label: string,
  hint: string,
  chord: string | null,
  primary: boolean,
  run: () => unknown,
)}
  <button class="act" class:primary disabled={repo.busy} onclick={() => run()}>
    <span class="act-text">
      <span>{label}</span>
      {#if hint}<span class="act-hint">{hint}</span>{/if}
    </span>
    {#if chord}<Kbd single {chord} />{/if}
  </button>
{/snippet}

<style>
  .stashes {
    display: flex;
    flex: 1;
    min-width: 0;
    height: 100%;
    min-height: 0;
  }
  .main-col {
    flex: 1;
    min-width: 0;
    overflow: auto;
    padding: 20px var(--spacing-6);
  }
  .column {
    display: flex;
    flex-direction: column;
    gap: 14px;
    max-width: 860px;
    margin: 0 auto;
  }
  .toolbar {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    flex-wrap: wrap;
  }
  .chips {
    display: flex;
    gap: var(--spacing-2);
    flex-wrap: wrap;
  }
  .chip {
    height: var(--control-height-sm);
    padding: 0 var(--spacing-3);
    border: 1px solid var(--color-border-strong);
    border-radius: 999px;
    background: var(--color-bg-control);
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
  }
  .chip:hover {
    background: var(--color-bg-hover);
  }
  .chip.on {
    background: var(--color-accent-subtle);
    border-color: var(--color-accent-border);
    color: var(--color-text-primary);
  }
  .grow {
    flex: 1;
  }
  .card {
    border: 1px solid var(--color-border-card);
    border-radius: var(--radius-xl);
    background: var(--color-bg-card);
    overflow: hidden;
  }
  .rows {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  li + li .row {
    border-top: 1px solid var(--color-divider);
  }
  /* A row at the card's rounded corner rounds with it, so the selection tint
     and its accent bar (an inset shadow, which follows the radius) curve
     with the corner instead of being cropped by it. */
  .card > .rows > li:first-child {
    border-top-left-radius: calc(var(--radius-xl) - 1px);
    border-top-right-radius: calc(var(--radius-xl) - 1px);
  }
  .card > .rows > li:last-child {
    border-bottom-left-radius: calc(var(--radius-xl) - 1px);
    border-bottom-right-radius: calc(var(--radius-xl) - 1px);
  }
  .row {
    display: flex;
    flex-direction: column;
    gap: 6px;
    width: 100%;
    padding: 11px 14px;
    text-align: left;
    transition: background-color var(--duration-state) var(--ease-out);
  }
  .row:hover {
    background: var(--color-bg-row-hover);
  }
  /* Selected-row styling is centralised in base.css (role/aria-selected). */
  .line1 {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .index {
    display: inline-grid;
    place-items: center;
    flex-shrink: 0;
    min-width: 20px;
    height: 20px;
    padding: 0 5px;
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-sm);
    background: var(--color-bg-control);
    color: var(--color-text-muted);
    font-family: var(--font-family-mono);
    font-size: var(--font-size-xs);
  }
  .msg {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: var(--font-weight-semibold);
  }
  .when {
    flex-shrink: 0;
    font-size: var(--font-size-sm);
    color: var(--color-text-muted);
  }
  .line2 {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    flex-wrap: wrap;
    padding-left: 28px;
  }
  .branch {
    padding: 1px 7px;
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-sm);
    background: var(--color-bg-control);
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
  }
  .meta {
    display: inline-flex;
    gap: 4px;
    font-size: var(--font-size-sm);
    color: var(--color-text-tertiary);
  }
  .add {
    color: var(--color-success);
  }
  .del {
    color: var(--color-danger);
  }
  .tag {
    padding: 1px 7px;
    border-radius: 9px;
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
  }
  .tag.success {
    background: var(--color-success-subtle);
    color: var(--color-success-text);
  }
  .tag.danger {
    background: var(--color-danger-subtle);
    color: var(--color-danger-text);
  }
  .tag.warning {
    background: var(--color-warning-subtle);
    color: var(--color-warning-text);
  }
  .tag.muted {
    background: var(--color-bg-active);
    color: var(--color-text-secondary);
  }
  .hints {
    display: flex;
    flex-wrap: wrap;
    gap: 18px;
    font-size: var(--font-size-sm);
    color: var(--color-text-muted);
  }
  .hints span {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }
  .empty {
    margin: 0;
    padding: var(--spacing-4) 0;
    color: var(--color-text-faint);
  }

  /* ── Details ── */
  .detail {
    position: relative;
    display: flex;
    flex-direction: column;
    flex-shrink: 0;
    /* Width from the panels store (drag its left edge); the list keeps room. */
    max-width: calc(100% - 320px);
    background: var(--color-bg-secondary);
    border-left: 1px solid var(--color-border);
    transition: width var(--transition-panel);
  }
  .detail.no-anim {
    transition: none;
  }
  .detail-scroll {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    overflow: auto;
  }
  .detail-head {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 18px 20px 12px;
    border-bottom: 1px solid var(--color-border);
  }
  .detail-title {
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-semibold);
  }
  .fit {
    margin: 0;
    font-size: var(--font-size-sm);
    color: var(--color-danger-text);
  }
  .fit.ok {
    color: var(--color-success-text);
  }
  .facts {
    margin: 0;
    padding: 4px 20px 0;
  }
  .kv {
    display: flex;
    justify-content: space-between;
    gap: var(--spacing-3);
    padding: 8px 0;
    border-bottom: 1px solid var(--color-divider);
    font-size: var(--font-size-sm);
  }
  .kv:last-child {
    border-bottom: 0;
  }
  .kv dt {
    flex-shrink: 0;
    color: var(--color-text-muted);
  }
  .kv dd {
    margin: 0;
    min-width: 0;
    text-align: right;
    overflow-wrap: anywhere;
  }
  .label {
    padding: 12px 20px 4px;
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--color-text-faint);
  }
  .files {
    padding: 0 var(--spacing-3);
  }
  .file {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    width: 100%;
    padding: 5px var(--spacing-2);
    border-radius: var(--radius-md);
    text-align: left;
    font-size: var(--font-size-sm);
  }
  .file:hover {
    background: var(--color-bg-row-hover);
  }
  .file.chosen {
    background: var(--color-accent-subtle);
  }
  .word {
    width: 52px;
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
  .file-name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .conflicts {
    font-size: var(--font-size-xs);
    color: var(--color-danger-text);
  }
  .preview {
    margin: 10px 20px 0;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-lg);
    overflow: hidden;
  }
  /* The preview's own "Open full diff" isn't wired here. */
  .preview :global(.foot) {
    display: none;
  }
  .actions {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin-top: auto;
    padding: 14px 20px 18px;
    border-top: 1px solid var(--color-border);
  }
  .text-input {
    height: var(--control-height);
    padding: 0 var(--spacing-2);
    border: 1px solid var(--color-accent-border);
    border-radius: var(--radius-md);
    background: var(--color-bg-input);
    color: var(--color-text-primary);
  }
  .act {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--spacing-2);
    width: 100%;
    min-height: 38px;
    padding: 4px 10px;
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-md);
    background: var(--color-bg-control);
    color: var(--color-text-primary);
    text-align: left;
    font-size: var(--font-size-md);
    font-weight: var(--font-weight-medium);
    transition:
      background-color var(--duration-state) var(--ease-out),
      transform var(--duration-state) var(--ease-out);
  }
  .act:hover:not(:disabled) {
    background: var(--color-bg-hover);
  }
  .act:active:not(:disabled) {
    transform: scale(0.97);
  }
  .act:disabled {
    opacity: 0.5;
  }
  .act.primary {
    border-color: var(--color-accent);
    background: var(--color-accent);
    color: var(--color-text-on-accent);
  }
  .act.primary:hover:not(:disabled) {
    background: var(--color-accent-hover);
  }
  .act.primary :global(kbd) {
    background: var(--color-accent-press);
    border-color: var(--color-accent-press);
    color: var(--color-text-on-accent);
  }
  .act-text {
    display: flex;
    flex-direction: column;
    line-height: 1.25;
  }
  .act-hint {
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-normal);
    opacity: 0.75;
  }
  .mono {
    font-family: var(--font-family-mono);
  }
</style>
