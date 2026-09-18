<!--
  ThemeEditor — live CSS-variable editor for a custom theme. Edits apply to the
  document root instantly and persist (debounced) via the theme store. Renaming,
  exporting and deleting the theme are exposed in the header.
-->
<script lang="ts">
  import { save as saveDialog } from '@tauri-apps/plugin-dialog';
  import { useTheme } from '$lib/stores/theme.svelte';
  import { useToast } from '$lib/stores/toast.svelte';
  import { VARIABLE_GROUPS } from './theme-variables';

  interface Props {
    themeName: string;
    ondeleted?: () => void;
  }

  const { themeName, ondeleted }: Props = $props();
  const theme = useTheme();
  const toast = useToast();

  const themeData = $derived(theme.customThemes.find((t) => t.name === themeName));

  let editingName = $state('');
  $effect(() => {
    editingName = themeName;
  });

  const debounceTimers = new Map<string, ReturnType<typeof setTimeout>>();

  function getValue(varName: string): string {
    const stored = themeData?.variables[varName];
    if (stored !== undefined && stored !== '') return stored;
    if (typeof document === 'undefined') return '';
    return getComputedStyle(document.documentElement).getPropertyValue(varName).trim();
  }

  function isColorVar(varName: string): boolean {
    return varName.startsWith('--color-') || varName.startsWith('--list-row-');
  }

  function handleChange(varName: string, value: string) {
    // Update in memory + live preview instantly; persist on a short debounce so
    // dragging the colour picker doesn't hammer the filesystem.
    theme.previewVariable(themeName, varName, value);
    const existing = debounceTimers.get(varName);
    if (existing) clearTimeout(existing);
    debounceTimers.set(
      varName,
      setTimeout(async () => {
        debounceTimers.delete(varName);
        try {
          await theme.persist(themeName);
        } catch (err) {
          toast.addToast(err instanceof Error ? err.message : String(err), 'error', 0);
        }
      }, 400),
    );
  }

  async function commitRename() {
    const trimmed = editingName.trim();
    if (!trimmed || trimmed === themeName) {
      editingName = themeName;
      return;
    }
    try {
      await theme.rename(themeName, trimmed);
    } catch (err) {
      editingName = themeName;
      toast.addToast(err instanceof Error ? err.message : String(err), 'error', 0);
    }
  }

  async function handleDelete() {
    try {
      await theme.remove(themeName);
      ondeleted?.();
    } catch (err) {
      toast.addToast(err instanceof Error ? err.message : String(err), 'error', 0);
    }
  }

  async function handleExport() {
    try {
      const filePath = await saveDialog({
        defaultPath: `${themeName}.json`,
        filters: [{ name: 'Theme', extensions: ['json'] }],
      });
      if (!filePath) return;
      await theme.export(themeName, filePath);
      toast.addToast('Theme exported.', 'success');
    } catch (err) {
      toast.addToast(err instanceof Error ? err.message : String(err), 'error', 0);
    }
  }
</script>

