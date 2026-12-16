<script lang="ts">
  import Modal from './Modal.svelte';
  import Kbd from './ui/Kbd.svelte';
  import { useKeybindings } from '$lib/stores/keybindings.svelte';
  import { FOCUS_PANELS } from '$lib/stores/panels.svelte';
  import { COMMANDS } from '$lib/keybindings/defaults';

  /**
   * The `?` overlay: every key, with the section for the panel you're in shown
   * first. Remappable shortcuts are read from the keybindings store, so the
   * help always matches what you've configured.
   */
  let {
    open = $bindable(false),
    region = null,
    onCustomise,
  }: {
    open?: boolean;
    /** `data-focus-region` of the panel that last had focus. */
    region?: string | null;
    onCustomise?: () => void;
  } = $props();

  const kb = useKeybindings();

  type Row = { keys: (string | null)[]; label: string };
  type Section = { id: string; title: string; regions: string[]; rows: Row[] };

  /** Commands the sections below describe in their own words. */
  const described = new Set<string>();
  const bound = (id: string) => {
    described.add(id);
    return kb.chordFor(id);
  };

  const sections = $derived<Section[]>([
    {
      id: 'move',
      title: 'Moving around',
      regions: [],
      rows: [
        { keys: ['ArrowUp', 'ArrowDown'], label: 'Move through a list' },
        {
          keys: ['ArrowLeft', 'ArrowRight'],
          label: 'Move between panels (← from the views sidebar: Repositories)',
        },
        { keys: ['Tab', 'Shift+Tab'], label: 'Next / previous panel' },
        { keys: ['Enter'], label: 'Open, check out or apply the selected item' },
        { keys: ['Escape'], label: 'Step back: close, clear a filter, leave the commit box' },
      ],
    },
    {
      id: 'changes',
      title: 'Changed files',
      regions: ['changes'],
      rows: [
        { keys: ['Space'], label: 'Stage (in Changed) / unstage (in Staged) the file' },
        {
          keys: ['Shift+ArrowUp', 'Shift+ArrowDown'],
          label: 'Select several files (Space and ⌘⌫ act on all; or ⇧-click)',
        },
        { keys: ['Enter'], label: 'Show the start of its diff (with details hidden)' },
        { keys: ['Shift+Enter'], label: 'Open the full diff' },
        { keys: ['Tab'], label: 'Into the commit message (⇧Tab back to the files)' },
        {
          keys: [bound('show-changes')],
          label: 'Into the commit message, from anywhere in Changes',
        },
        { keys: [bound('undo-last-commit')], label: 'Undo the last commit, if not pushed' },
        { keys: [bound('unstage-file')], label: 'Unstage the file' },
        { keys: ['Mod+Backspace'], label: 'Discard changes (in Staged: staged ones too)' },
        { keys: [bound('stage-all')], label: 'Stage everything' },
        { keys: [bound('unstage-all')], label: 'Unstage everything' },
        { keys: [bound('stash')], label: 'Stash all' },
      ],
    },
    {
      id: 'diff',
      title: 'Diff',
      regions: ['diff'],
      rows: [
        { keys: ['ArrowUp', 'ArrowDown'], label: 'Move line by line (row by row in split)' },
        { keys: ['Space'], label: 'Stage / unstage the line, or the selected range' },
        { keys: ['Shift+ArrowUp', 'Shift+ArrowDown'], label: 'Select a range of lines' },
        {
          keys: [bound('previous-hunk'), bound('next-hunk')],
          label: 'Previous / next hunk (in History, then the previous / next file)',
        },
        { keys: ['Shift+Space'], label: 'Stage / unstage the whole hunk' },
        { keys: ['Mod+Backspace'], label: 'Discard the line, or the selected range' },
        { keys: ['Mod+Shift+Backspace'], label: 'Discard the whole hunk' },
        { keys: ['Escape'], label: 'Clear the range, else back to the file list' },
        { keys: [bound('toggle-diff-layout')], label: 'Unified / split' },
      ],
    },
    {
      id: 'branches',
      title: 'Branches',
      regions: ['sidebar'],
      rows: [
        { keys: ['Enter'], label: 'Check out the branch' },
        { keys: ['/'], label: 'Filter branches' },
        { keys: [bound('rename-item')], label: 'Rename the branch' },
        { keys: [bound('pin-branch')], label: 'Pin / unpin the branch (keeps it at the top)' },
      ],
    },
    {
      id: 'history',
      title: 'History',
      regions: ['commits', 'detail'],
      rows: [
        { keys: ['ArrowUp', 'ArrowDown'], label: 'Browse commits' },
        { keys: ['Enter'], label: "Into the commit's files (shows details if hidden)" },
        { keys: ['Shift+Enter'], label: 'Open the full diff' },
        { keys: [bound('go-to-branch')], label: "Go to a branch's latest commit" },
        { keys: ['/'], label: 'Search commits' },
      ],
    },
    {
      id: 'stashes',
      title: 'Stashes',
      regions: [],
      rows: [
        {
          keys: ['Enter'],
          label: 'Restore the stash, keeping it (switches to its branch first)',
        },
        { keys: ['Mod+Enter'], label: 'Restore and delete the stash' },
        { keys: ['Mod+Backspace'], label: 'Delete the stash (asks first)' },
        { keys: [bound('rename-item')], label: 'Rename the stash' },
      ],
    },
    {
      id: 'prs',
      title: 'Pull requests',
      regions: [],
      rows: [
        { keys: [bound('new-pull-request')], label: 'New pull request (on its page)' },
        { keys: [bound('merge-pr')], label: 'Merge the selected pull request (asks first)' },
        { keys: [bound('reply-pr')], label: 'Reply: the first open conversation, or a comment' },
      ],
    },
    {
      id: 'panels',
      title: 'Jump to a panel',
      regions: [],
      rows: FOCUS_PANELS.map((p) => ({ keys: [p.key], label: p.label })),
    },
    {
      id: 'anywhere',
      title: 'Anywhere (when not typing)',
      regions: [],
      rows: [
        { keys: [bound('commit')], label: 'Commit staged changes' },
        { keys: [bound('commit-all')], label: 'Stage everything and commit' },
        { keys: [bound('push')], label: 'Push' },
        { keys: [bound('force-push')], label: 'Force push' },
        { keys: [bound('pull')], label: 'Fetch and pull' },
        { keys: [bound('fetch')], label: 'Fetch: check for new commits' },
        { keys: [bound('switch-branch')], label: 'Switch or create a branch' },
        { keys: ['/'], label: 'Filter the current list' },
        { keys: [bound('focus-scope-chips')], label: 'Choose what the view shows (then ←/→)' },
        { keys: [bound('command-palette')], label: 'Command palette' },
        {
          keys: [
            bound('show-changes'),
            bound('show-history'),
            bound('show-branches'),
            bound('show-stashes'),
            bound('show-prs'),
            bound('show-checks'),
          ],
          label: 'Changes / History / Branches / Stashes / Pull requests / Checks',
        },
        { keys: [bound('toggle-details')], label: 'Show / hide details' },
        { keys: [bound('show-repositories')], label: 'Repos (Esc goes back)' },
        { keys: ['?'], label: 'This help' },
      ],
    },
  ]);

  /** Every other shortcut that has a key, by its category in Customise
   *  shortcuts — so a new one shows up here without being added by hand. */
  const more = $derived.by<Section[]>(() => {
    const byCategory = new Map<string, Row[]>();
    for (const c of COMMANDS) {
      const chord = kb.chordFor(c.id);
      if (!chord || described.has(c.id)) continue;
      const rows = byCategory.get(c.category) ?? [];
      rows.push({ keys: [chord], label: c.label });
      byCategory.set(c.category, rows);
    }
    return [...byCategory].map(([category, rows]) => ({
      id: `more-${category}`,
      title: category === 'General' ? 'More shortcuts' : `More: ${category}`,
      regions: [],
      rows,
    }));
  });

  // The current panel's section first, marked; the rest in their usual order.
  const ordered = $derived.by(() => {
    const all = [...sections, ...more];
    const here = all.filter((s) => region && s.regions.includes(region));
    return [...here, ...all.filter((s) => !here.includes(s))];
  });

  function close() {
    open = false;
  }

  let scroller = $state<HTMLElement | null>(null);

  /** Lines / pages / ends: ↑ ↓ (j k), PageUp PageDown (Space, ⇧Space), Home End. */
  function scrollKey(e: KeyboardEvent): boolean {
    if (!scroller || e.metaKey || e.ctrlKey || e.altKey) return false;
    const t = e.target as HTMLElement | null;
    // Buttons keep Space; nothing else in the modal takes these keys.
    if (e.key === ' ' && t?.closest('button')) return false;
    const line = 40;
    const page = Math.max(line, scroller.clientHeight - line);
    let top: number | null = null;
    let by = 0;
    switch (e.key) {
      case 'ArrowDown':
      case 'j':
        by = line;
        break;
      case 'ArrowUp':
      case 'k':
        by = -line;
        break;
      case 'PageDown':
        by = page;
        break;
      case 'PageUp':
        by = -page;
        break;
      case ' ':
        by = e.shiftKey ? -page : page;
        break;
      case 'Home':
        top = 0;
        break;
      case 'End':
        top = scroller.scrollHeight;
        break;
      default:
        return false;
    }
    scroller.scrollTop = top ?? scroller.scrollTop + by;
    return true;
  }
