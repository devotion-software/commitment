<!--
  TitleBar — the app's top row (SPEC §2): the traffic-light area (as wide as the
  views sidebar), the repository name (→ Repositories page) / current branch
  (→ branch picker), the command bar (→ command palette), and on the right the
  Show / Hide details icon button. Fetch, pull and push live in the Changes view
  (SPEC §3.6–3.7), and on ⌘↑ / ⌘↓, the palette and the Repository menu. Every control shows its
  keycap from the user's current bindings.
-->
<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import type { RepoStore } from '$lib/stores/repo.svelte';
  import { usePanels } from '$lib/stores/panels.svelte';
  import { useKeybindings } from '$lib/stores/keybindings.svelte';
  import { displayChord } from '$lib/keybindings/keymap';
  import Kbd from '$lib/components/ui/Kbd.svelte';
  import BranchPicker from './BranchPicker.svelte';
  import BranchMenu from './BranchMenu.svelte';
  import SidebarRightIcon from '$lib/components/icons/SidebarRightIcon.svelte';
  import LoadingBar from './LoadingBar.svelte';

  interface Props {
    /** The open repository, or null on the Repositories page. */
    repo: RepoStore | null;
    /** The repository's display name. */
    repoName?: string;
    /** Open the Repositories page. */
    onRepositories: () => void;
    /** Open the command palette. */
    onPalette: () => void;
  }

  let { repo, repoName = '', onRepositories, onPalette }: Props = $props();

  const panels = usePanels();
  const kb = useKeybindings();

  /** " (⇧⌘E)" style suffix for a tooltip. */
  const keyHint = (id: string) => {
    const k = displayChord(kb.chordFor(id));
    return k ? ` (${k})` : '';
  };

  /** Every view has a details panel (⌘I), except while resolving conflicts,
   *  on Pull requests for a repository with no forge remote, and on Changes
   *  with no files to diff. */
  const hasDetails = $derived(
    !!repo &&
      !repo.inConflict &&
      ((repo.view !== 'prs' && repo.view !== 'checks') || repo.hasForge) &&
      !(repo.view === 'changes' && repo.nothingToDiff && !repo.history.changesCommit),
  );

  let branchBtn = $state<HTMLButtonElement>();
  /** The branch's right-click menu, where it was opened. */
  let branchMenu = $state<{ x: number; y: number } | null>(null);
  function openBranchMenu(e: MouseEvent) {
    e.preventDefault();
    if (!repo) return;
    repo.branchPickerOpen = false;
    // From the keyboard (the context-menu key) there's no pointer: open
    // under the button.
    if (e.clientX === 0 && e.clientY === 0 && branchBtn) {
      const r = branchBtn.getBoundingClientRect();
      branchMenu = { x: r.left, y: r.bottom + 4 };
    } else branchMenu = { x: e.clientX, y: e.clientY };
  }
  let branchText = $state<HTMLSpanElement>();

  /** The branch name has had to be cut short: make room by dropping the
   *  crumbs' keycaps (their tooltips still give the shortcuts). Measured,
   *  since CSS can't tell when text is truncated. Re-checked from roomy
   *  (keycaps shown) whenever the bar's width or branch changes. */
  let tight = $state(false);
  let barEl = $state<HTMLDivElement>();
  $effect(() => {
    const bar = barEl;
    const text = branchText;
    // Re-check when the branch or the details button (its space) changes.
    void branchLabel;
    void hasDetails;
    if (!bar || !text || typeof ResizeObserver === 'undefined') {
      tight = false;
      return;
    }
    const truncated = () => text.scrollWidth > text.clientWidth + 1;
    // Try the roomy layout, then measure once it has rendered. (Not
    // requestAnimationFrame: it doesn't run while the window is hidden.)
    const check = () => {
      tight = false;
      void tick().then(() => {
        tight = truncated();
      });
    };
    let lastWidth = -1;
    const ro = new ResizeObserver(([entry]) => {
      const w = Math.round(entry.contentRect.width);
      if (w === lastWidth) return;
      lastWidth = w;
      check();
    });
    ro.observe(bar);
    // The name re-flowing on its own (fonts loading, the status arriving)
    // can only make it truncate; going roomy again waits for a wider bar.
    const textRo = new ResizeObserver(() => {
      if (!tight && truncated()) tight = true;
    });
    textRo.observe(text);
    return () => {
      ro.disconnect();
      textRo.disconnect();
    };
  });

  /** In full screen macOS hides the window buttons, so their space goes too.
   *  Re-checked on every resize (entering/leaving full screen resizes). */
  let fullscreen = $state(false);
  onMount(() => {
    let unlisten: (() => void) | undefined;
    let gone = false;
    try {
      const win = getCurrentWindow();
      const check = () =>
        win
          .isFullscreen()
          .then((f) => (fullscreen = f))
          .catch(() => {});
      void check();
      void win
        .onResized(check)
        .then((u) => (gone ? u() : (unlisten = u)))
        .catch(() => {});
    } catch {
      // Not running in Tauri (tests): keep the space.
    }
    return () => {
      gone = true;
      unlisten?.();
    };
  });

  const branchLabel = $derived(
    repo?.status?.branch ??
      (repo?.status?.detached
        ? repo.detachedAt
          ? `At ${repo.detachedAt} (no branch)`
          : 'Not on a branch'
        : 'No branch'),
  );