<div class="theme-editor">
  {#if !themeData}
    <div class="editor-loading">Theme not found.</div>
  {:else}
    <div class="editor-meta">
      <div class="editor-meta-left">
        <input
          class="theme-name-input"
          type="text"
          bind:value={editingName}
          onblur={commitRename}
          onkeydown={(e) => {
            if (e.key === 'Enter') (e.currentTarget as HTMLInputElement).blur();
            if (e.key === 'Escape') {
              editingName = themeName;
              (e.currentTarget as HTMLInputElement).blur();
            }
          }}
          aria-label="Theme name"
          autocomplete="off"
          autocorrect="off"
          autocapitalize="off"
          spellcheck="false"
        />
        <span class="theme-extends">based on: {themeData.extends}</span>
      </div>
      <div class="editor-meta-actions">
        <button class="meta-btn" onclick={handleExport} aria-label="Export theme">Export</button>
        <button class="meta-btn meta-btn--danger" onclick={handleDelete} aria-label="Delete theme"
          >Delete</button
        >
      </div>
    </div>

    {#each VARIABLE_GROUPS as group (group.label)}
      <div class="var-group">
        <div class="group-label">{group.label}</div>
        {#each group.vars as varName (varName)}
          {@const value = getValue(varName)}
          <div class="var-row">
            <span class="var-name" title={varName}>{varName}</span>
            {#if isColorVar(varName)}
              <div class="color-input-wrap">
                <span class="color-swatch" style="background: {value};"></span>
                <input
                  type="color"
                  class="color-input"
                  value={value.startsWith('#') ? value : '#000000'}
                  oninput={(e) =>
                    handleChange(varName, (e.currentTarget as HTMLInputElement).value)}
                  aria-label="Pick colour for {varName}"
                />
                <input
                  type="text"
                  class="text-input text-input--sm"
                  {value}
                  onchange={(e) =>
                    handleChange(varName, (e.currentTarget as HTMLInputElement).value)}
                  aria-label="Colour value for {varName}"
                  autocomplete="off"
                  autocorrect="off"
                  autocapitalize="off"
                  spellcheck="false"
                />
              </div>
            {:else}
              <input
                type="text"
                class="text-input"
                {value}
                onchange={(e) => handleChange(varName, (e.currentTarget as HTMLInputElement).value)}
                aria-label="Value for {varName}"
                autocomplete="off"
                autocorrect="off"
                autocapitalize="off"
                spellcheck="false"
              />
            {/if}
          </div>
        {/each}
      </div>
    {/each}
  {/if}
</div>

<style>
  .theme-editor {
    display: flex;
    flex-direction: column;
    gap: var(--spacing-4);
  }

  .editor-loading {
    color: var(--color-text-muted);
    font-size: var(--font-size-sm);
    font-style: italic;
  }

  .editor-meta {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--spacing-3);
    padding-bottom: var(--spacing-2);
    border-bottom: 1px solid var(--color-border);
  }
  .editor-meta-left {
    display: flex;
    align-items: center;
    gap: var(--spacing-3);
    flex: 1;
    min-width: 0;
  }
  .editor-meta-actions {
    display: flex;
    align-items: center;
    gap: var(--spacing-1);
    flex-shrink: 0;
  }

  .meta-btn {
    height: 26px;
    padding: 0 var(--spacing-2);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--color-text-secondary);
    font-size: var(--font-size-xs);
    cursor: pointer;
    transition:
      background var(--transition-fast),
      color var(--transition-fast);
  }
  .meta-btn:hover {
    background: var(--color-bg-hover);
    color: var(--color-text-primary);
  }
  .meta-btn--danger {
    border-color: var(--color-danger);
    color: var(--color-danger);
  }
  .meta-btn--danger:hover {
    background: var(--color-danger-subtle);
  }

  .theme-name-input {
    font-weight: var(--font-weight-semibold);
    font-size: var(--font-size-sm);
    color: var(--color-text-primary);
    background: transparent;
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    padding: 1px var(--spacing-1);
    outline: none;
    min-width: 80px;
    max-width: 220px;
    transition:
      border-color var(--transition-fast),
      background var(--transition-fast);
  }
  .theme-name-input:hover {
    border-color: var(--color-border);
    background: var(--color-bg-secondary);
  }
  .theme-name-input:focus {
    border-color: var(--color-accent);
    background: var(--color-bg-secondary);
  }

  .theme-extends {
    font-size: var(--font-size-xs);
    color: var(--color-text-muted);
  }

  .var-group {
    display: flex;
    flex-direction: column;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-md);
    overflow: hidden;
  }
  .group-label {
    padding: var(--spacing-1) var(--spacing-3);
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
    color: var(--color-text-muted);
    text-transform: uppercase;
    letter-spacing: 0.06em;
    background: var(--color-bg-secondary);
    border-bottom: 1px solid var(--color-border);
  }
  .var-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--spacing-3);
    padding: var(--spacing-2) var(--spacing-3);
    border-bottom: 1px solid var(--color-border);
    min-height: 36px;
  }
  .var-row:last-child {
    border-bottom: none;
  }
  .var-name {
    font-size: var(--font-size-xs);
    font-family: var(--font-family-mono);
    color: var(--color-text-secondary);
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    max-width: 200px;
  }

  .color-input-wrap {
    display: flex;
    align-items: center;
    gap: var(--spacing-1);
    flex: 1;
    max-width: 320px;
  }
  .color-swatch {
    width: 18px;
    height: 18px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--color-border);
    flex-shrink: 0;
  }
  .color-input {
    width: 32px;
    height: 24px;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-sm);
    cursor: pointer;
    padding: 0 2px;
    background: transparent;
    flex-shrink: 0;
  }

  .text-input {
    height: 26px;
    padding: 0 var(--spacing-2);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-sm);
    background: var(--color-bg-secondary);
    color: var(--color-text-primary);
    font-size: var(--font-size-xs);
    font-family: var(--font-family-mono);
    outline: none;
    flex: 1;
    min-width: 0;
    max-width: 320px;
    transition: border-color var(--transition-fast);
  }
  .text-input--sm {
    flex: 1;
    min-width: 0;
    width: auto;
  }
  .text-input:focus {
    border-color: var(--color-accent);
  }
</style>
