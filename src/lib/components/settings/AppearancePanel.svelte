<!--
  AppearancePanel — Settings › Appearance (SPEC §9). Every control applies
  instantly: theme and accent tiles, fonts previewed in themselves, text size /
  density / corners, and every colour (editing one on a built-in theme makes a
  custom theme from it). A sticky live preview on the right shows a mini
  Changes card so choices can be judged on real content.
-->
<script lang="ts">
  import { open as openDialog, save as saveDialog } from '@tauri-apps/plugin-dialog';
  import { usePreferences, type AppPreferences } from '$lib/stores/preferences.svelte';
  import {
    useTheme,
    THEME_LABELS,
    DEFAULT_THEME,
    resolveMatchSystem,
  } from '$lib/stores/theme.svelte';
  import { useToast } from '$lib/stores/toast.svelte';
  import { themesOpen } from '$lib/commands/themes';
  import { isHexColour } from '$lib/appearance';
  import ThemeEditor from './ThemeEditor.svelte';
  import { VARIABLE_GROUPS } from './theme-variables';
  import { onMount } from 'svelte';
  import Select from '$lib/components/ui/Select.svelte';
  import { listFonts, type FontFamily } from '$lib/commands/fonts';

  const prefs = usePreferences();
  const theme = useTheme();
  const toast = useToast();

  onMount(() => {
    void theme.loadCustomThemes();
    listFonts()
      .then((f) => (installed = Array.isArray(f) ? f : []))
      .catch(() => (installed = []));
  });

  // ── Theme ──────────────────────────────────────────────────────────────────
  /** Swatches for each built-in: window, card, text, a line of accent. */
  const SWATCH: Record<string, [string, string, string]> = {
    graphite: ['#111214', '#16181c', '#e8e9ec'],
    espresso: ['#161412', '#1e1b18', '#ede6dd'],
    daylight: ['#f6f7f9', '#ffffff', '#16181c'],
    dark: ['#1e1e24', '#26262e', '#e6e6ea'],
    light: ['#f2f2f5', '#ffffff', '#1d1d22'],
    'high-contrast': ['#000000', '#0a0a0a', '#ffffff'],
  };
  const MAIN_THEMES = ['graphite', 'espresso', 'daylight', 'match-system'];
  const GLASS_THEMES = ['dark', 'light', 'high-contrast', 'system'];
  const isCustom = $derived(!theme.isBuiltin(theme.current));

  // ── Accent ─────────────────────────────────────────────────────────────────
  const ACCENTS: { id: AppPreferences['accent']; label: string; dark: string; light: string }[] = [
    { id: 'blue', label: 'Blue', dark: '#6ea8fe', light: '#2f6fdb' },
    { id: 'violet', label: 'Violet', dark: '#b48cf2', light: '#7c4ddb' },
    { id: 'green', label: 'Green', dark: '#56d364', light: '#1a7f37' },
    { id: 'orange', label: 'Orange', dark: '#f0a56b', light: '#c25e0a' },
    { id: 'pink', label: 'Pink', dark: '#f28cc4', light: '#c2347f' },
    { id: 'teal', label: 'Teal', dark: '#56c7d6', light: '#0e7c8a' },
  ];
  let customDraft = $state('');
  $effect(() => {
    customDraft = prefs.current.customAccent;
  });
  function setCustom(hex: string) {
    customDraft = hex;
    if (!isHexColour(hex)) return;
    void prefs.set('customAccent', hex);
    void prefs.set('accent', 'custom');
  }

  // ── Fonts and sizes ────────────────────────────────────────────────────────
  const UI_FONTS: { id: AppPreferences['uiFont']; label: string; family: string }[] = [
    { id: 'inter', label: 'Inter', family: 'Inter, sans-serif' },
    { id: 'plex', label: 'IBM Plex Sans', family: "'IBM Plex Sans', sans-serif" },
    { id: 'grotesk', label: 'Space Grotesk', family: "'Space Grotesk', sans-serif" },
    { id: 'system', label: 'System', family: 'system-ui, -apple-system, sans-serif' },
  ];
  const CODE_FONTS: { id: AppPreferences['codeFont']; label: string; family: string }[] = [
    { id: 'jetbrains', label: 'JetBrains Mono', family: "'JetBrains Mono', monospace" },
    { id: 'plexmono', label: 'IBM Plex Mono', family: "'IBM Plex Mono', monospace" },
    { id: 'fira', label: 'Fira Code', family: "'Fira Code', monospace" },
    { id: 'system', label: 'System mono', family: "ui-monospace, 'SF Mono', Menlo, monospace" },
  ];
  // Any installed font, beyond the four suggestions.
  let installed = $state<FontFamily[]>([]);
  /** Likely code fonts: fixed-width, or named like one (not every code font
   *  marks itself fixed-width). */
  const looksMono = (f: FontFamily) =>
    f.monospaced || /mono|code|courier|consol|menlo|monaco|terminal/i.test(f.name);
  const uiFontOptions = $derived(installed.map((f) => ({ value: f.name, label: f.name })));
  const codeFontOptions = $derived(
    [
      {
        group: 'Fixed-width',
        options: installed.filter(looksMono).map((f) => ({ value: f.name, label: f.name })),
      },
      {
        group: 'Other fonts',
        options: installed
          .filter((f) => !looksMono(f))
          .map((f) => ({ value: f.name, label: f.name })),
      },
    ].filter((g) => g.options.length),
  );
  async function pickFont(which: 'ui' | 'code', name: string) {
    if (!name) return;
    if (which === 'ui') {
      await prefs.set('uiFontCustom', name);
      await prefs.set('uiFont', 'custom');
    } else {
      await prefs.set('codeFontCustom', name);
      await prefs.set('codeFont', 'custom');
    }
  }
  /** A family name as a CSS font-family, for its tile. */
  const cssFamily = (name: string, fallback: string) =>
    `"${name.replace(/["\\]/g, '')}", ${fallback}`;
  const uiCustom = $derived(prefs.current.uiFontCustom?.trim() ?? '');
  const codeCustom = $derived(prefs.current.codeFontCustom?.trim() ?? '');

  type Seg = 'textSize' | 'density' | 'corners';
  const SEGMENTS: { key: Seg; label: string; options: { id: string; label: string }[] }[] = [
    {
      key: 'textSize',
      label: 'Text size',
      options: [
        { id: 'small', label: 'Small' },
        { id: 'medium', label: 'Medium' },
        { id: 'large', label: 'Large' },
      ],
    },
    {
      key: 'density',
      label: 'Density',
      options: [
        { id: 'compact', label: 'Compact' },
        { id: 'cozy', label: 'Cozy' },
        { id: 'roomy', label: 'Roomy' },
      ],
    },
    {
      key: 'corners',
      label: 'Corners',
      options: [
        { id: 'sharp', label: 'Sharp' },
        { id: 'soft', label: 'Soft' },
        { id: 'round', label: 'Round' },
      ],
    },
  ];

  // ── Every colour (built-in themes) ─────────────────────────────────────────
  const MAIN_TOKENS: { name: string; label: string }[] = [
    { name: '--color-accent', label: 'Accent' },
    { name: '--color-bg-opaque', label: 'Window' },
    { name: '--color-bg-card', label: 'Cards' },
    { name: '--color-bg-control', label: 'Buttons' },
    { name: '--color-border', label: 'Borders' },
    { name: '--color-text-primary', label: 'Text' },
    { name: '--color-text-secondary', label: 'Secondary text' },
    { name: '--color-text-muted', label: 'Muted text' },
    { name: '--color-success', label: 'Added / success' },
    { name: '--color-warning', label: 'Edited / warning' },
    { name: '--color-danger', label: 'Removed / danger' },
  ];
  /** Every other colour token, grouped as in the theme editor. */
  const COLOUR_GROUPS = VARIABLE_GROUPS.filter((g) => g.vars.some((v) => v.startsWith('--color')))
    .map((g) => ({
      label: g.label,
      vars: g.vars.filter((v) => !MAIN_TOKENS.some((t) => t.name === v)),
    }))
    .filter((g) => g.vars.length);
  let showAll = $state(false);
  /** The current computed value of each colour token, re-read when the look changes. */
  const tokenValues = $derived.by(() => {
    void theme.current;
    void prefs.current.accent;
    void prefs.current.customAccent;
    if (typeof document === 'undefined') return {} as Record<string, string | null>;
    const cs = getComputedStyle(document.documentElement);
    const names = [...MAIN_TOKENS.map((t) => t.name), ...COLOUR_GROUPS.flatMap((g) => g.vars)];
    return Object.fromEntries(names.map((n) => [n, colourHex(cs.getPropertyValue(n))]));
  });
  /** A colour value as #rrggbb, or null when it isn't a plain colour. */
  function colourHex(value: string): string | null {
    const v = value.trim();
    if (isHexColour(v) || /^rgba?\(/.test(v)) return toHex(v);
    return null;
  }
  function toHex(value: string): string {
    const v = value.trim();
    if (isHexColour(v))
      return v.length === 4 ? `#${[...v.slice(1)].map((c) => c + c).join('')}` : v;
    const m = /rgba?\(\s*(\d+)[\s,]+(\d+)[\s,]+(\d+)/.exec(v);
    if (!m) return '#000000';
    return `#${[m[1], m[2], m[3]].map((n) => Number(n).toString(16).padStart(2, '0')).join('')}`;
  }

  /** A theme of your own based on the current built-in one, switched to. */
  async function makeOwnCopy(): Promise<string> {
    const base = theme.current === 'match-system' ? resolveMatchSystem() : theme.current;
    const label = THEME_LABELS[base] ?? base;
    let customName = `${label} (mine)`;
    for (let n = 2; theme.all.includes(customName); n++) customName = `${label} (mine ${n})`;
    await theme.create(customName, base === 'system' ? 'dark' : base);
    theme.set(customName);
    toast.addToast(`Saved as a new theme, “${customName}”.`, 'success', 3000);
    return customName;
  }

  /** Override one colour on top of a built-in theme: make a custom theme from
   *  it the first time, then save the colour there. */
  async function overrideToken(name: string, value: string) {
    try {
      const customName = await makeOwnCopy();
      await theme.saveVariable(customName, name, value);
    } catch (e) {
      toast.addToast(e instanceof Error ? e.message : String(e), 'error');
    }
  }

  // ── Buttons ────────────────────────────────────────────────────────────────
  /** Open the theme's JSON file; a built-in theme is copied to one of your own first. */
  async function editThemeFile() {
    try {
      await themesOpen(isCustom ? theme.current : await makeOwnCopy());
    } catch (e) {
      toast.addToast(e instanceof Error ? e.message : String(e), 'error');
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
      theme.set(name);
      toast.addToast(`Imported theme “${name}”.`, 'success');
    } catch (e) {
      toast.addToast(e instanceof Error ? e.message : String(e), 'error', 0);
    }
  }
  async function exportTheme() {
    try {
      const path = await saveDialog({
        defaultPath: `${theme.current}.json`,
        filters: [{ name: 'Theme', extensions: ['json'] }],
      });
      if (!path) return;
      await theme.export(isCustom ? theme.current : await makeOwnCopy(), path);
      toast.addToast('Theme exported.', 'success');
    } catch (e) {
      toast.addToast(e instanceof Error ? e.message : String(e), 'error');
    }
  }
  const APPEARANCE_KEYS = [
    'accent',
    'customAccent',
    'uiFont',
    'codeFont',
    'uiFontCustom',
    'codeFontCustom',
    'ligatures',
    'textSize',
    'density',
    'corners',
    'reduceMotion',
  ] as const satisfies readonly (keyof AppPreferences)[];
  const atDefaults = $derived(
    APPEARANCE_KEYS.every((k) => prefs.isDefault(k)) && theme.current === DEFAULT_THEME,
  );
  async function resetAll() {
    for (const k of APPEARANCE_KEYS) await prefs.reset(k);
    theme.set(DEFAULT_THEME);
  }
</script>

<div class="appearance">
  <div class="controls">
    <section class="block">
      <h4>Theme</h4>
      <!-- One choice, so one group across both rows: ←/→ run on from one
           row into the next and ↑/↓ move between them. -->
      <div class="theme-group" role="radiogroup" aria-label="Theme">
        <div class="tiles">
          {#each MAIN_THEMES as t (t)}
            {@render themeTile(t)}
          {/each}
        </div>
        <div class="tiles small">
          {#each GLASS_THEMES as t (t)}
            {@render themeTile(t)}
          {/each}
          {#each theme.customThemes as c (c.name)}
            {@render themeTile(c.name)}
          {/each}
        </div>
      </div>
    </section>

    <section class="block">
      <h4>Accent</h4>
      <div class="accents" role="radiogroup" aria-label="Accent">
        {#each ACCENTS as a (a.id)}
          <button
            class="accent"
            role="radio"
            aria-checked={prefs.current.accent === a.id}
            aria-label={a.label}
            title={a.label}
            style:--swatch-a={a.dark}
            style:--swatch-b={a.light}
            onclick={() => prefs.set('accent', a.id)}
          ></button>
        {/each}
        <label class="custom" class:on={prefs.current.accent === 'custom'}>
          <input
            type="color"
            aria-label="Custom accent colour"
            value={isHexColour(customDraft) ? customDraft : '#6ea8fe'}
            oninput={(e) => setCustom(e.currentTarget.value)}
          />
          <input
            class="hex mono"
            aria-label="Custom accent hex"
            placeholder="#hex"
            value={customDraft}
            oninput={(e) => setCustom(e.currentTarget.value.trim())}
          />
        </label>
      </div>
    </section>

    <section class="block">
      <h4>Interface font</h4>
      <div class="fonts" role="radiogroup" aria-label="Interface font">
        {#each UI_FONTS as f (f.id)}
          <button
            class="font"
            role="radio"
            aria-checked={prefs.current.uiFont === f.id}
            style:font-family={f.family}
            onclick={() => prefs.set('uiFont', f.id)}
          >
            <span class="font-sample">Aa</span>
            <span class="font-name">{f.label}</span>
          </button>
        {/each}
        {#if uiCustom}
          <button
            class="font"
            role="radio"
            aria-checked={prefs.current.uiFont === 'custom'}
            style:font-family={cssFamily(uiCustom, 'system-ui, sans-serif')}
            onclick={() => prefs.set('uiFont', 'custom')}
          >
            <span class="font-sample">Aa</span>
            <span class="font-name">{uiCustom}</span>
          </button>
        {/if}
      </div>
      {#if installed.length}
        <div class="any-font">
          <span>Any installed font</span>
          <Select
            searchable
            aria-label="Any installed interface font"
            placeholder="Choose a font…"
            value={prefs.current.uiFont === 'custom' ? uiCustom : ''}
            options={uiFontOptions}
            onchange={(v) => void pickFont('ui', v)}
          />
        </div>
      {/if}
    </section>

    <section class="block">
      <h4>Code font</h4>
      <div class="fonts" role="radiogroup" aria-label="Code font">
        {#each CODE_FONTS as f (f.id)}
          <button
            class="font"
            role="radio"
            aria-checked={prefs.current.codeFont === f.id}
            style:font-family={f.family}
            onclick={() => prefs.set('codeFont', f.id)}
          >
            <span class="font-sample code">{'=> !='}</span>
            <span class="font-name">{f.label}</span>
          </button>
        {/each}
        {#if codeCustom}
          <button
            class="font"
            role="radio"
            aria-checked={prefs.current.codeFont === 'custom'}
            style:font-family={cssFamily(codeCustom, 'ui-monospace, monospace')}
            onclick={() => prefs.set('codeFont', 'custom')}
          >
            <span class="font-sample code">{'=> !='}</span>
            <span class="font-name">{codeCustom}</span>
          </button>
        {/if}
      </div>
      {#if installed.length}
        <div class="any-font">
          <span>Any installed font</span>
          <Select
            searchable
            aria-label="Any installed code font"
            placeholder="Choose a font…"
            value={prefs.current.codeFont === 'custom' ? codeCustom : ''}
            options={codeFontOptions}
            onchange={(v) => void pickFont('code', v)}
          />
        </div>
      {/if}
      <label class="toggle">
        <input
          type="checkbox"
          checked={prefs.current.ligatures}
          onchange={(e) => prefs.set('ligatures', e.currentTarget.checked)}
        />
        Code ligatures <span class="hint">join pairs such as -> and != into one glyph</span>
      </label>
    </section>

    {#each SEGMENTS as seg (seg.key)}
      <section class="block row">
        <h4>{seg.label}</h4>
        <div class="segmented" role="radiogroup" aria-label={seg.label}>
          {#each seg.options as o (o.id)}
            <button
              role="radio"
              aria-checked={prefs.current[seg.key] === o.id}
              onclick={() => prefs.set(seg.key, o.id as never)}>{o.label}</button
            >
          {/each}
        </div>
      </section>
    {/each}

    <section class="block row">
      <h4>Reduce motion</h4>
      <label class="toggle">
        <input
          type="checkbox"
          aria-label="Reduce motion"
          checked={prefs.current.reduceMotion}
          onchange={(e) => prefs.set('reduceMotion', e.currentTarget.checked)}
        />
        <span class="hint">Turn off animations (also follows the system setting)</span>
      </label>
    </section>

    <section class="block">
      <h4>Every colour</h4>
      {#if isCustom}
        <ThemeEditor themeName={theme.current} />
      {:else}
        <p class="hint">Change any colour to override it; that saves a theme of your own.</p>
        <div class="tokens">
          {#each MAIN_TOKENS as t (t.name)}
            {@render token(t.name, t.label)}
          {/each}
        </div>
        <button class="link-btn" onclick={() => (showAll = !showAll)}
          >{showAll ? 'Show the main colours only' : 'Show every colour'}</button
        >
        {#if showAll}
          {#each COLOUR_GROUPS as g (g.label)}
            <div class="token-group">{g.label}</div>
            <div class="tokens">
              {#each g.vars.filter((v) => tokenValues[v]) as v (v)}
                {@render token(
                  v,
                  v
                    .replace(/^--color-/, '')
                    .replace(/^--/, '')
                    .replaceAll('-', ' '),
                )}
              {/each}
            </div>
          {/each}
        {/if}
      {/if}
    </section>

    <div class="buttons">
      <button
        class="btn"
        title={isCustom ? '' : 'Makes a theme of your own from this one, then opens its file'}
        onclick={editThemeFile}>Edit theme file</button
      >
      <button class="btn" onclick={importTheme}>Import…</button>
      <button class="btn" onclick={exportTheme}>Export…</button>
      <span class="grow"></span>
      <button class="btn" disabled={atDefaults} onclick={resetAll}>Reset to defaults</button>
    </div>
  </div>

  <aside class="preview" aria-label="Live preview">
    <div class="preview-label">Preview</div>
    <div class="p-card">
      <div class="p-head">
        <span class="p-title">Changed</span><span class="p-count">3</span>
        <span class="grow"></span>
        <span class="p-btn">Stage all</span>
      </div>
      {#each [{ w: 'Edited', tone: 'warning', name: 'Header.tsx', add: 4, del: 1 }, { w: 'New', tone: 'success', name: 'useCart.ts', add: 28, del: 0 }, { w: 'Deleted', tone: 'danger', name: 'old-cart.css', add: 0, del: 12 }] as f, i (f.name)}
        <div class="p-row" class:sel={i === 0}>
          <span class="p-word {f.tone}">{f.w}</span>
          <span class="p-name">{f.name}</span>
          <span class="grow"></span>
          {#if f.add}<span class="p-add">+{f.add}</span>{/if}
          {#if f.del}<span class="p-del">−{f.del}</span>{/if}
        </div>
      {/each}
      <div class="p-diff mono">
        <div class="ctx"><span>12</span> export function Header() {'{'}</div>
        <div class="del"><span>13</span>− const title = 'Shop';</div>
        <div class="add"><span>13</span>+ const title = useTitle() ?? 'Shop';</div>
        <div class="ctx"><span>14</span> return {'<h1>{title}</h1>'};</div>
      </div>
      <div class="p-commit">
        <div class="p-input">Show the page title from the CMS</div>
        <div class="p-actions">
          <span class="p-pill success">Clean · up to date</span>
          <span class="p-pill warning">2 uncommitted files</span>
          <span class="grow"></span>
          <span class="p-primary">Commit</span>
        </div>
      </div>
    </div>
  </aside>
</div>

{#snippet token(name: string, label: string)}
  <label class="token">
    <input
      type="color"
      aria-label={label}
      value={tokenValues[name] ?? '#000000'}
      onchange={(e) => overrideToken(name, e.currentTarget.value)}
    />
    <span class="token-label">{label}</span>
    <span class="token-name mono">{name}</span>
  </label>
{/snippet}

{#snippet themeTile(name: string)}
  {@const sw = SWATCH[name] ?? SWATCH.graphite}
  {@const split = name === 'match-system' || name === 'system'}
  <button
    class="tile"
    role="radio"
    aria-checked={theme.current === name}
    onclick={() => theme.set(name)}
  >
    <span class="tile-swatch" style:--w={sw[0]} style:--c={sw[1]} style:--t={sw[2]} class:split>
      <span class="sw-card"><span class="sw-line"></span><span class="sw-line short"></span></span>
    </span>
    <span class="tile-name">{THEME_LABELS[name] ?? name}</span>
  </button>
{/snippet}

<style>
  .appearance {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 300px;
    gap: 28px;
    align-items: start;
  }
  @container (max-width: 680px) {
    .appearance {
      grid-template-columns: minmax(0, 1fr);
    }
    .preview {
      position: static;
    }
  }
  .controls {
    display: flex;
    flex-direction: column;
    gap: 22px;
    min-width: 0;
  }
  .block {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .block.row {
    flex-direction: row;
    align-items: center;
    justify-content: space-between;
  }
  h4 {
    margin: 0;
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-semibold);
    color: var(--color-text-primary);
  }
  .hint {
    margin: 0;
    font-size: var(--font-size-sm);
    color: var(--color-text-muted);
  }
  .grow {
    flex: 1;
  }
  .theme-group {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .tiles {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(104px, 1fr));
    gap: 10px;
  }
  .tiles.small {
    grid-template-columns: repeat(auto-fill, minmax(100px, 1fr));
  }
  .tile {
    align-items: stretch;
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 6px;
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-lg);
    background: var(--color-bg-control);
    text-align: left;
  }
  .tile:hover {
    border-color: var(--color-text-muted);
  }
  .tile[aria-checked='true'] {
    border-color: var(--color-accent);
    box-shadow: 0 0 0 1px var(--color-accent);
  }
  .tile-swatch {
    display: flex;
    align-self: stretch;
    width: 100%;
    box-sizing: border-box;
    align-items: flex-end;
    height: 54px;
    padding: 8px;
    border-radius: var(--radius-md);
    background: var(--w);
  }
  .tiles.small .tile-swatch {
    height: 36px;
    padding: 6px;
  }
  .tile-swatch.split {
    background: linear-gradient(135deg, #111214 50%, #f6f7f9 50%);
  }
  .sw-card {
    display: flex;
    flex-direction: column;
    gap: 4px;
    width: 70%;
    padding: 6px;
    border-radius: 4px;
    background: var(--c);
  }
  .tile-swatch.split .sw-card {
    background: color-mix(in srgb, #16181c 50%, #ffffff);
  }
  .sw-line {
    display: block;
    height: 3px;
    border-radius: 2px;
    background: var(--t);
    opacity: 0.8;
  }
  .sw-line.short {
    width: 50%;
    background: var(--color-accent);
    opacity: 1;
  }
  .tile-name {
    padding: 0 2px 2px;
    font-size: var(--font-size-sm);
    color: var(--color-text-primary);
  }
  .accents {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
  }
  .accent {
    width: 28px;
    height: 28px;
    border-radius: 50%;
    background: linear-gradient(135deg, var(--swatch-a) 50%, var(--swatch-b) 50%);
    border: 2px solid transparent;
    box-shadow: 0 0 0 1px var(--color-border-strong);
  }
  .accent[aria-checked='true'] {
    border-color: var(--color-bg-opaque, var(--color-bg-primary));
    box-shadow: 0 0 0 2px var(--color-text-primary);
  }
  .custom {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 2px 6px 2px 2px;
    border: 1px solid var(--color-border-strong);
    border-radius: 999px;
    background: var(--color-bg-control);
  }
  .custom.on {
    border-color: var(--color-accent);
  }
  .custom input[type='color'] {
    width: 24px;
    height: 24px;
    padding: 0;
    border: 0;
    border-radius: 50%;
    background: none;
  }
  .hex {
    width: 76px;
    border: 0;
    background: transparent;
    color: var(--color-text-primary);
    font-size: var(--font-size-sm);
    outline: none;
  }
  .fonts {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(118px, 1fr));
    gap: 10px;
  }
  .font {
    text-align: left;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 4px;
    padding: 10px 12px;
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-lg);
    background: var(--color-bg-control);
    color: var(--color-text-primary);
  }
  .font:hover {
    border-color: var(--color-text-muted);
  }
  .font[aria-checked='true'] {
    border-color: var(--color-accent);
    box-shadow: 0 0 0 1px var(--color-accent);
  }
  .font-sample {
    font-size: 22px;
    font-weight: 500;
    line-height: 1.1;
  }
  .font-sample.code {
    font-size: 17px;
    font-variant-ligatures: normal;
  }
  .font-name {
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .any-font {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-top: 10px;
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .toggle {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: var(--font-size-sm);
  }
  .segmented {
    display: inline-flex;
    padding: 2px;
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-md);
    background: var(--color-bg-control);
  }
  .segmented button {
    height: calc(var(--control-height) - 6px);
    padding: 0 14px;
    border-radius: calc(var(--radius-md) - 2px);
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .segmented button:hover {
    background: var(--color-bg-hover);
  }
  .segmented button[aria-checked='true'] {
    background: var(--color-accent-subtle);
    color: var(--color-text-primary);
    font-weight: var(--font-weight-medium);
  }
  .tokens {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(220px, 1fr));
    gap: 6px 14px;
  }
  .token {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    font-size: var(--font-size-sm);
  }
  .token input {
    flex-shrink: 0;
    width: 26px;
    height: 22px;
    padding: 0;
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-sm);
    background: none;
  }
  .token-name {
    margin-left: auto;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-xs);
    color: var(--color-text-faint);
  }
  .link-btn {
    align-self: flex-start;
    padding: 0;
    background: none;
    border: 0;
    color: var(--color-accent-text, var(--color-accent));
    font-size: var(--font-size-sm);
  }
  .link-btn:hover {
    text-decoration: underline;
  }
  .token-group {
    margin-top: 6px;
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--color-text-faint);
  }
  .token-label {
    text-transform: none;
  }
  .buttons {
    display: flex;
    gap: 8px;
    flex-wrap: wrap;
    padding-top: 6px;
    border-top: 1px solid var(--color-divider);
  }
  .btn {
    height: var(--control-height);
    padding: 0 12px;
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-md);
    background: var(--color-bg-control);
    color: var(--color-text-primary);
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
  }
  .btn:hover:not(:disabled) {
    background: var(--color-bg-hover);
  }
  .btn:disabled {
    opacity: 0.5;
  }

  /* ── Live preview ── */
  .preview {
    position: sticky;
    top: 0;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .preview-label {
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--color-text-faint);
  }
  .p-card {
    border: 1px solid var(--color-border-card);
    border-radius: var(--radius-xl);
    background: var(--color-bg-card);
    overflow: hidden;
    font-size: var(--font-size-sm);
  }
  .p-head {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 10px 12px;
    border-bottom: 1px solid var(--color-divider);
  }
  .p-title {
    font-weight: var(--font-weight-semibold);
  }
  .p-count {
    color: var(--color-text-muted);
  }
  .p-btn {
    padding: 2px 8px;
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-sm);
    background: var(--color-bg-control);
    font-size: var(--font-size-xs);
  }
  .p-row {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 12px;
  }
  .p-row.sel {
    background: var(--color-accent-subtle);
    box-shadow: inset 2px 0 0 var(--color-accent);
  }
  .p-word {
    width: 48px;
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
  }
  .p-word.warning {
    color: var(--color-warning);
  }
  .p-word.success {
    color: var(--color-success);
  }
  .p-word.danger {
    color: var(--color-danger);
  }
  .p-add {
    color: var(--color-success);
  }
  .p-del {
    color: var(--color-danger);
  }
  .p-diff {
    margin: 6px 0;
    background: var(--color-bg-tertiary);
    font-size: var(--font-size-xs);
    line-height: 1.7;
  }
  .p-diff div {
    padding: 0 12px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .p-diff span {
    display: inline-block;
    width: 22px;
    color: var(--color-text-faint);
  }
  .p-diff .add {
    background: var(--color-diff-add-bg, var(--color-success-subtle));
  }
  .p-diff .del {
    background: var(--color-diff-del-bg, var(--color-danger-subtle));
  }
  .p-commit {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 10px 12px 12px;
    border-top: 1px solid var(--color-divider);
    background: var(--color-bg-secondary);
  }
  .p-input {
    padding: 6px 8px;
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-md);
    background: var(--color-bg-input);
  }
  .p-actions {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }
  .p-pill {
    padding: 1px 7px;
    border-radius: 9px;
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
  }
  .p-pill.success {
    background: var(--color-success-subtle);
    color: var(--color-success-text);
  }
  .p-pill.warning {
    background: var(--color-warning-subtle);
    color: var(--color-warning-text);
  }
  .p-primary {
    padding: 3px 12px;
    border-radius: var(--radius-md);
    background: var(--color-accent);
    color: var(--color-text-on-accent);
    font-weight: var(--font-weight-semibold);
  }
  .mono {
    font-family: var(--font-family-mono);
  }
</style>
