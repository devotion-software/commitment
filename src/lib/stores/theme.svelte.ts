import { invoke } from '@tauri-apps/api/core';

const STORAGE_KEY = 'commitment_theme';
/** Built-in themes that always exist. */
export const BUILTIN_THEMES = ['system', 'light', 'dark', 'high-contrast'] as const;

export interface CustomTheme {
  name: string;
  css: string;
}

/** Read the persisted theme name, defaulting to `system`. */
export function loadTheme(): string {
  try {
    return localStorage.getItem(STORAGE_KEY) ?? 'system';
  } catch {
    return 'system';
  }
}

const STYLE_ID = 'commitment-custom-themes';

/** Reactive theme store. Applies `data-theme` to <html>, persists changes, and
 *  loads/injects user custom themes from ~/.config/commitment/themes/. */
export class ThemeStore {
  current = $state<string>(loadTheme());
  customThemes = $state<CustomTheme[]>([]);

  readonly builtins = BUILTIN_THEMES;

  /** Every selectable theme name (built-ins + custom). */
  get all(): string[] {
    return [...this.builtins, ...this.customThemes.map((t) => t.name)];
  }

  /** Apply the current theme to the document root. */
  apply(): void {
    if (typeof document !== 'undefined') {
      document.documentElement.setAttribute('data-theme', this.current);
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

  /** Load custom themes from disk and inject their CSS. Best-effort. */
  async loadCustomThemes(): Promise<void> {
    try {
      this.customThemes = await invoke<CustomTheme[]>('list_custom_themes');
      this.injectCss();
      // Re-apply in case the saved theme is a custom one now available.
      this.apply();
    } catch {
      this.customThemes = [];
    }
  }

  private injectCss(): void {
    if (typeof document === 'undefined') return;
    let style = document.getElementById(STYLE_ID) as HTMLStyleElement | null;
    if (!style) {
      style = document.createElement('style');
      style.id = STYLE_ID;
      document.head.appendChild(style);
    }
    style.textContent = this.customThemes.map((t) => t.css).join('\n');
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
