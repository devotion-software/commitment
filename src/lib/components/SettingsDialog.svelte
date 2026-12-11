<!--
  SettingsDialog — Settings as a full-window page (SPEC §9): its own section
  sidebar (Appearance, Keyboard shortcuts, General, Accounts, About) and a
  scrollable content pane; Done or Escape returns.
-->
<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { getVersion } from '@tauri-apps/api/app';
  import Kbd from '$lib/components/ui/Kbd.svelte';
  import AppearancePanel from '$lib/components/settings/AppearancePanel.svelte';
  import Select from '$lib/components/ui/Select.svelte';
  import Checkbox from '$lib/components/ui/Checkbox.svelte';
  import ActionButton from '$lib/components/ui/ActionButton.svelte';
  import { open as openDirDialog } from '@tauri-apps/plugin-dialog';
  import { displayChord } from '$lib/keybindings/keymap';
  import KeybindingsPanel from '$lib/components/settings/KeybindingsPanel.svelte';
  import AccountsPanel from '$lib/components/settings/AccountsPanel.svelte';
  import OpenWithPanel from '$lib/components/settings/OpenWithPanel.svelte';
  import { usePreferences } from '$lib/stores/preferences.svelte';
  import { useTheme } from '$lib/stores/theme.svelte';
  import { useProjects } from '$lib/stores/projects.svelte';
  import {
    getNotificationOptin,
    setNotificationOptin,
    getNotifyKinds,
    setNotifyKinds,
    type NotifyKinds,
  } from '$lib/commands/notifications';
  import { useKeybindings } from '$lib/stores/keybindings.svelte';
  import { useAccounts } from '$lib/stores/accounts.svelte';
  import { useToast } from '$lib/stores/toast.svelte';
  import { checkForUpdates } from '$lib/commands/updater';
  import { radioGroups } from '$lib/actions/radioGroups';

  type Section =
    'general' | 'appearance' | 'keyboard' | 'git' | 'accounts' | 'diff' | 'notifications' | 'about';

  let {
    open = $bindable(false),
    section = $bindable<Section>('appearance'),
  }: { open?: boolean; section?: Section } = $props();

  const prefs = usePreferences();
  const projects = useProjects();

  // Notifications: which kinds, then which repositories (all, unless turned off).
  const NOTIFY_KINDS: { key: keyof NotifyKinds; label: string; hint: string }[] = [
    {
      key: 'ciFailed',
      label: 'Pipeline failed',
      hint: 'On the branch you have checked out, or a pull request you opened',
    },
    { key: 'ciPassed', label: 'Pipeline passed again', hint: 'After it had failed' },
    {
      key: 'newCommits',
      label: 'New commits to pull',
      hint: 'Someone pushed to your branch: Commitment fetches it in the background',
    },
    { key: 'comments', label: 'New comments', hint: 'On your pull requests' },
    { key: 'newPr', label: 'New pull requests', hint: 'Anyone opening one' },
    { key: 'prClosed', label: 'Pull request merged or closed', hint: 'Any pull request' },
  ];
  let notifyKinds = $state<NotifyKinds | null>(null);
  let notifyOptins = $state<Record<string, boolean>>({});
  async function loadNotify() {
    try {
      notifyKinds = await getNotifyKinds();
    } catch {
      notifyKinds = null;
    }
    for (const p of projects.projects) {
      try {
        notifyOptins[p.path] = await getNotificationOptin(p.path);
      } catch {
        notifyOptins[p.path] = true;
      }
    }
  }
  async function setKind(key: keyof NotifyKinds, on: boolean) {
    if (!notifyKinds) return;
    const before = notifyKinds;
    notifyKinds = { ...notifyKinds, [key]: on };
    try {
      await setNotifyKinds(notifyKinds);
    } catch (e) {
      notifyKinds = before;
      toast.addToast(e instanceof Error ? e.message : String(e), 'error');
    }
  }
  async function setNotify(path: string, enabled: boolean) {
    notifyOptins[path] = enabled;
    try {
      await setNotificationOptin(path, enabled);
    } catch (e) {
      notifyOptins[path] = !enabled;
      toast.addToast(e instanceof Error ? e.message : String(e), 'error');
    }
  }
  const theme = useTheme();
  const kb = useKeybindings();
  const accounts = useAccounts();
  const toast = useToast();

  const SECTIONS: { id: Section; label: string }[] = [
    { id: 'appearance', label: 'Appearance' },
    { id: 'keyboard', label: 'Keyboard shortcuts' },
    { id: 'git', label: 'Git' },
    { id: 'accounts', label: 'Accounts' },
    { id: 'diff', label: 'Diff & editor' },
    { id: 'notifications', label: 'Notifications' },
    { id: 'general', label: 'General' },
    { id: 'about', label: 'About' },
  ];

  let appVersion = $state<string | null>(null);
  let checking = $state(false);

  // Bound from the keyboard panel so Escape doesn't close the dialog mid-capture.
  let capturingId = $state<string | null>(null);

  // Move focus into the page when it opens (onto the current section in the
  // list, so ↑/↓ work straight away), and back where it was on close.
  let shellEl = $state<HTMLElement>();
  let navEl = $state<HTMLElement>();
  let contentEl = $state<HTMLElement>();
  let returnFocus: HTMLElement | null = null;
  $effect(() => {
    if (!open || !shellEl) return;
    returnFocus = document.activeElement as HTMLElement | null;
    void tick().then(focusNav);
    return () => returnFocus?.focus?.();
  });

  // ── Keyboard ──────────────────────────────────────────────────────────────
  // The section list: ↑/↓ (Home/End) open each section as they reach it,
  // keeping the keyboard in the list; → or ⏎ move into the section. In a
  // section, Tab or ↑/↓ move between controls, and ← (outside text fields)
  // goes back to the list.
  function focusNav() {
    const i = SECTIONS.findIndex((s) => s.id === section);
    navEl?.querySelector<HTMLElement>(`[data-section-index="${i}"]`)?.focus();
  }

  /** Text fields, an open dropdown and a shortcut being recorded keep ← / →
   *  for themselves. (Option groups handle their own arrows, passing on ←
   *  from their first option.) */
  function ownsArrows(el: Element | null): boolean {
    if (!el) return false;
    return !!el.closest(
      'input:not([type="checkbox"]):not([type="radio"]), textarea, select, ' +
        '[contenteditable="true"], [aria-expanded="true"], .capturing',
    );
  }

  /** The section's Tab stops, in order (an option group counts once). */
  function contentStops(): HTMLElement[] {
    const candidates = contentEl?.querySelectorAll<HTMLElement>(
      'button:not([disabled]), input:not([disabled]), [tabindex], select, textarea, a[href]',
    );
    return Array.from(candidates ?? []).filter(
      (c) => c.tabIndex >= 0 && c.getClientRects().length > 0,
    );
  }

  /** The section's first Tab stop (an option group's chosen option). */
  function focusContent() {
    contentStops()[0]?.focus();
  }

  function onNavKeydown(e: KeyboardEvent) {
    if (e.metaKey || e.ctrlKey || e.altKey || e.shiftKey) return;
    const at = SECTIONS.findIndex((s) => s.id === section);
    let next = -1;
    if (e.key === 'ArrowDown') next = Math.min(SECTIONS.length - 1, at + 1);
    else if (e.key === 'ArrowUp') next = Math.max(0, at - 1);
    else if (e.key === 'Home') next = 0;
    else if (e.key === 'End') next = SECTIONS.length - 1;
    else if (e.key === 'ArrowRight' || e.key === 'Enter') {
      e.preventDefault();
      void tick().then(focusContent);
      return;
    } else return;
    e.preventDefault();
    section = SECTIONS[next].id;
    void tick().then(focusNav);
  }

  function onContentKeydown(e: KeyboardEvent) {
    if (e.metaKey || e.ctrlKey || e.altKey || e.shiftKey || e.defaultPrevented) return;
    const target = e.target as Element;
    if (ownsArrows(target)) return;
    if (e.key === 'ArrowLeft') {
      e.preventDefault();
      focusNav();
    } else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      // ↑ / ↓ step through the section's controls. (A dropdown keeps them
      // to open its list.)
      if (target.closest('[role="combobox"], textarea')) return;
      const stops = contentStops();
      const at = stops.findIndex((s) => s === target || s.contains(target));
      const next = stops[at + (e.key === 'ArrowDown' ? 1 : -1)];
      if (!next) return;
      e.preventDefault();
      next.focus();
      next.scrollIntoView({ block: 'nearest' });
    }
  }

  onMount(async () => {
    try {
      appVersion = await getVersion();
    } catch {
      appVersion = null;
    }
  });

  // Load the relevant data whenever the dialog opens or the section changes.
  $effect(() => {
    if (!open) return;
    if (!prefs.loaded) prefs.load();
    if (!kb.loaded) kb.load();
    if (section === 'accounts') accounts.load();
    if (section === 'appearance') theme.loadCustomThemes();
    if (section === 'notifications') void loadNotify();
  });

  // Per-section "is at defaults?" — drives the reset link visibility.
  const generalIsDefault = $derived(
    prefs.isDefault('restoreSession') &&
      prefs.isDefault('confirmBeforeDiscard') &&
      prefs.isDefault('autoFetchMinutes') &&
      prefs.isDefault('autoUpdateCheck') &&
      prefs.isDefault('defaultView') &&
      prefs.isDefault('defaultDiffView') &&
      prefs.isDefault('diffLongLines') &&
      prefs.isDefault('showCommitGraph') &&
      prefs.isDefault('combineChangeLists') &&
      prefs.isDefault('conventionalCommits') &&
      prefs.isDefault('absoluteTimes') &&
      prefs.isDefault('firstNamesOnly') &&
      prefs.isDefault('hideSidebar') &&
      prefs.isDefault('cloneLocation') &&
      prefs.isDefault('cloneProtocol'),
  );
  const keyboardIsDefault = $derived(Object.keys(kb.overrides).length === 0);

  async function resetGeneral() {
    await prefs.reset('restoreSession');
    await prefs.reset('confirmBeforeDiscard');
    await prefs.reset('autoFetchMinutes');
    await prefs.reset('autoUpdateCheck');
    await prefs.reset('defaultView');
    await prefs.reset('defaultDiffView');
    await prefs.reset('diffLongLines');
    await prefs.reset('showCommitGraph');
    await prefs.reset('combineChangeLists');
    await prefs.reset('conventionalCommits');
    await prefs.reset('absoluteTimes');
    await prefs.reset('firstNamesOnly');
    await prefs.reset('hideSidebar');
    await prefs.reset('cloneLocation');
    await prefs.reset('cloneProtocol');
  }

  async function pickCloneLocation() {
    const picked = await openDirDialog({
      directory: true,
      multiple: false,
      title: 'Default Location for Clones',
    });
    if (typeof picked === 'string') await prefs.set('cloneLocation', picked);
  }

  function close() {
    open = false;
  }

  async function handleCheckUpdates() {
    if (checking) return;
    checking = true;
    toast.addToast('Checking for updates…', 'info', 2500);
    try {
      const result = await checkForUpdates();
      if (result.status === 'upToDate') toast.addToast('You are on the latest version.', 'success');
      else if (result.status === 'error')
        toast.addToast(`Update check failed: ${result.message}`, 'error');
      else
        toast.addToast(`Version ${result.version} is available.`, 'info', 0, {
          label: 'Install & restart',
          onClick: () => {
            result.install();
          },
        });
    } finally {
      checking = false;
    }
  }
