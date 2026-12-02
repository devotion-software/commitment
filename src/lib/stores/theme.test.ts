import { describe, it, expect, beforeEach, vi } from 'vitest';
import { invoke } from '@tauri-apps/api/core';
import { ThemeStore, BUILTIN_THEMES, loadTheme, useTheme, __resetThemeStore } from './theme.svelte';

const mockInvoke = vi.mocked(invoke);

describe('ThemeStore', () => {
  beforeEach(() => {
    localStorage.clear();
    __resetThemeStore();
    document.documentElement.removeAttribute('data-theme');
    mockInvoke.mockReset();
  });

  it('defaults to graphite when nothing is stored', () => {
    expect(loadTheme()).toBe('graphite');
    expect(new ThemeStore().current).toBe('graphite');
  });

  it('loads a persisted theme name', () => {
    localStorage.setItem('commitment_theme', 'dark');
    expect(loadTheme()).toBe('dark');
  });

  it('persists and applies on set', () => {
    const store = new ThemeStore();
    store.set('high-contrast');
    expect(store.current).toBe('high-contrast');
    expect(localStorage.getItem('commitment_theme')).toBe('high-contrast');
    expect(document.documentElement.getAttribute('data-theme')).toBe('high-contrast');
  });

  it('cycles through the built-in themes and wraps', () => {
    const store = new ThemeStore();
    expect(store.current).toBe('graphite');
    for (const name of [...BUILTIN_THEMES.slice(1), BUILTIN_THEMES[0]]) {
      store.cycle();
      expect(store.current).toBe(name);
    }
  });

  it('match-system resolves to graphite or daylight and follows the OS', () => {
    let dark = true;
    const listeners: (() => void)[] = [];
    const original = window.matchMedia;
    window.matchMedia = ((query: string) => ({
      get matches() {
        return dark;
      },
      media: query,
      addEventListener: (_: string, cb: () => void) => listeners.push(cb),
      removeEventListener: (_: string, cb: () => void) => {
        listeners.splice(listeners.indexOf(cb), 1);
      },
    })) as unknown as typeof window.matchMedia;
    try {
      const store = new ThemeStore();
      store.set('match-system');
      expect(document.documentElement.getAttribute('data-theme')).toBe('graphite');
      dark = false;
      listeners.forEach((cb) => cb());
      expect(document.documentElement.getAttribute('data-theme')).toBe('daylight');
      // Leaving match-system stops listening.
      store.set('espresso');
      expect(listeners).toHaveLength(0);
      expect(document.documentElement.getAttribute('data-theme')).toBe('espresso');
    } finally {
      window.matchMedia = original;
    }
  });

  it('a custom theme cycles back into the built-ins', () => {
    const store = new ThemeStore();
    store.set('ocean');
    store.cycle();
    // Not found in the built-in list → cycle restarts at the first built-in.
    expect(store.current).toBe('graphite');
  });

  it('loadCustomThemes merges custom names into `all`', async () => {
    mockInvoke.mockImplementation(async (cmd: string) => {
      if (cmd === 'themes_list') return [{ name: 'ocean', extends: 'dark' }];
      if (cmd === 'themes_read')
        return { name: 'ocean', extends: 'dark', variables: { '--color-accent': '#0af' } };
      return undefined;
    });
    const store = new ThemeStore();
    await store.loadCustomThemes();
    expect(store.customThemes).toHaveLength(1);
    expect(store.customThemes[0].variables['--color-accent']).toBe('#0af');
    expect(store.all).toContain('ocean');
    expect(store.all).toContain('dark');
  });

  it('applying a custom theme sets its base and inline variables', async () => {
    mockInvoke.mockImplementation(async (cmd: string) => {
      if (cmd === 'themes_list') return [{ name: 'ocean', extends: 'dark' }];
      if (cmd === 'themes_read')
        return { name: 'ocean', extends: 'dark', variables: { '--color-accent': '#00aaff' } };
      return undefined;
    });
    const store = new ThemeStore();
    store.set('ocean');
    await store.loadCustomThemes();
    // data-theme resolves to the base built-in so color-scheme stays correct...
    expect(document.documentElement.getAttribute('data-theme')).toBe('dark');
    // ...and the theme's variables are written inline.
    expect(document.documentElement.style.getPropertyValue('--color-accent')).toBe('#00aaff');
  });

  it('loadCustomThemes tolerates a backend failure', async () => {
    mockInvoke.mockRejectedValue(new Error('no fs'));
    const store = new ThemeStore();
    await store.loadCustomThemes();
    expect(store.customThemes).toHaveLength(0);
  });

  it('useTheme returns a stable singleton', () => {
    expect(useTheme()).toBe(useTheme());
  });
});
