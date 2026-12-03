import {
  themesList,
  themesRead,
  themesWrite,
  themesDelete,
  themesRename,
  themesDuplicate,
  themesExport,
  themesImport,
} from '$lib/commands/themes';
import type { ThemeData } from '$lib/types';
import { ALL_THEME_VARS } from '$lib/components/settings/theme-variables';

const STORAGE_KEY = 'commitment_theme';
/** Built-in themes that always exist. All but `match-system` back a
 *  `data-theme` CSS rule; `match-system` resolves to Graphite or Daylight from
 *  the OS appearance. `system` is the Glassmorphism light/dark pair. */
export const BUILTIN_THEMES = [
  'graphite',
  'espresso',
  'daylight',
  'match-system',
  'system',
  'light',
  'dark',
  'high-contrast',
] as const;
/** Bases a new custom theme can extend (the OS-following themes excluded — a
 *  frozen theme wants a concrete starting point, not one that flips with the OS). */
export const THEME_BASES = [
  'graphite',
  'espresso',
  'daylight',
  'light',
  'dark',
  'high-contrast',
] as const;
/** The theme used when none has been chosen. */
export const DEFAULT_THEME = 'graphite';

/** Display names for the built-in themes. */
export const THEME_LABELS: Record<string, string> = {
  graphite: 'Graphite',
  espresso: 'Espresso',
  daylight: 'Daylight',
  'match-system': 'Match system',
  system: 'Glassmorphism (match system)',
  light: 'Glassmorphism light',
  dark: 'Glassmorphism dark',
  'high-contrast': 'High contrast',
};

const DARK_QUERY = '(prefers-color-scheme: dark)';

/** The concrete `data-theme` for `match-system`: Graphite or Daylight. */
export function resolveMatchSystem(): 'graphite' | 'daylight' {
  const dark =
    typeof window !== 'undefined' &&
    typeof window.matchMedia === 'function' &&
    window.matchMedia(DARK_QUERY).matches;
  return dark ? 'graphite' : 'daylight';
}

// Re-export the theme types so existing importers of this module keep working.
export type { ThemeData, ThemeMeta } from '$lib/types';

/** Read the persisted theme name, defaulting to Graphite. */
export function loadTheme(): string {
  try {
    return localStorage.getItem(STORAGE_KEY) ?? DEFAULT_THEME;
  } catch {
    return DEFAULT_THEME;
  }
}

/**
 * Reactive theme store. Owns the applied `data-theme` attribute plus any inline
 * CSS-variable overrides for the current custom theme, and provides the
 * create/edit/delete operations the settings UI drives.
 *
 * Custom themes are stored as self-describing JSON (a base built-in theme plus a
 * full set of variable overrides), sharing Rowmance's token vocabulary so files
 * are portable between the two apps.
 */
export class ThemeStore {
  current = $state<string>(loadTheme());
  customThemes = $state<ThemeData[]>([]);

  readonly builtins = BUILTIN_THEMES;

  /** CSS variables we have written inline on the root, so we can remove exactly
   *  those (and no unrelated inline styles) when switching themes. */
  #appliedVars = new Set<string>();
  /** Listens for OS light/dark changes while a theme resolves to match-system. */
  #schemeQuery: MediaQueryList | null = null;
  #onSchemeChange = () => this.apply();

  /** Every selectable theme name (built-ins + custom). */
  get all(): string[] {
    return [...this.builtins, ...this.customThemes.map((t) => t.name)];
  }

  isBuiltin(name: string): boolean {
    return (this.builtins as readonly string[]).includes(name);
  }

  /** The custom theme currently selected, if any. */
  get activeCustom(): ThemeData | undefined {
    return this.customThemes.find((t) => t.name === this.current);
  }

