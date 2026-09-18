import { describe, it, expect, beforeEach, vi } from 'vitest';
import { invoke } from '@tauri-apps/api/core';
import { ThemeStore, loadTheme, useTheme, __resetThemeStore } from './theme.svelte';

const mockInvoke = vi.mocked(invoke);

describe('ThemeStore', () => {
  beforeEach(() => {
    localStorage.clear();
    __resetThemeStore();
    document.documentElement.removeAttribute('data-theme');
    mockInvoke.mockReset();
  });

  it('defaults to system when nothing is stored', () => {
    expect(loadTheme()).toBe('system');
    expect(new ThemeStore().current).toBe('system');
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
    expect(store.current).toBe('system');
    store.cycle();
    expect(store.current).toBe('light');
    store.cycle();
    expect(store.current).toBe('dark');
    store.cycle();
    expect(store.current).toBe('high-contrast');
    store.cycle();
    expect(store.current).toBe('system');
  });

  it('a custom theme cycles back into the built-ins', () => {
    const store = new ThemeStore();
    store.set('ocean');
    store.cycle();
    // Not found in the built-in list → cycle restarts at the first built-in.
    expect(store.current).toBe('system');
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
