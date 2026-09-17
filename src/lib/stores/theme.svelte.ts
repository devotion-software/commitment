import type { Theme } from '$lib/types';

const STORAGE_KEY = 'commitment_theme';
const THEMES: Theme[] = ['system', 'light', 'dark', 'high-contrast'];

function isTheme(value: string | null): value is Theme {
  return value !== null && (THEMES as string[]).includes(value);
}

/** Read the persisted theme, defaulting to `system`. Safe to call in tests
 *  where localStorage is a jsdom shim. */
export function loadTheme(): Theme {
  try {
    const stored = localStorage.getItem(STORAGE_KEY);
    return isTheme(stored) ? stored : 'system';
  } catch {
    return 'system';
  }
}

/** Reactive theme store. Applies `data-theme` to <html> and persists changes. */
export class ThemeStore {
  current = $state<Theme>(loadTheme());

  readonly all = THEMES;

  /** Apply the current theme to the document root (call once on mount). */
  apply(): void {
    if (typeof document !== 'undefined') {
      document.documentElement.setAttribute('data-theme', this.current);
    }
  }

  set(theme: Theme): void {
    this.current = theme;
    try {
      localStorage.setItem(STORAGE_KEY, theme);
    } catch {
      // Ignore storage failures (private mode, etc.) — theme still applies.
    }
    this.apply();
  }

  /** Cycle to the next theme in the list — handy for a keyboard shortcut. */
  cycle(): void {
    const idx = THEMES.indexOf(this.current);
    this.set(THEMES[(idx + 1) % THEMES.length]);
  }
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