</script>

<svelte:window
  onkeydown={(e) => {
    if (open && e.key === 'Escape') {
      e.preventDefault();
      close();
    } else if (open && scrollKey(e)) {
      e.preventDefault();
    }
  }}
/>

{#if open}
  <Modal label="Keyboard help" onbackdropclick={close}>
    <div class="help" role="document" bind:this={scroller}>
      <header>
        <h2>Keyboard</h2>
        <button class="link" onclick={() => onCustomise?.()}>Customise shortcuts…</button>
      </header>
      <div class="grid">
        {#each ordered as section (section.id)}
          {@const here = !!region && section.regions.includes(region)}
          <section class:here>
            <h3>
              {section.title}
              {#if here}<span class="badge">This panel</span>{/if}
            </h3>
            <dl>
              {#each section.rows as row (row.label)}
                {@const keys = row.keys.filter((k): k is string => !!k)}
                {#if keys.length}
                  <div class="row">
                    <dt>
                      {#each keys as k, i (k)}
                        {#if i > 0}<span class="or">/</span>{/if}
                        <Kbd chord={k} />
                      {/each}
                    </dt>
                    <dd>{row.label}</dd>
                  </div>
                {/if}
              {/each}
            </dl>
          </section>
        {/each}
      </div>
    </div>
  </Modal>
{/if}

<style>
  .help {
    width: min(760px, calc(100vw - 48px));
    max-height: calc(100vh - 96px);
    overflow-y: auto;
    padding: var(--spacing-5);
    background: var(--color-bg-overlay);
    -webkit-backdrop-filter: var(--glass-blur);
    backdrop-filter: var(--glass-blur);
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-xl);
    box-shadow: var(--shadow-overlay);
  }

  header {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    margin-bottom: var(--spacing-4);
  }
  h2 {
    font-size: var(--font-size-lg);
  }
  .link {
    font-size: var(--font-size-sm);
    color: var(--color-accent);
  }
  .link:hover {
    text-decoration: underline;
  }

  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(320px, 1fr));
    gap: var(--spacing-4) var(--spacing-6);
  }

  section {
    padding: var(--spacing-2);
    border-radius: var(--radius-lg);
  }
  section.here {
    background: var(--color-accent-subtle);
  }

  h3 {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    margin-bottom: var(--spacing-2);
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--color-text-muted);
  }
  .badge {
    padding: 0 6px;
    border-radius: 9px;
    background: var(--color-accent);
    color: var(--color-text-on-accent);
    font-size: 10px;
    letter-spacing: 0;
    text-transform: none;
  }

  .row {
    display: grid;
    grid-template-columns: 120px 1fr;
    align-items: center;
    gap: var(--spacing-3);
    padding: 3px 0;
  }
  dt {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 4px;
  }
  dd {
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .or {
    font-size: var(--font-size-xs);
    color: var(--color-text-disabled);
  }
</style>