</script>

<div class="titlebar" class:tight bind:this={barEl} data-tauri-drag-region>
  <!-- Room for the macOS window buttons; the crumbs start right after.
       (None in full screen, where the buttons are hidden.) -->
  {#if !fullscreen}
    <div class="lights" data-tauri-drag-region></div>
  {/if}

  <div class="crumbs" data-tauri-drag-region>
    {#if repo}
      <button
        class="btn ghost repo"
        title={`${repo.path} — all repos${keyHint('show-repositories')}`}
        onclick={onRepositories}
      >
        <span class="crumb-text">{repoName}</span>
        <Kbd single chord={kb.chordFor('show-repositories')} />
      </button>
      <span class="sep" aria-hidden="true" data-tauri-drag-region>/</span>
      <button
        bind:this={branchBtn}
        class="btn ghost branch"
        title={`${branchLabel} — switch branch${keyHint('switch-branch')}; right-click for more`}
        aria-haspopup="listbox"
        aria-expanded={repo.branchPickerOpen}
        disabled={repo.busy && !repo.branchPickerOpen}
        onclick={() => (repo.branchPickerOpen = !repo.branchPickerOpen)}
        oncontextmenu={openBranchMenu}
      >
        <span class="branch-text" bind:this={branchText}>{branchLabel}</span>
        <Kbd single chord={kb.chordFor('switch-branch')} />
      </button>
    {:else}
      <span class="title" data-tauri-drag-region>Commitment</span>
    {/if}
  </div>

  <div class="center" data-tauri-drag-region>
    <button class="btn command-bar" onclick={onPalette} aria-label="Command palette">
      <span class="placeholder">Do something...</span>
      <Kbd single chord={kb.chordFor('command-palette')} />
    </button>
  </div>

  <div class="actions" data-tauri-drag-region>
    {#if hasDetails}
      <button
        class="btn icon"
        aria-pressed={panels.details}
        aria-label={panels.details ? 'Hide details' : 'Show details'}
        title={`${panels.details ? 'Hide' : 'Show'} the details panel${keyHint('toggle-details')}`}
        onclick={() => panels.toggleDetails()}
      >
        <SidebarRightIcon active={panels.details} />
      </button>
    {/if}
  </div>
  <LoadingBar />
</div>

{#if repo}
  <BranchPicker
    {repo}
    anchor={branchBtn}
    open={repo.branchPickerOpen}
    onclose={() => (repo.branchPickerOpen = false)}
  />
  {#if branchMenu}
    <BranchMenu {repo} x={branchMenu.x} y={branchMenu.y} onclose={() => (branchMenu = null)} />
  {/if}
{/if}

<style>
  .titlebar {
    position: relative;
    container-type: inline-size;
    display: flex;
    align-items: center;
    gap: var(--spacing-3);
    flex-shrink: 0;
    height: var(--titlebar-height);
    padding: 0 12px;
    background: var(--color-bg-chrome);
    border-bottom: 1px solid var(--color-border);
    -webkit-user-select: none;
    user-select: none;
  }

  /* The window buttons (trafficLightPosition in tauri.conf.json: x=20, about
     54px wide) sit in this spacer, so the title starts at 88px: clear of them,
     less the bar's own padding and gap. Fixed px, like the native buttons, so
     density doesn't move it. */
  .lights {
    flex-shrink: 0;
    width: calc(88px - 12px - var(--spacing-3));
    align-self: stretch;
  }

  /* Space runs out in this order: the command bar narrows to a readable
     minimum, then the crumbs' keycaps go, then the branch name is cut short
     with an ellipsis (its tooltip has it in full) — a long branch never
     squeezes the command bar to a stub. */
  .crumbs {
    display: flex;
    align-items: center;
    gap: var(--spacing-1);
    flex: 0 1 auto;
    min-width: 0;
  }

  .btn {
    display: inline-flex;
    align-items: center;
    gap: var(--spacing-2);
    height: var(--control-height);
    padding: 0 var(--spacing-2);
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-md);
    background: var(--color-bg-control);
    color: var(--color-text-primary);
    font-size: var(--font-size-md);
    font-weight: var(--font-weight-medium);
    white-space: nowrap;
    transition:
      background-color var(--duration-state) var(--ease-out),
      border-color var(--duration-state) var(--ease-out),
      transform var(--duration-state) var(--ease-out);
  }
  .btn:hover:not(:disabled) {
    background: var(--color-bg-hover);
  }
  .btn:active:not(:disabled) {
    transform: scale(0.97);
  }
  .btn.ghost {
    background: transparent;
    border-color: transparent;
  }
  .btn.ghost:hover:not(:disabled) {
    background: var(--color-bg-hover);
  }

  /* The branch name gives way first; the repo name only in a very narrow
     window. */
  .repo {
    flex-shrink: 0.2;
    min-width: 4em;
    max-width: 200px;
    color: var(--color-text-muted);
  }
  .crumb-text {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .branch {
    flex: 0 1 auto;
    min-width: 0;
    font-weight: var(--font-weight-semibold);
  }
  .branch-text {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .sep {
    color: var(--color-line);
  }
  .title {
    font-weight: var(--font-weight-semibold);
    color: var(--color-text-muted);
  }

  .center {
    container-type: inline-size;
    flex: 1 1 0;
    min-width: 180px;
    display: flex;
    justify-content: center;
  }
  .command-bar {
    justify-content: space-between;
    width: 440px;
    max-width: 100%;
    min-width: 0;
    height: calc(var(--control-height) + 4px);
    background: var(--color-bg-input);
    color: var(--color-text-faint);
    font-weight: var(--font-weight-normal);
  }
  .placeholder {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .tight .crumbs :global(.kbd) {
    display: none;
  }
  .command-bar :global(.kbd) {
    flex-shrink: 0;
  }

  /* Narrow windows: drop the crumbs' keycaps (the tooltips still say them). */
  @container (max-width: 900px) {
    .crumbs :global(.kbd) {
      display: none;
    }
  }

  /* Show / hide the details: a bare icon that blends into the bar — muted
     while the panel is hidden, the accent colour (and a filled pane) while
     it's shown. */
  .btn.icon {
    flex-shrink: 0;
    justify-content: center;
    width: var(--control-height);
    padding: 0;
    border-color: transparent;
    background: transparent;
    color: var(--color-text-faint);
    transition:
      color var(--duration-state) var(--ease-out),
      transform var(--duration-state) var(--ease-out);
  }
  .btn.icon:hover:not(:disabled) {
    background: transparent;
    color: var(--color-text-primary);
  }
  .btn.icon[aria-pressed='true'],
  .btn.icon[aria-pressed='true']:hover:not(:disabled) {
    color: var(--color-accent);
  }

  .actions {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    flex-shrink: 0;
  }
</style>
