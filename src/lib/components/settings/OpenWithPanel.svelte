<!--
  OpenWithPanel — Settings › Diff & editor › Open files with: the app a file
  opens in from Changes or History (E, the file's menu, or Open on its diff).
  A default app, plus one per file extension; unset, the OS default for the
  file type is used.
-->
<script lang="ts">
  import { onMount } from 'svelte';
  import { open as openDialog } from '@tauri-apps/plugin-dialog';
  import { useOpenWith, appName, normaliseExtension } from '$lib/stores/openWith.svelte';
  import { useToast } from '$lib/stores/toast.svelte';

  const openWith = useOpenWith();
  const toast = useToast();

  onMount(() => {
    if (!openWith.loaded) void openWith.load();
  });

  const extensions = $derived(
    Object.entries(openWith.byExtension).sort(([a], [b]) => a.localeCompare(b)),
  );

  /** Pick an app (an .app bundle on macOS, a program elsewhere). */
  async function pickApp(): Promise<string | null> {
    try {
      const picked = await openDialog({
        title: 'Choose an app',
        defaultPath: navigator.userAgent.includes('Mac') ? '/Applications' : undefined,
        filters: navigator.userAgent.includes('Mac')
          ? [{ name: 'Applications', extensions: ['app'] }]
          : undefined,
        multiple: false,
        directory: false,
      });
      return typeof picked === 'string' ? picked : null;
    } catch (e) {
      toast.addToast(e instanceof Error ? e.message : String(e), 'error');
      return null;
    }
  }

  async function chooseDefault() {
    const app = await pickApp();
    if (app) await openWith.setDefault(app);
  }

  async function chooseFor(ext: string) {
    const app = await pickApp();
    if (app) await openWith.setForExtension(ext, app);
  }

  let newExt = $state('');
  const newKey = $derived(normaliseExtension(newExt));
  async function addExtension() {
    if (!newKey) return;
    const app = await pickApp();
    if (!app) return;
    await openWith.setForExtension(newKey, app);
    newExt = '';
  }
</script>

<div class="setting-group">
  <div class="setting-row">
    <div class="setting-label">
      <span class="label-text">Default App</span>
      <span class="label-hint">
        {openWith.defaultApp
          ? `Files open in ${appName(openWith.defaultApp)}`
          : "Files open in your system's default app for their type"}
      </span>
    </div>
    <div class="buttons">
      {#if openWith.defaultApp}
        <button class="action-btn" onclick={() => openWith.setDefault(null)}
          >Use system default</button
        >
      {/if}
      <button class="action-btn" onclick={chooseDefault}>Choose app…</button>
    </div>
  </div>

  {#each extensions as [ext, app] (ext)}
    <div class="setting-row">
      <div class="setting-label">
        <span class="label-text"><span class="ext mono">.{ext}</span> files</span>
        <span class="label-hint" title={app}>Open in {appName(app)}</span>
      </div>
      <div class="buttons">
        <button class="action-btn" onclick={() => chooseFor(ext)}>Change…</button>
        <button
          class="action-btn"
          aria-label={`Remove the app for .${ext} files`}
          onclick={() => openWith.removeExtension(ext)}>Remove</button
        >
      </div>
    </div>
  {/each}

  <div class="setting-row">
    <div class="setting-label">
      <span class="label-text">For a File Type</span>
      <span class="label-hint">Open one extension in its own app, whatever the default</span>
    </div>
    <div class="buttons">
      <input
        class="ext-input mono"
        placeholder="e.g. md"
        aria-label="File extension"
        bind:value={newExt}
        onkeydown={(e) => {
          if (e.key === 'Enter') {
            e.preventDefault();
            void addExtension();
          }
        }}
      />
      <button class="action-btn" disabled={!newKey} onclick={addExtension}>Choose app…</button>
    </div>
  </div>
</div>

<style>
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
    overflow: hidden;
    font-size: var(--font-size-xs);
    color: var(--color-text-muted);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .ext {
    padding: 0 4px;
    border-radius: var(--radius-sm);
    background: var(--color-bg-tertiary);
  }
  .buttons {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    flex-shrink: 0;
  }
  .ext-input {
    width: 90px;
    height: 28px;
    padding: 0 var(--spacing-2);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-sm);
    background: var(--color-bg-input);
    color: var(--color-text-primary);
    font-size: var(--font-size-sm);
  }
  .action-btn {
    height: 28px;
    padding: 0 var(--spacing-3);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-sm);
    background: var(--color-bg-secondary);
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
    white-space: nowrap;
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
</style>