  /** Walk a theme's `extends` chain down to a built-in (defaulting to system).
   *  Keeps native `color-scheme` correct even when a theme extends another. */
  #resolveBuiltinBase(name: string): string {
    const seen = new Set<string>();
    let cur = name;
    while (!this.isBuiltin(cur)) {
      if (seen.has(cur)) return DEFAULT_THEME;
      seen.add(cur);
      const t = this.customThemes.find((x) => x.name === cur);
      if (!t) return DEFAULT_THEME;
      cur = t.extends;
    }
    return cur;
  }

  #clearAppliedVars(): void {
    if (typeof document === 'undefined') return;
    const style = document.documentElement.style;
    for (const key of this.#appliedVars) style.removeProperty(key);
    this.#appliedVars.clear();
  }

  /** Apply the current theme to the document root. */
  apply(): void {
    if (typeof document === 'undefined') return;
    this.#clearAppliedVars();

    const custom = this.activeCustom;
    const base = custom ? this.#resolveBuiltinBase(custom.name) : this.current;
    this.#watchScheme(base === 'match-system');
    document.documentElement.setAttribute(
      'data-theme',
      base === 'match-system' ? resolveMatchSystem() : base,
    );

    if (custom) {
      const style = document.documentElement.style;
      for (const [k, v] of Object.entries(custom.variables)) {
        if (!v) continue;
        style.setProperty(k, v);
        this.#appliedVars.add(k);
      }
    }
  }

  /** Follow OS light/dark changes only while match-system is in effect. */
  #watchScheme(on: boolean): void {
    if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') return;
    if (on && !this.#schemeQuery) {
      this.#schemeQuery = window.matchMedia(DARK_QUERY);
      this.#schemeQuery.addEventListener('change', this.#onSchemeChange);
    } else if (!on && this.#schemeQuery) {
      this.#schemeQuery.removeEventListener('change', this.#onSchemeChange);
      this.#schemeQuery = null;
    }
  }

  set(theme: string): void {
    this.current = theme;
    try {
      localStorage.setItem(STORAGE_KEY, theme);
    } catch {
      // Ignore storage failures (private mode, etc.) — theme still applies.
    }
    this.apply();
  }

  /** Cycle through the built-in themes (handy for a keyboard shortcut). */
  cycle(): void {
    const list = this.builtins as readonly string[];
    const idx = list.indexOf(this.current);
    // If on a custom theme, cycling starts at the first built-in.
    this.set(list[(idx + 1) % list.length]);
  }

  /** Load custom themes from disk and apply the current one. Best-effort. */
  async loadCustomThemes(): Promise<void> {
    try {
      const metas = await themesList();
      this.customThemes = await Promise.all(metas.map((m) => themesRead(m.name)));
      // Re-apply in case the saved theme is a custom one now available.
      this.apply();
    } catch {
      this.customThemes = [];
    }
  }

  // ── Editing ───────────────────────────────────────────────────────────────

  /**
   * Snapshot the declared values of every theme variable for a base theme.
   * Reads the raw declarations from the stylesheets rather than
   * getComputedStyle, which would resolve nested var() references into frozen
   * literals and lose composites.
   */
  resolveBaseVariables(base: string): Record<string, string> {
    // Custom base: its stored variables already are a full snapshot.
    const custom = this.customThemes.find((t) => t.name === base);
    if (custom) return { ...custom.variables };

    const rules = collectStyleRules();
    const themeSelector = new RegExp(`\\[data-theme=(['"])${base}\\1\\]`);
    const isRoot = (sel: string) => sel.split(',').some((s) => s.trim() === ':root');
    const isTheme = (sel: string) => sel.split(',').some((s) => themeSelector.test(s.trim()));

    const variables: Record<string, string> = {};
    for (const v of ALL_THEME_VARS) {
      let rootValue: string | undefined;
      let themeValue: string | undefined;
      for (const rule of rules) {
        const value = rule.style.getPropertyValue(v).trim();
        if (!value) continue;
        if (isTheme(rule.selectorText)) themeValue = value;
        else if (isRoot(rule.selectorText)) rootValue = value;
      }
      const resolved = themeValue ?? rootValue;
      if (resolved) variables[v] = resolved;
    }
    return variables;
  }

  /** Create a new custom theme cloned from `base`, select it, and return it. */
  async create(name: string, base: string): Promise<ThemeData> {
    const trimmed = name.trim();
    const data: ThemeData = {
      name: trimmed,
      extends: base,
      variables: this.resolveBaseVariables(base),
    };
    await themesWrite(trimmed, data);
    this.customThemes = [...this.customThemes, data].sort((a, b) => a.name.localeCompare(b.name));
    this.set(trimmed);
    return data;
  }

  /** Update a variable in memory and, if it's the active theme, apply it live.
   *  Synchronous so the editor's swatch/value reflect the edit immediately;
   *  pair with `persist` (debounced) to write it to disk. */
  previewVariable(name: string, varName: string, value: string): void {
    const theme = this.customThemes.find((t) => t.name === name);
    if (!theme) return;
    theme.variables[varName] = value;
    if (this.current === name && typeof document !== 'undefined') {
      document.documentElement.style.setProperty(varName, value);
      this.#appliedVars.add(varName);
    }
  }

  /** Write a theme's current in-memory state to disk. */
  async persist(name: string): Promise<void> {
    const theme = this.customThemes.find((t) => t.name === name);
    if (!theme) return;
    await themesWrite(name, { ...theme, variables: { ...theme.variables } });
  }

  /** Convenience: preview + persist a single variable edit. */
  async saveVariable(name: string, varName: string, value: string): Promise<void> {
    this.previewVariable(name, varName, value);
    await this.persist(name);
  }

  async rename(oldName: string, newName: string): Promise<void> {
    const trimmed = newName.trim();
    if (!trimmed || trimmed === oldName) return;
    const meta = await themesRename(oldName, trimmed);
    this.customThemes = this.customThemes
      .map((t) => (t.name === oldName ? { ...t, name: meta.name, extends: meta.extends } : t))
      .sort((a, b) => a.name.localeCompare(b.name));
    if (this.current === oldName) this.set(meta.name);
  }

  async remove(name: string): Promise<void> {
    await themesDelete(name);
    this.customThemes = this.customThemes.filter((t) => t.name !== name);
    if (this.current === name) this.set(DEFAULT_THEME);
  }

  async duplicate(source: string, newName: string): Promise<ThemeData> {
    const trimmed = newName.trim();
    const meta = await themesDuplicate(source, trimmed);
    const data = await themesRead(meta.name);
    this.customThemes = [...this.customThemes, data].sort((a, b) => a.name.localeCompare(b.name));
    this.set(meta.name);
    return data;
  }

  async export(name: string, filePath: string): Promise<void> {
    await themesExport(name, filePath);
  }

  async import(filePath: string): Promise<string> {
    const meta = await themesImport(filePath);
    const data = await themesRead(meta.name);
    const exists = this.customThemes.some((t) => t.name === data.name);
    this.customThemes = (
      exists
        ? this.customThemes.map((t) => (t.name === data.name ? data : t))
        : [...this.customThemes, data]
    ).sort((a, b) => a.name.localeCompare(b.name));
    this.set(data.name);
    return data.name;
  }
}

/** Collect every CSSStyleRule across all stylesheets (recursing into @media). */
function collectStyleRules(): CSSStyleRule[] {
  const rules: CSSStyleRule[] = [];
  const walk = (list: CSSRuleList) => {
    for (const rule of Array.from(list)) {
      if (rule instanceof CSSStyleRule) rules.push(rule);
      else if (rule instanceof CSSMediaRule) walk(rule.cssRules);
    }
  };
  for (const sheet of Array.from(document.styleSheets)) {
    try {
      walk(sheet.cssRules);
    } catch {
      // Cross-origin stylesheet; nothing we can read from it.
    }
  }
  return rules;
}

let singleton: ThemeStore | null = null;

/** Shared app-wide theme store. */
export function useTheme(): ThemeStore {
  if (!singleton) singleton = new ThemeStore();
  return singleton;
}

/** Test-only: reset the singleton between cases. */
export function __resetThemeStore(): void {
  singleton = null;
}
