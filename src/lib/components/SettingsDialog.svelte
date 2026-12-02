<!--
  SettingsDialog — the application's unified settings page (General, Appearance,
  Keyboard, Accounts, About), presented in a modal with a left section nav and a
  scrollable content pane. Design language shared with the sister app.
-->
<script lang="ts">
  import { onMount } from 'svelte';
  import { getVersion } from '@tauri-apps/api/app';
  import Modal from '$lib/components/Modal.svelte';
  import Select from '$lib/components/ui/Select.svelte';
  import Checkbox from '$lib/components/ui/Checkbox.svelte';
  import KeybindingsPanel from '$lib/components/settings/KeybindingsPanel.svelte';
  import ThemeEditor from '$lib/components/settings/ThemeEditor.svelte';
  import AccountsPanel from '$lib/components/settings/AccountsPanel.svelte';
  import CloseIcon from '$lib/components/icons/CloseIcon.svelte';
  import { usePreferences } from '$lib/stores/preferences.svelte';
  import { open as openDialog } from '@tauri-apps/plugin-dialog';
  import {
    useTheme,
    THEME_BASES,
    THEME_LABELS,
    DEFAULT_THEME,
    resolveMatchSystem,
  } from '$lib/stores/theme.svelte';
  import { isHexColour } from '$lib/appearance';
  import type { AppPreferences } from '$lib/stores/preferences.svelte';
  import { useKeybindings } from '$lib/stores/keybindings.svelte';
  import { useAccounts } from '$lib/stores/accounts.svelte';
  import { useToast } from '$lib/stores/toast.svelte';
  import { checkForUpdates } from '$lib/commands/updater';

  type Section = 'general' | 'appearance' | 'keyboard' | 'accounts' | 'about';

  let {
    open = $bindable(false),
    section = $bindable<Section>('general'),
  }: { open?: boolean; section?: Section } = $props();

  const prefs = usePreferences();
  const theme = useTheme();
  const kb = useKeybindings();
  const accounts = useAccounts();
  const toast = useToast();

  const SECTIONS: { id: Section; label: string }[] = [
    { id: 'general', label: 'General' },
    { id: 'appearance', label: 'Appearance' },
    { id: 'keyboard', label: 'Keyboard' },
    { id: 'accounts', label: 'Accounts' },
    { id: 'about', label: 'About' },
  ];

  let appVersion = $state<string | null>(null);
  let checking = $state(false);

  // Theme creation state.
  let creatingTheme = $state(false);
  let newThemeName = $state('');
  let newThemeBase = $state<string>(DEFAULT_THEME);
  let themeError = $state<string | null>(null);

  const isCustomTheme = $derived(!theme.isBuiltin(theme.current));
  // Bound from the keyboard panel so Escape doesn't close the dialog mid-capture.
  let capturingId = $state<string | null>(null);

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
  });

  const themeOptions = $derived([
    {
      group: 'Built-in',
      options: theme.builtins.map((name) => ({ value: name, label: THEME_LABELS[name] ?? name })),
    },
    ...(theme.customThemes.length > 0
      ? [
          {
            group: 'Custom',
            options: theme.customThemes.map((t) => ({ value: t.name, label: t.name })),
          },
        ]
      : []),
  ]);

  /** Appearance preferences shown as dropdowns (the full Appearance page with
   *  a live preview is SPEC §14 step 11). */
  const APPEARANCE_KEYS = [
    'accent',
    'customAccent',
    'uiFont',
    'codeFont',
    'ligatures',
    'textSize',
    'density',
    'corners',
  ] as const satisfies readonly (keyof AppPreferences)[];

  const appearanceSelects: {
    key: 'accent' | 'uiFont' | 'codeFont' | 'textSize' | 'density' | 'corners';
    label: string;
    hint: string;
    options: { value: string; label: string }[];
  }[] = [
    {
      key: 'accent',
      label: 'Accent',
      hint: 'Highlight colour on Graphite, Espresso and Daylight',
      options: [
        { value: 'blue', label: 'Blue' },
        { value: 'violet', label: 'Violet' },
        { value: 'green', label: 'Green' },
        { value: 'orange', label: 'Orange' },
        { value: 'pink', label: 'Pink' },
        { value: 'teal', label: 'Teal' },
        { value: 'custom', label: 'Custom…' },
      ],
    },
    {
      key: 'uiFont',
      label: 'Interface Font',
      hint: 'Uses the system font if this one is not installed',
      options: [
        { value: 'inter', label: 'Inter' },
        { value: 'plex', label: 'IBM Plex Sans' },
        { value: 'grotesk', label: 'Space Grotesk' },
        { value: 'system', label: 'System' },
      ],
    },
    {
      key: 'codeFont',
      label: 'Code Font',
      hint: 'Diffs, commit SHAs and paths',
      options: [
        { value: 'jetbrains', label: 'JetBrains Mono' },
        { value: 'plexmono', label: 'IBM Plex Mono' },
        { value: 'fira', label: 'Fira Code' },
        { value: 'system', label: 'System mono' },
      ],
    },
    {
      key: 'textSize',
      label: 'Text Size',
      hint: 'Scales all text',
      options: [
        { value: 'small', label: 'Small' },
        { value: 'medium', label: 'Medium' },
        { value: 'large', label: 'Large' },
      ],
    },
    {
      key: 'density',
      label: 'Density',
      hint: 'Spacing, row heights and button sizes',
      options: [
        { value: 'compact', label: 'Compact' },
        { value: 'cozy', label: 'Cozy' },
        { value: 'roomy', label: 'Roomy' },
      ],
    },
    {
      key: 'corners',
      label: 'Corners',
      hint: 'How rounded panels, buttons and rows are',
      options: [
        { value: 'sharp', label: 'Sharp' },
        { value: 'soft', label: 'Soft' },
        { value: 'round', label: 'Round' },
      ],
    },
  ];

  function setAppearance(key: (typeof appearanceSelects)[number]['key'], value: string) {
    // Values come from the option lists above, which match the preference types.
    prefs.set(key, value as never);
  }

  // Per-section "is at defaults?" — drives the reset link visibility.
  const generalIsDefault = $derived(
    prefs.isDefault('showTabs') &&
      prefs.isDefault('restoreSession') &&
      prefs.isDefault('confirmBeforeDiscard') &&
      prefs.isDefault('separateStagingSections') &&
      prefs.isDefault('autoUpdateCheck'),
  );
  const appearanceIsDefault = $derived(
    prefs.isDefault('defaultView') &&
      prefs.isDefault('defaultDiffView') &&
      prefs.isDefault('showStatusBar') &&
      prefs.isDefault('showPanelToggles') &&
      prefs.isDefault('showCommitGraph') &&
      APPEARANCE_KEYS.every((k) => prefs.isDefault(k)) &&
      theme.current === DEFAULT_THEME,
  );
  const keyboardIsDefault = $derived(Object.keys(kb.overrides).length === 0);

  async function resetGeneral() {
    await prefs.reset('showTabs');
    await prefs.reset('restoreSession');
    await prefs.reset('confirmBeforeDiscard');
    await prefs.reset('separateStagingSections');
    await prefs.reset('autoUpdateCheck');
  }

  async function resetAppearance() {
    await prefs.reset('defaultView');
    await prefs.reset('defaultDiffView');
    await prefs.reset('showStatusBar');
    await prefs.reset('showPanelToggles');
    await prefs.reset('showCommitGraph');
    for (const k of APPEARANCE_KEYS) await prefs.reset(k);
    theme.set(DEFAULT_THEME);
  }

  const themeBaseOptions = $derived([
    {
      group: 'Built-in',
      options: THEME_BASES.map((name) => ({ value: name, label: THEME_LABELS[name] ?? name })),
    },
    ...(theme.customThemes.length > 0
      ? [
          {
            group: 'Custom',
            options: theme.customThemes.map((t) => ({ value: t.name, label: t.name })),
          },
        ]
      : []),
  ]);

  function startCreatingTheme() {
    newThemeName = '';
    // Seed the base with the current theme (or its base if a custom is active).
    const current = theme.current;
    newThemeBase = theme.isBuiltin(current)
      ? current === 'system'
        ? 'dark'
        : current === 'match-system'
          ? resolveMatchSystem()
          : current
      : (theme.activeCustom?.extends ?? DEFAULT_THEME);
    themeError = null;
    creatingTheme = true;
  }

  function cancelCreatingTheme() {
    creatingTheme = false;
    newThemeName = '';
    themeError = null;
  }

  async function confirmCreateTheme() {
    const name = newThemeName.trim();
    if (!name) return;
    if (theme.all.includes(name)) {
      themeError = `A theme named "${name}" already exists.`;
      return;
    }
    try {
      await theme.create(name, newThemeBase);
      creatingTheme = false;
      newThemeName = '';
      themeError = null;
    } catch (err) {
      themeError = err instanceof Error ? err.message : String(err);
    }
  }

  async function importTheme() {
    try {
      const chosen = await openDialog({
        multiple: false,
        filters: [{ name: 'Theme', extensions: ['json'] }],
      });
      if (!chosen || typeof chosen !== 'string') return;
      const name = await theme.import(chosen);
      toast.addToast(`Imported theme "${name}".`, 'success');
    } catch (err) {
      toast.addToast(err instanceof Error ? err.message : String(err), 'error', 0);
    }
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
  onkeydown={(e) => open && e.key === 'Escape' && !capturingId && (close(), e.preventDefault())}
/>

{#if open}
  <Modal label="Settings" onbackdropclick={close}>
    <div
      class="settings-shell"
      role="dialog"
      tabindex="-1"
      aria-label="Settings"
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => e.stopPropagation()}
    >
      <header class="shell-header">
        <h2>Settings</h2>
        <button class="close" aria-label="Close" onclick={close}>
          <CloseIcon width={16} height={16} />
        </button>
      </header>

      <div class="settings-page">
        <!-- Section nav -->
        <nav class="settings-nav" aria-label="Settings sections">
          {#each SECTIONS as s (s.id)}
            <button
              class="nav-item"
              class:active={section === s.id}
              aria-current={section === s.id ? 'page' : undefined}
              onclick={() => (section = s.id)}
            >
              {s.label}
            </button>
          {/each}
        </nav>

        <!-- Content -->
        <div class="settings-content">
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
                  <span class="label-text">Use Tabs</span>
                  <span class="label-hint"
                    >Keep multiple repositories open in tabs. When off, one repository is open at a
                    time and you switch from the projects list.</span
                  >
                </div>
                <Checkbox
                  aria-label="Use Tabs"
                  checked={prefs.current.showTabs}
                  onchange={(c) => prefs.set('showTabs', c)}
                />
              </div>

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
                  <span class="label-text">Separate Staging Sections</span>
                  <span class="label-hint"
                    >Split the changes view into separate "Staged" and "Changes" panes. When off,
                    files appear in one list with checkboxes to stage them inline.</span
                  >
                </div>
                <Checkbox
                  aria-label="Separate Staging Sections"
                  checked={prefs.current.separateStagingSections}
                  onchange={(c) => prefs.set('separateStagingSections', c)}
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
          {:else if section === 'appearance'}
            <div class="section-header">
              <h3 class="section-title">Appearance</h3>
              {#if !appearanceIsDefault}
                <button class="reset-link" onclick={resetAppearance}>Reset page to defaults</button>
              {/if}
            </div>

            <div class="setting-group">
              <div class="setting-row">
                <div class="setting-label">
                  <span class="label-text">Theme</span>
                  <span class="label-hint">Colour scheme for the whole app</span>
                </div>
                <div class="control-row">
                  <Select
                    value={theme.current}
                    options={themeOptions}
                    aria-label="Theme"
                    onchange={(v) => theme.set(v)}
                  />
                  <button class="action-btn" onclick={startCreatingTheme}>New theme…</button>
                  <button class="action-btn" onclick={importTheme}>Import…</button>
                </div>
              </div>

              {#each appearanceSelects as item (item.key)}
                <div class="setting-row">
                  <div class="setting-label">
                    <span class="label-text">{item.label}</span>
                    <span class="label-hint">{item.hint}</span>
                  </div>
                  <div class="control-row">
                    {#if item.key === 'accent' && prefs.current.accent === 'custom'}
                      <input
                        class="accent-picker"
                        type="color"
                        aria-label="Custom accent colour"
                        value={isHexColour(prefs.current.customAccent)
                          ? prefs.current.customAccent
                          : '#6ea8fe'}
                        onchange={(e) => prefs.set('customAccent', e.currentTarget.value)}
                      />
                    {/if}
                    <Select
                      value={prefs.current[item.key]}
                      options={item.options}
                      aria-label={item.label}
                      onchange={(v) => setAppearance(item.key, v)}
                    />
                  </div>
                </div>
              {/each}

              <div class="setting-row">
                <div class="setting-label">
                  <span class="label-text">Code Ligatures</span>
                  <span class="label-hint"
                    >Join character pairs such as -> and != in the code font</span
                  >
                </div>
                <Checkbox
                  aria-label="Code Ligatures"
                  checked={prefs.current.ligatures}
                  onchange={(c) => prefs.set('ligatures', c)}
                />
              </div>
            </div>

            {#if creatingTheme}
              <div class="create-theme">
                <div class="create-theme-row">
                  <input
                    class="theme-input"
                    type="text"
                    placeholder="Theme name"
                    bind:value={newThemeName}
                    onkeydown={(e) => {
                      if (e.key === 'Enter') confirmCreateTheme();
                      if (e.key === 'Escape') cancelCreatingTheme();
                    }}
                    aria-label="New theme name"
                    autocomplete="off"
                    autocorrect="off"
                    autocapitalize="off"
                    spellcheck="false"
                  />
                  <span class="based-on">based on</span>
                  <Select
                    value={newThemeBase}
                    options={themeBaseOptions}
                    aria-label="Base theme"
                    onchange={(v) => (newThemeBase = v)}
                  />
                  <button class="action-btn action-btn--primary" onclick={confirmCreateTheme}
                    >Create</button
                  >
                  <button class="action-btn" onclick={cancelCreatingTheme}>Cancel</button>
                </div>
                {#if themeError}
                  <p class="create-theme-error">{themeError}</p>
                {/if}
              </div>
            {/if}

            {#if isCustomTheme}
              <ThemeEditor themeName={theme.current} ondeleted={() => {}} />
            {:else}
              <p class="section-note">
                Pick a built-in theme, or create a new one from it to customise every colour and
                token. Custom themes are saved as portable JSON in
                <code>~/.config/commitment/themes/</code>.
              </p>
            {/if}

            <h4 class="subsection-title">Defaults</h4>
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
                  <span class="label-text">Default Diff Layout</span>
                  <span class="label-hint">How diffs render when a repository opens</span>
                </div>
                <Select
                  value={prefs.current.defaultDiffView}
                  aria-label="Default diff layout"
                  options={[
                    { value: 'unified', label: 'Unified' },
                    { value: 'split', label: 'Split' },
                  ]}
                  onchange={(v) => prefs.set('defaultDiffView', v as 'unified' | 'split')}
                />
              </div>

              <div class="setting-row">
                <div class="setting-label">
                  <span class="label-text">Show Status Bar</span>
                  <span class="label-hint"
                    >A bar along the bottom showing the branch, its upstream and remote, and the
                    working-tree state</span
                  >
                </div>
                <Checkbox
                  aria-label="Show Status Bar"
                  checked={prefs.current.showStatusBar}
                  onchange={(c) => prefs.set('showStatusBar', c)}
                />
              </div>

              <div class="setting-row">
                <div class="setting-label">
                  <span class="label-text">Show Panel Buttons</span>
                  <span class="label-hint"
                    >Buttons at either end of the status bar to show or hide the projects panel and
                    the side panel</span
                  >
                </div>
                <Checkbox
                  aria-label="Show Panel Buttons"
                  checked={prefs.current.showPanelToggles}
                  disabled={!prefs.current.showStatusBar}
                  onchange={(c) => prefs.set('showPanelToggles', c)}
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
          {:else if section === 'keyboard'}
            <div class="section-header">
              <h3 class="section-title">Keyboard Shortcuts</h3>
              {#if !keyboardIsDefault}
                <button class="reset-link" onclick={() => kb.resetAll()}
                  >Reset all to defaults</button
                >
              {/if}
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
  </Modal>
{/if}

<style>
  .settings-shell {
    width: min(760px, 94vw);
    height: min(560px, 88vh);
    display: flex;
    flex-direction: column;
    background: var(--color-bg-overlay);
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-overlay);
    overflow: hidden;
  }

  .shell-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: var(--spacing-3) var(--spacing-4);
    border-bottom: 1px solid var(--color-border);
    flex-shrink: 0;
  }
  .shell-header h2 {
    font-size: var(--font-size-lg);
  }
  .close {
    display: flex;
    align-items: center;
    justify-content: center;
    padding: var(--spacing-1);
    border-radius: var(--radius-sm);
    color: var(--color-text-muted);
  }
  .close:hover {
    background: var(--color-bg-hover);
    color: var(--color-text-primary);
  }

  .settings-page {
    display: flex;
    flex: 1;
    min-height: 0;
  }

  .settings-nav {
    width: 160px;
    flex-shrink: 0;
    border-right: 1px solid var(--color-border);
    padding: var(--spacing-3) 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .nav-item {
    padding: var(--spacing-2) var(--spacing-4);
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
    background: var(--color-accent-subtle);
    color: var(--color-accent);
    font-weight: var(--font-weight-medium);
  }

  .settings-content {
    flex: 1;
    overflow-y: auto;
    padding: var(--spacing-5) var(--spacing-6);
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
  .section-note code {
    font-family: var(--font-family-mono);
    font-size: 0.95em;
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
  }

  .control-row {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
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
  .action-btn--primary {
    background: var(--color-accent);
    border-color: var(--color-accent);
    color: var(--color-text-on-accent);
  }
  .action-btn--primary:hover:not(:disabled) {
    background: var(--color-accent-hover);
    border-color: var(--color-accent-hover);
    color: var(--color-text-on-accent);
  }

  .create-theme {
    margin-top: var(--spacing-3);
    padding: var(--spacing-3);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-md);
    background: var(--color-bg-secondary);
  }
  .create-theme-row {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    flex-wrap: wrap;
  }
  .theme-input {
    height: 28px;
    padding: 0 var(--spacing-2);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-sm);
    background: var(--color-bg-primary);
    color: var(--color-text-primary);
    font-size: var(--font-size-sm);
    outline: none;
    flex: 1;
    min-width: 140px;
  }
  .accent-picker {
    width: 28px;
    height: 28px;
    padding: 2px;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-sm);
    background: var(--color-bg-primary);
    cursor: pointer;
  }
  .theme-input:focus {
    border-color: var(--color-accent);
  }
  .based-on {
    font-size: var(--font-size-xs);
    color: var(--color-text-muted);
    flex-shrink: 0;
  }
  .create-theme-error {
    margin-top: var(--spacing-2);
    font-size: var(--font-size-xs);
    color: var(--color-danger);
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
</style>
