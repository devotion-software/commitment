import { describe, it, expect, beforeEach } from 'vitest';
import { ThemeStore, loadTheme, useTheme, __resetThemeStore } from './theme.svelte';

describe('ThemeStore', () => {
  beforeEach(() => {
    localStorage.clear();
    __resetThemeStore();
    document.documentElement.removeAttribute('data-theme');
  });

  it('defaults to system when nothing is stored', () => {
    expect(loadTheme()).toBe('system');
    expect(new ThemeStore().current).toBe('system');
  });

  it('loads a valid persisted theme', () => {
    localStorage.setItem('commitment_theme', 'dark');
    expect(loadTheme()).toBe('dark');
  });

  it('ignores an invalid persisted value', () => {
    localStorage.setItem('commitment_theme', 'neon');
    expect(loadTheme()).toBe('system');
  });

  it('persists and applies on set', () => {
    const store = new ThemeStore();
    store.set('high-contrast');
    expect(store.current).toBe('high-contrast');
    expect(localStorage.getItem('commitment_theme')).toBe('high-contrast');
    expect(document.documentElement.getAttribute('data-theme')).toBe('high-contrast');
  });

  it('cycles through all themes and wraps', () => {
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

  it('useTheme returns a stable singleton', () => {
    expect(useTheme()).toBe(useTheme());
  });
});