</script>

<svelte:window
  onkeydown={(e) =>
    open &&
    e.key === 'Escape' &&
    !e.defaultPrevented &&
    !capturingId &&
    (close(), e.preventDefault())}
/>

{#if open}
  <div
    bind:this={shellEl}
    class="settings-shell"
    role="dialog"
    aria-modal="true"
    tabindex="-1"
    aria-label="Settings"
    onkeydown={(e) => e.stopPropagation()}
  >
    <div class="settings-frame">
      <header class="shell-header">
        <h2>Settings</h2>
        <button class="done" onclick={close}>Done <Kbd single chord="Escape" /></button>
      </header>

      <div class="settings-page">
        <!-- Section nav -->
        <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
        <nav
          class="settings-nav"
          aria-label="Settings sections"
          bind:this={navEl}
          onkeydown={onNavKeydown}
        >
          {#each SECTIONS as s, i (s.id)}
            <button
              class="nav-item"
              class:active={section === s.id}
              aria-current={section === s.id ? 'page' : undefined}
              data-section-index={i}
              tabindex={section === s.id ? 0 : -1}
              onclick={() => (section = s.id)}
            >
              {s.label}
            </button>
          {/each}
        </nav>

        <!-- Content -->
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div
          class="settings-content"
          bind:this={contentEl}
          use:radioGroups
          onkeydown={onContentKeydown}
        >
          {#if section === 'general'}
            <div class="section-header">
              <h3 class="section-title">General</h3>
              {#if !generalIsDefault}
                <button class="reset-link" onclick={resetGeneral}>Reset page to defaults</button>
              {/if}
            </div>
            <div class="setting-group">
              <div class="setting-row">
                <div class="setting-label">
                  <span class="label-text">Restore Previous Session</span>
                  <span class="label-hint">Reopen the repositories you had open on startup</span>
                </div>
                <Checkbox
                  aria-label="Restore Previous Session"
                  checked={prefs.current.restoreSession}
                  onchange={(c) => prefs.set('restoreSession', c)}
                />
              </div>
              <div class="setting-row">
                <div class="setting-label">
                  <span class="label-text">Hide Sidebar</span>
                  <span class="label-hint"
                    >Hide the views list on the left completely; switch views with their shortcuts
                    or the command palette</span
                  >
                </div>
                <Checkbox
                  aria-label="Hide Sidebar"
                  checked={prefs.current.hideSidebar}
                  onchange={(c) => prefs.set('hideSidebar', c)}
                />
              </div>
            </div>

            <h4 class="subsection-title">Updates</h4>
            <div class="setting-group">
              <div class="setting-row">
                <div class="setting-label">
                  <span class="label-text">Check for Updates Automatically</span>
                  <span class="label-hint">Check for a newer signed build at startup</span>
                </div>
                <Checkbox
                  aria-label="Check for Updates Automatically"
                  checked={prefs.current.autoUpdateCheck}
                  onchange={(c) => prefs.set('autoUpdateCheck', c)}
                />
              </div>
            </div>
          {:else if section === 'git'}
            <div class="section-header">
              <h3 class="section-title">Git</h3>
            </div>
            <div class="setting-group">
              <div class="setting-row">
                <div class="setting-label">
                  <span class="label-text">Default View</span>
                  <span class="label-hint">Panel a repository opens on (applies to new tabs)</span>
                </div>
                <Select
                  value={prefs.current.defaultView}
                  aria-label="Default view"
                  options={[
                    { value: 'changes', label: 'Changes' },
                    { value: 'history', label: 'History' },
                  ]}
                  onchange={(v) => prefs.set('defaultView', v as 'changes' | 'history')}
                />
              </div>
              <div class="setting-row">
                <div class="setting-label">
                  <span class="label-text">Fetch Automatically</span>
                  <span class="label-hint"
                    >Check the remote for new commits in the background while the window is in front</span
                  >
                </div>
                <Select
                  value={String(prefs.current.autoFetchMinutes)}
                  aria-label="Fetch automatically"
                  options={[
                    { value: '5', label: 'Every 5 minutes' },
                    { value: '10', label: 'Every 10 minutes' },
                    { value: '30', label: 'Every 30 minutes' },
                    { value: '0', label: 'Never' },
                  ]}
                  onchange={(v) => prefs.set('autoFetchMinutes', Number(v))}
                />
              </div>
              <div class="setting-row">
                <div class="setting-label">
                  <span class="label-text">Confirm Before Discarding</span>
                  <span class="label-hint">Ask before discarding a file's uncommitted changes</span>
                </div>
                <Checkbox
                  aria-label="Confirm Before Discarding"
                  checked={prefs.current.confirmBeforeDiscard}
                  onchange={(c) => prefs.set('confirmBeforeDiscard', c)}
                />
              </div>
              <div class="setting-row">
                <div class="setting-label">
                  <span class="label-text">One List for Changes</span>
                  <span class="label-hint"
                    >On the Changes page, show changed and staged files as one list, with a tickbox
                    on each for whether it's staged</span
                  >
                </div>
                <Checkbox
                  aria-label="One List for Changes"
                  checked={prefs.current.combineChangeLists}
                  onchange={(c) => prefs.set('combineChangeLists', c)}
                />
              </div>
              <div class="setting-row">
                <div class="setting-label">
                  <span class="label-text">Conventional Commits</span>
                  <span class="label-hint"
                    >In the commit box, pick a type and scope (feat, fix(api)…) that start the
                    summary. Shown anyway when a summary already starts that way</span
                  >
                </div>
                <Checkbox
                  aria-label="Conventional Commits"
                  checked={prefs.current.conventionalCommits}
                  onchange={(c) => prefs.set('conventionalCommits', c)}
                />
              </div>
              <div class="setting-row">
                <div class="setting-label">
                  <span class="label-text">Exact Dates and Times</span>
                  <span class="label-hint"
                    >Show every time as DD/MM/YY HH:mm, instead of "5m ago", "Yesterday" or "Mon"</span
                  >
                </div>
                <Checkbox
                  aria-label="Exact Dates and Times"
                  checked={prefs.current.absoluteTimes}
                  onchange={(c) => prefs.set('absoluteTimes', c)}
                />
              </div>
              <div class="setting-row">
                <div class="setting-label">
                  <span class="label-text">First Names Only</span>
                  <span class="label-hint"
                    >Show people by their first name ("Joe Herbert" as "Joe") wherever commit
                    authors and reviewers are listed</span
                  >
                </div>
                <Checkbox
                  aria-label="First Names Only"
                  checked={prefs.current.firstNamesOnly}
                  onchange={(c) => prefs.set('firstNamesOnly', c)}
                />
              </div>
              <div class="setting-row">
                <div class="setting-label">
                  <span class="label-text">Show Commit Graph</span>
                  <span class="label-hint"
                    >Draw the branch graph beside the commits in history; off shows a plain list</span
                  >
                </div>
                <Checkbox
                  aria-label="Show Commit Graph"
                  checked={prefs.current.showCommitGraph}
                  onchange={(c) => prefs.set('showCommitGraph', c)}
                />
              </div>
            </div>
            <h4 class="subsection-title">Cloning</h4>
            <div class="setting-group">
              <div class="setting-row">
                <div class="setting-label">
                  <span class="label-text">Default Location</span>
                  <span class="label-hint" title={prefs.current.cloneLocation || undefined}
                    >{prefs.current.cloneLocation
                      ? `New clones go into ${prefs.current.cloneLocation}`
                      : 'The folder new clones go into; until it’s set you choose each time'}</span
                  >
                </div>
                <div class="inline-actions">
                  {#if prefs.current.cloneLocation}
                    <ActionButton onclick={() => prefs.reset('cloneLocation')}>Clear</ActionButton>
                  {/if}
                  <ActionButton onclick={pickCloneLocation}>Choose…</ActionButton>
                </div>
              </div>
              <div class="setting-row">
                <div class="setting-label">
                  <span class="label-text">Clone With</span>
                  <span class="label-hint"
                    >The URL used for a repository you pick from your accounts: HTTPS signs in with
                    the account, SSH with your SSH key</span
                  >
                </div>
                <Select
                  value={prefs.current.cloneProtocol}
                  aria-label="Clone with"
                  options={[
                    { value: 'https', label: 'HTTPS' },
                    { value: 'ssh', label: 'SSH' },
                  ]}
                  onchange={(v) => prefs.set('cloneProtocol', v as 'https' | 'ssh')}
                />
              </div>
            </div>
            <p class="section-note">
              Signing, Git LFS and remotes are set per repository: open a repository's settings from
              its card on the Repos page, or from the command palette.
            </p>
          {:else if section === 'diff'}
            <div class="section-header">
              <h3 class="section-title">Diff &amp; editor</h3>
            </div>
            <div class="setting-group">
              <div class="setting-row">
                <div class="setting-label">
                  <span class="label-text">Diff Layout</span>
                  <span class="label-hint"
                    >One column, or old and new side by side ({displayChord(
                      kb.chordFor('toggle-diff-layout'),
                    )} switches)</span
                  >
                </div>
                <Select
                  value={prefs.current.defaultDiffView}
                  aria-label="Diff layout"
                  options={[
                    { value: 'unified', label: 'Unified' },
                    { value: 'split', label: 'Split' },
                  ]}
                  onchange={(v) => prefs.set('defaultDiffView', v as 'unified' | 'split')}
                />
              </div>
              <div class="setting-row">
                <div class="setting-label">
                  <span class="label-text">Long Lines</span>
                  <span class="label-hint"
                    >Wrap them onto further lines, or keep each on one line and scroll sideways</span
                  >
                </div>
                <Select
                  value={prefs.current.diffLongLines}
                  aria-label="Long lines"
                  options={[
                    { value: 'wrap', label: 'Wrap' },
                    { value: 'scroll', label: 'Scroll sideways' },
                  ]}
                  onchange={(v) => prefs.set('diffLongLines', v as 'wrap' | 'scroll')}
                />
              </div>
            </div>
            <h4 class="subsection-title">Open Files With</h4>
            <OpenWithPanel />
            <p class="section-note">
              Open a file from Changes or History with {displayChord(kb.chordFor('open-file'))}, its
              menu, or Open on its diff. The code font and ligatures are under Appearance.
            </p>
          {:else if section === 'notifications'}
            <div class="section-header">
              <h3 class="section-title">Notifications</h3>
            </div>
            <p class="section-note">
              Commitment checks every couple of minutes, even when its window is closed, and tells
              you when something needs you.
            </p>
            {#if notifyKinds}
              {@const kinds = notifyKinds}
              <div class="setting-group">
                {#each NOTIFY_KINDS as k (k.key)}
                  <div class="setting-row">
                    <div class="setting-label">
                      <label class="label-text" for="notify-{k.key}">{k.label}</label>
                      <span class="label-hint">{k.hint}</span>
                    </div>
                    <Checkbox
                      id="notify-{k.key}"
                      checked={kinds[k.key]}
                      onchange={(c) => setKind(k.key, c)}
                    />
                  </div>
                {/each}
              </div>
            {/if}
            <h4 class="subsection-title">Repositories</h4>
            <div class="setting-group">
              {#each projects.projects as p (p.path)}
                <div class="setting-row">
                  <div class="setting-label">
                    <span class="label-text">{p.name}</span>
                    <span class="label-hint">{p.path}</span>
                  </div>
                  <Checkbox
                    aria-label={`Notifications for ${p.name}`}
                    checked={notifyOptins[p.path] ?? true}
                    onchange={(c) => setNotify(p.path, c)}
                  />
                </div>
              {:else}
                <p class="section-note">Add a repository to choose its notifications.</p>
              {/each}
            </div>
          {:else if section === 'appearance'}
            <div class="section-header">
              <h3 class="section-title">Appearance</h3>
            </div>
            <AppearancePanel />
          {:else if section === 'keyboard'}
            <div class="section-header">
              <h3 class="section-title">Keyboard Shortcuts</h3>
              {#if !keyboardIsDefault}
                <button class="reset-link" onclick={() => kb.resetAll()}
                  >Reset all to defaults</button
                >
              {/if}
            </div>
            <div class="setting-group">
              <div class="setting-row">
                <div class="setting-label">
                  <span class="label-text">Show Shortcuts on Buttons</span>
                  <span class="label-hint">Each button's key, drawn on the button</span>
                </div>
                <Checkbox
                  aria-label="Show Shortcuts on Buttons"
                  checked={prefs.current.buttonKeys}
                  onchange={(c) => prefs.set('buttonKeys', c)}
                />
              </div>
              <div class="setting-row">
                <div class="setting-label">
                  <span class="label-text">Keyboard Only</span>
                  <span class="label-hint"
                    >Hide buttons that have a shortcut; their keys still work (press ? for the list)</span
                  >
                </div>
                <Checkbox
                  aria-label="Keyboard Only"
                  checked={prefs.current.keyboardOnly}
                  onchange={(c) => prefs.set('keyboardOnly', c)}
                />
              </div>
            </div>
            <p class="section-note">
              Click any shortcut, then press the key combination you want. Press Escape to cancel.
            </p>
            <KeybindingsPanel bind:capturingId />
          {:else if section === 'accounts'}
            <div class="section-header">
              <h3 class="section-title">Accounts &amp; SSH Keys</h3>
            </div>
            <AccountsPanel />
          {:else if section === 'about'}
            <div class="section-header">
              <h3 class="section-title">About</h3>
            </div>
            <div class="about">
              <div class="about-app">Commitment</div>
              <div class="about-tagline">A native, keyboard-first Git client.</div>
              <div class="about-version">Version {appVersion ?? '—'}</div>
              <button class="action-btn" disabled={checking} onclick={handleCheckUpdates}>
                {checking ? 'Checking…' : 'Check for updates'}
              </button>
            </div>
          {/if}
        </div>
      </div>
    </div>
  </div>
{/if}

<style>
  /* A full page below the title bar, over the workspace. */
  .settings-shell {
    position: fixed;
    inset: var(--titlebar-height) 0 0 0;
    z-index: 800;
    display: flex;
    background: var(--app-background, var(--color-bg-opaque));
    animation: settings-in var(--duration-panel, 220ms) var(--ease-out, ease) both;
  }
  /* Unpainted: the shell's window background (the Glassmorphism themes'
     gradient) shows through, as it does behind the views. */
  .settings-frame {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-width: 0;
  }
  @keyframes settings-in {
    from {
      opacity: 0;
      transform: translateY(6px);
    }
  }

  .shell-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 16px var(--spacing-8);
    border-bottom: 1px solid var(--color-border);
    flex-shrink: 0;
  }
  .shell-header h2 {
    margin: 0;
    font-size: 20px;
    font-weight: var(--font-weight-semibold);
  }
  .done {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    height: var(--control-height);
    padding: 0 12px;
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-md);
    background: var(--color-bg-control);
    color: var(--color-text-primary);
    font-weight: var(--font-weight-medium);
  }
  .done:hover {
    background: var(--color-bg-hover);
  }

  .settings-page {
    display: flex;
    flex: 1;
    min-height: 0;
  }

  /* Unpainted like the rest of the page, so every theme's window background
     (the Glassmorphism gradient included) runs under it; the border alone
     sets it apart. */
  .settings-nav {
    width: 220px;
    background: transparent;
    flex-shrink: 0;
    border-right: 1px solid var(--color-border);
    padding: var(--spacing-3) 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .nav-item {
    margin: 0 8px;
    border-radius: var(--radius-md);
    padding: 8px 12px;
    text-align: left;
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
    transition:
      background var(--transition-fast),
      color var(--transition-fast);
  }
  .nav-item:hover {
    background: var(--color-bg-hover);
    color: var(--color-text-primary);
  }
  .nav-item.active {
    background: var(--color-bg-active);
    color: var(--color-text-primary);
    font-weight: var(--font-weight-medium);
  }
  /* The keyboard is in the list: an accent edge on the current section, like
     the views sidebar's cursor. */
  .nav-item:focus-visible,
  :global(:root[data-input='keyboard']) .nav-item:focus {
    outline: none;
    box-shadow: inset 2px 0 0 var(--color-accent);
  }

  .settings-content {
    flex: 1;
    min-width: 0;
    overflow-y: auto;
    padding: 24px var(--spacing-8) 32px;
    container-type: inline-size;
  }

  .section-header {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: var(--spacing-3);
    margin-bottom: var(--spacing-4);
  }
  .section-title {
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-semibold);
    color: var(--color-text-primary);
  }
  .subsection-title {
    font-size: var(--font-size-md);
    font-weight: var(--font-weight-semibold);
    color: var(--color-text-primary);
    margin-top: var(--spacing-6);
    margin-bottom: var(--spacing-4);
  }
  .section-note {
    font-size: var(--font-size-xs);
    color: var(--color-text-muted);
    margin-top: var(--spacing-2);
    line-height: 1.5;
  }

  .reset-link {
    align-self: flex-start;
    padding: 0;
    border: none;
    background: none;
    font-size: var(--font-size-xs);
    color: var(--color-accent);
    cursor: pointer;
  }
  .reset-link:hover {
    text-decoration: underline;
  }

  .setting-group {
    display: flex;
    flex-direction: column;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-md);
    overflow: hidden;
  }
  .setting-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--spacing-4);
    padding: var(--spacing-3) var(--spacing-4);
    border-bottom: 1px solid var(--color-border);
  }
  .setting-row:last-child {
    border-bottom: none;
  }
  .setting-label {
    display: flex;
    flex-direction: column;
    gap: 2px;
    flex: 1;
    min-width: 0;
  }
  .label-text {
    font-size: var(--font-size-sm);
    color: var(--color-text-primary);
    font-weight: var(--font-weight-medium);
  }
  .label-hint {
    font-size: var(--font-size-xs);
    color: var(--color-text-muted);
    overflow-wrap: anywhere;
  }

  .action-btn {
    height: 28px;
    padding: 0 var(--spacing-3);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-sm);
    background: var(--color-bg-secondary);
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
    transition: background var(--transition-fast);
  }
  .action-btn:hover:not(:disabled) {
    background: var(--color-bg-hover);
    color: var(--color-text-primary);
  }
  .action-btn:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }

  .about {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: var(--spacing-2);
  }
  .about-app {
    font-size: 20px;
    font-weight: var(--font-weight-semibold);
  }
  .about-tagline {
    color: var(--color-text-muted);
    font-size: var(--font-size-sm);
  }
  .about-version {
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
    margin-bottom: var(--spacing-2);
    font-family: var(--font-family-mono);
  }
  .inline-actions {
    display: flex;
    gap: var(--spacing-2);
    flex-shrink: 0;
  }
</style>
